# /// script
# requires-python = ">=3.12,<3.13"
# dependencies = [
#   "torch>=2.11,<2.12",
#   # Triton's minor version must pair with torch (2.11 -> 3.7) on Windows.
#   "triton-windows>=3.7,<3.8; sys_platform == 'win32'",
#   "unsloth",
#   "unsloth_zoo",
#   # Unsloth's GGUF training needs these minimums (its GGUF training guide).
#   "transformers>=5.18",
#   "gguf>=0.17.0",
# ]
# [tool.uv.sources]
# torch = { index = "pytorch-cu128" }
# [[tool.uv.index]]
# name = "pytorch-cu128"
# url = "https://download.pytorch.org/whl/cu128"
# explicit = true
# ///
"""LoRA fine-tuning of Qwen4-35B-A3B directly on its GGUF with Unsloth (learning note 14).

Same data, split, prompt format and reply-only loss as sft_lora.py, so the result is
comparable with sft1. The frozen base stays packed in 4 bits; layers that do not fit
the 12 GB GPU are streamed from system RAM. Only LoRA adapters train.

  uv run sft_unsloth.py DATA OUT [--dry-run] [--max-steps N]
"""
import argparse
import json
import math
import os
import random
import sys
import time
from pathlib import Path

# Reuse the exact data handling of the 9B run (the model is not loaded by this import).
sys.path.insert(0, str(Path(__file__).parent))
from sft_lora import encode, load_rows, split_by_page  # noqa: E402

GGUF_REPO = "unsloth/Qwen4-35B-A3B-GGUF"
GGUF_FILE = "UD-Q4_K_XL/Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf"
# Attention and gated delta net projections only. In Qwen4 the MLP names (gate_proj,
# up_proj, down_proj) are the 256 routed experts: naming them makes Unsloth put LoRA on
# every expert (~940 M trainable parameters), which needs ~9 GiB more than a 12 GB card
# has. --experts adds the experts explicitly for a bigger GPU.
TARGETS = ["q_proj", "k_proj", "v_proj", "o_proj", "in_proj_qkv", "in_proj_z", "out_proj"]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("data")
    ap.add_argument("out")
    ap.add_argument("--gguf-dir", default="D:/zModels/Qwen/Qwen4-35B-A3B-unsloth-GGUF",
                    help="local copy of the Unsloth GGUF repo; the hub repo is used if missing")
    ap.add_argument("--epochs", type=int, default=3)
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--rank", type=int, default=16)
    ap.add_argument("--accum", type=int, default=8, help="examples per optimizer step")
    ap.add_argument("--max-len", type=int, default=3072, help="drop longer examples")
    ap.add_argument("--val", type=float, default=0.1)
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--experts", action="store_true", help="also train the routed experts")
    ap.add_argument("--gpu-fraction", type=float, default=0.92,
                    help="cap on the GPU memory PyTorch may hold; without it Windows silently spills into system RAM")
    ap.add_argument("--weights-gib", type=float, default=0,
                    help="GPU memory for model layers (0: Unsloth's planner decides). Set it, e.g. 6, on "
                         "out-of-memory; the rest of the cap is left for the training step's activations")
    ap.add_argument("--max-steps", type=int, default=0, help="stop after N optimizer steps (timing trial)")
    ap.add_argument("--dry-run", action="store_true",
                    help="load the model, report the split and time two examples; save nothing")
    ap.add_argument("--export", metavar="ADAPTER_DIR",
                    help="no training: load a saved adapter (e.g. <run>/epoch-1) and write <out>/lora.gguf")
    args = ap.parse_args()

    os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "garbage_collection_threshold:0.8,max_split_size_mb:256")
    os.environ.setdefault("UNSLOTH_ENABLE_LOGGING", "1")   # print where every layer is placed
    learn = Path(__file__).resolve().parents[2] / "target" / "learn"
    # Unsloth writes generated kernels to ./unsloth_compiled_cache unless told otherwise.
    os.environ.setdefault("UNSLOTH_COMPILE_LOCATION", str(learn / "unsloth_compiled_cache"))
    # The LoRA GGUF export runs llama.cpp's convert_lora_to_gguf.py. Without a source
    # checkout here Unsloth clones and builds llama.cpp, which on Windows means installing
    # Visual Studio Build Tools; the converter itself is plain Python and needs no build.
    os.environ.setdefault("UNSLOTH_LLAMA_CPP_PATH", str(learn / "llama.cpp"))
    if not (learn / "llama.cpp" / "convert_lora_to_gguf.py").exists() and not args.dry_run:
        sys.exit(f"no llama.cpp source checkout at {learn / 'llama.cpp'} (needed for the GGUF export); "
                 "clone https://github.com/ggml-org/llama.cpp there")
    import torch

    # On Windows the driver lets allocations overflow into system RAM instead of failing
    # (sysmem fallback). Offloading then never triggers: every layer lands "on the GPU"
    # and each step crawls over PCIe. The cap makes over-budget allocations fail, so
    # layers that do not fit stay in system RAM by design and stream in when needed.
    torch.cuda.set_per_process_memory_fraction(args.gpu_fraction)
    total_gib = torch.cuda.get_device_properties(0).total_memory / 2**30
    print(f"GPU cap: {args.gpu_fraction * total_gib:.1f} of {total_gib:.1f} GiB")

    # Unsloth must be imported before transformers and peft.
    from unsloth import FastLanguageModel

    local = Path(args.gguf_dir)
    repo = str(local) if (local / GGUF_FILE).exists() else GGUF_REPO
    print(f"base: {repo} / {GGUF_FILE}")
    t0 = time.time()
    model, tokenizer = FastLanguageModel.from_pretrained(
        model_name=repo,
        gguf_file=GGUF_FILE,
        gguf_packed=True,        # keep the 4-bit blocks packed; never dequantize to 16 bits
        offload_layers="auto",   # GPU first, then system RAM, then SSD
        max_seq_length=args.max_len,
        **({"max_memory": {0: f"{args.weights_gib}GiB"}} if args.weights_gib else {}),
    )
    print(f"loaded in {time.time() - t0:.0f} s; GPU memory {torch.cuda.memory_allocated() / 2**30:.1f} GiB")

    peft_args = dict(r=args.rank, target_modules=TARGETS, lora_alpha=2 * args.rank, lora_dropout=0,
                     bias="none", use_gradient_checkpointing="unsloth", random_state=args.seed)
    if args.experts:
        peft_args["target_parameters"] = ["gate_up_proj", "down_proj"]
    model = FastLanguageModel.get_peft_model(model, **peft_args)

    def export_gguf(out):
        # llama.cpp LoRA adapter for llama-server --lora; the base GGUF stays untouched.
        model.save_pretrained_gguf(str(out / "gguf"), tokenizer, save_method="lora", quantization_method="q8_0")
        made = sorted((out / "gguf").glob("*.gguf"))
        if len(made) != 1:
            sys.exit(f"expected one adapter GGUF in {out / 'gguf'}, found {[p.name for p in made]}")
        made[0].replace(out / "lora.gguf")
        print(f"adapter: {out / 'lora.gguf'}")

    if args.export:
        # Same LoRA shape as training (rank and targets come from the same arguments),
        # so the saved weights load into it one to one.
        from peft import set_peft_model_state_dict
        from peft.utils import load_peft_weights
        result = set_peft_model_state_dict(model, load_peft_weights(args.export))
        if result.unexpected_keys:
            sys.exit(f"adapter does not match this LoRA shape: {result.unexpected_keys[:3]} ...")
        out = Path(args.out)
        out.mkdir(parents=True, exist_ok=True)
        export_gguf(out)
        return

    # Training mode turns on gradient checkpointing (activations are recomputed in the
    # backward pass instead of kept for every layer); without it a 3k-token example
    # cannot fit. Switch once, never back: each switch can re-resolve kernels from the
    # Hugging Face hub, which once failed with HTTP 429 mid-run. Retry that case.
    for attempt in range(3):
        try:
            FastLanguageModel.for_training(model)
            break
        except Exception as e:  # noqa: BLE001 - only network errors are retried
            if attempt == 2 or "429" not in str(e):
                raise
            print(f"switching to training mode failed ({e}); retrying in 60 s")
            time.sleep(60)
    if not model.training:
        sys.exit("the model is not in training mode, so gradient checkpointing is off")
    trainable = [p for p in model.parameters() if p.requires_grad]
    n_trainable = sum(p.numel() for p in trainable) / 1e6
    print(f"trainable parameters: {n_trainable:.1f} M")
    if n_trainable > 200 and not args.experts:
        sys.exit("LoRA reached the routed experts (over 200 M trainable parameters); check TARGETS")

    rows = load_rows(args.data)
    train_rows, val_rows, n_train_pages, n_val_pages = split_by_page(rows, args.val, args.seed)

    def prepare(subset):
        out = [encode(tokenizer, r["messages"], args.max_len) for r in subset]
        return [e for e in out if e is not None], sum(e is None for e in out)

    train, d1 = prepare(train_rows)
    val, d2 = prepare(val_rows)
    print(f"examples: {len(train)} train ({n_train_pages} pages), {len(val)} validation ({n_val_pages} pages); "
          f"dropped as longer than {args.max_len} tokens: {d1 + d2}")

    def loss_of(ids, n_reply):
        # Loss on the final assistant reply only: prompt positions are labelled -100.
        x = torch.tensor([ids], device="cuda")
        labels = torch.tensor([[-100] * (len(ids) - n_reply) + ids[-n_reply:]], device="cuda")
        return model(input_ids=x, labels=labels).loss

    if args.dry_run:
        for ids, n in train[:2]:
            t = time.time()
            loss_of(ids, n).backward()
            torch.cuda.synchronize()
            print(f"example: {len(ids)} tokens, loss+backward {time.time() - t:.1f} s, "
                  f"peak GPU {torch.cuda.max_memory_allocated() / 2**30:.1f} GiB")
        if torch.cuda.max_memory_allocated() / 2**30 > total_gib:
            print("WARNING: peak exceeds the card's memory, so memory spilled into system RAM")
        steps = math.ceil(len(train) / args.accum) * args.epochs
        print(f"dry run done; a full run is {steps} steps")
        return

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    log = (out / "train-log.jsonl").open("a", encoding="utf-8")

    def validate():
        with torch.no_grad():
            return sum(loss_of(ids, n).item() for ids, n in val) / max(1, len(val))

    opt = torch.optim.AdamW(trainable, lr=args.lr, weight_decay=0.0)
    per_epoch = math.ceil(len(train) / args.accum)
    total = per_epoch * args.epochs
    if args.max_steps:
        total = min(total, args.max_steps)
    warmup = max(1, total // 10)

    def lr_at(step):
        if step < warmup:
            return args.lr * (step + 1) / warmup
        return args.lr * 0.5 * (1 + math.cos(math.pi * (step - warmup) / max(1, total - warmup)))

    v = validate()
    print(f"validation loss before training: {v:.4f}")
    log.write(json.dumps({"step": 0, "val_loss": v}) + "\n")
    log.flush()

    rng = random.Random(args.seed)
    step, start = 0, time.time()
    for epoch in range(1, args.epochs + 1):
        order = train[:]
        rng.shuffle(order)
        for i in range(0, len(order), args.accum):
            if step >= total:
                break
            chunk = order[i:i + args.accum]
            for g in opt.param_groups:
                g["lr"] = lr_at(step)
            t = time.time()
            running = 0.0
            for ids, n in chunk:
                loss = loss_of(ids, n) / len(chunk)
                loss.backward()
                running += loss.item()
            torch.nn.utils.clip_grad_norm_(trainable, 1.0)
            opt.step()
            opt.zero_grad(set_to_none=True)
            step += 1
            per_step = (time.time() - start) / step
            print(f"epoch {epoch} step {step}/{total} loss {running:.4f} lr {lr_at(step - 1):.2e} "
                  f"{time.time() - t:.0f} s/step, peak GPU {torch.cuda.max_memory_allocated() / 2**30:.1f} GiB, "
                  f"eta {(total - step) * per_step / 60:.0f} min", flush=True)
            log.write(json.dumps({"epoch": epoch, "step": step, "loss": running}) + "\n")
            log.flush()
        if step >= total and args.max_steps:
            break
        model.save_pretrained(str(out / f"epoch-{epoch}"))   # saved before validation
        v = validate()
        print(f"epoch {epoch}: validation loss {v:.4f}")
        log.write(json.dumps({"epoch": epoch, "step": step, "val_loss": v}) + "\n")
        log.flush()

    if args.max_steps:
        print(f"timing trial done: {(time.time() - start) / max(1, step):.0f} s per step; "
              f"a full run is {per_epoch * args.epochs} steps")
        return

    model.save_pretrained(str(out / "adapter"))
    export_gguf(out)


if __name__ == "__main__":
    main()
