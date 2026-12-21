# /// script
# requires-python = ">=3.12"
# dependencies = [
#   "torch>=2.11,<2.12",
#   # Fast kernels for Qwen3.5's linear-attention layers need Triton; on Windows
#   # that is triton-windows, whose minor version must pair with torch (2.11 -> 3.7).
#   "triton-windows>=3.7,<3.8; sys_platform == 'win32'",
#   "transformers>=5",
#   "peft",
#   "bitsandbytes",
#   "accelerate",
#   "jinja2",
# ]
# [tool.uv.sources]
# torch = { index = "pytorch-cu128" }
# [[tool.uv.index]]
# name = "pytorch-cu128"
# url = "https://download.pytorch.org/whl/cu128"
# explicit = true
# ///
"""QLoRA fine-tune of Qwen3.5-9B on an exp8 SFT dataset (learning note 13).

Run through exp10-train.ps1, or directly:
  uv run scripts/learn/sft_lora.py DATA.jsonl OUT_DIR --base D:/zModels/Qwen/Qwen3.5-9B [--dry-run]

- The base model is loaded in 4-bit (NF4); only small LoRA matrices are trained.
- Only the final assistant reply is learned. Everything before it (system prompt,
  task, and in repair mode the earlier failed replies and feedback) is context.
- The prompt is built exactly as llama-server builds it for propose
  (chat template with enable_thinking=false), so training matches inference.
- A validation split is held out by page (snapshot), never by row, so the same page
  never appears on both sides.
- Logits are computed only for the reply tokens: Qwen's vocabulary has 248k entries
  and full-sequence logits alone would need several GB.
"""
import argparse
import json
import math
import os
import random
import sys
import time
from pathlib import Path


def load_rows(path):
    rows = [json.loads(line) for line in Path(path).read_text(encoding="utf-8").splitlines() if line.strip()]
    for row in rows:
        if row["messages"][-1]["role"] != "assistant":
            sys.exit("every example must end with the assistant reply")
    return rows


def encode(tokenizer, messages, max_len):
    """Token ids for prompt + reply, and how many trailing ids are the reply."""
    prompt = tokenizer.apply_chat_template(
        messages[:-1], tokenize=False, add_generation_prompt=True, enable_thinking=False
    )
    reply = messages[-1]["content"] + "<|im_end|>"
    p = tokenizer(prompt, add_special_tokens=False)["input_ids"]
    r = tokenizer(reply, add_special_tokens=False)["input_ids"]
    if len(p) + len(r) > max_len:
        return None
    return p + r, len(r)


def split_by_page(rows, val_fraction, seed):
    # Whole pages go to validation until it holds about val_fraction of the rows.
    # No page may supply more than a quarter of it, so validation spans several
    # pages: one big page would measure that page, not generalization.
    # A page is its family (site/page) when the dataset names one, so hard variants of
    # a page never validate against training on the page itself; else its snapshot.
    def page_of(r):
        return r["metadata"].get("family") or r["metadata"]["snapshot_id"]

    per_page = {}
    for r in rows:
        per_page[page_of(r)] = per_page.get(page_of(r), 0) + 1
    pages = sorted(per_page)
    random.Random(seed).shuffle(pages)
    target = val_fraction * len(rows)
    val_pages, held = set(), 0
    for page in pages:
        if held >= target:
            break
        if per_page[page] <= max(1, target / 4) and held + per_page[page] <= 1.5 * target:
            val_pages.add(page)
            held += per_page[page]
    n_val = len(val_pages)
    train = [r for r in rows if page_of(r) not in val_pages]
    val = [r for r in rows if page_of(r) in val_pages]
    return train, val, len(pages) - n_val, n_val


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("data")
    ap.add_argument("out")
    ap.add_argument("--base", default="D:/zModels/Qwen/Qwen3.5-9B")
    ap.add_argument("--epochs", type=int, default=3)
    ap.add_argument("--lr", type=float, default=2e-4)
    ap.add_argument("--rank", type=int, default=16)
    ap.add_argument("--accum", type=int, default=8, help="examples per optimizer step")
    ap.add_argument("--max-len", type=int, default=4096, help="drop longer examples (lower it on out-of-memory)")
    ap.add_argument("--val", type=float, default=0.1, help="fraction of pages held out for validation loss")
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--gpu-fraction", type=float, default=0.92,
                    help="cap on the GPU memory PyTorch may hold; keeps Windows from spilling into system RAM")
    ap.add_argument("--dry-run", action="store_true", help="tokenize and report; load no model")
    args = ap.parse_args()

    from transformers import AutoTokenizer

    tokenizer = AutoTokenizer.from_pretrained(args.base)
    rows = load_rows(args.data)
    train_rows, val_rows, n_train_pages, n_val_pages = split_by_page(rows, args.val, args.seed)

    def prepare(subset):
        out, dropped = [], 0
        for r in subset:
            e = encode(tokenizer, r["messages"], args.max_len)
            if e is None:
                dropped += 1
            else:
                out.append(e)
        return out, dropped

    train, d1 = prepare(train_rows)
    val, d2 = prepare(val_rows)
    lengths = sorted(len(ids) for ids, _ in train + val)
    replies = sorted(n for _, n in train + val)
    print(f"examples: {len(train)} train ({n_train_pages} pages), {len(val)} validation ({n_val_pages} pages)")
    print(f"dropped as longer than {args.max_len} tokens: {d1 + d2}")
    if lengths:
        print(f"tokens per example: median {lengths[len(lengths) // 2]}, max {lengths[-1]}; "
              f"reply tokens: median {replies[len(replies) // 2]}, max {replies[-1]}")
    steps = math.ceil(len(train) / args.accum) * args.epochs
    print(f"optimizer steps: {steps} ({args.epochs} epochs x {math.ceil(len(train) / args.accum)})")
    if args.dry_run or not train:
        return

    # Varied sequence lengths fragment the CUDA cache. Split big blocks less and
    # reclaim cached ones early, so the cache stays near what is really in use.
    os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "garbage_collection_threshold:0.8,max_split_size_mb:256")
    import torch
    from peft import LoraConfig, get_peft_model
    from transformers import AutoModelForImageTextToText, BitsAndBytesConfig

    if not torch.cuda.is_available():
        sys.exit("CUDA is not available to PyTorch")
    # On Windows the driver silently moves overflow to system RAM (several times
    # slower) instead of failing. A cap makes PyTorch free its own cache first.
    torch.cuda.set_per_process_memory_fraction(args.gpu_fraction)
    torch.manual_seed(args.seed)
    model = AutoModelForImageTextToText.from_pretrained(
        args.base,
        dtype=torch.bfloat16,
        device_map={"": 0},
        quantization_config=BitsAndBytesConfig(
            load_in_4bit=True,
            bnb_4bit_quant_type="nf4",
            bnb_4bit_compute_dtype=torch.bfloat16,
            bnb_4bit_use_double_quant=True,
        ),
    )
    model.config.use_cache = False
    # Not peft's prepare_model_for_kbit_training: it casts every unquantized weight
    # to float32, and Qwen's two 248k-token embedding tables would grow from ~4 GB
    # to ~8 GB, overflowing a 12 GB card. Checkpointing alone is enough here.
    # Non-reentrant checkpointing needs no input that requires grad.
    model.gradient_checkpointing_enable(gradient_checkpointing_kwargs={"use_reentrant": False})
    # The input embedding table (248k x 4096 bf16, ~1.9 GiB) is frozen and only
    # looked up, ~2,000 rows per example. Keep it in system RAM, look up on the CPU
    # and pass inputs_embeds, freeing its GPU memory for activations.
    gpu_emb = model.get_input_embeddings()
    cpu_emb = torch.nn.Embedding.from_pretrained(gpu_emb.weight.detach().to("cpu"), freeze=True)
    gpu_emb.weight = torch.nn.Parameter(
        torch.empty(0, gpu_emb.weight.shape[1], dtype=gpu_emb.weight.dtype, device="cuda"),
        requires_grad=False)
    torch.cuda.empty_cache()
    # Text layers only, and only projections llama.cpp's LoRA converter maps for Qwen3.5.
    # The MLP is in every layer, so all 32 layers still adapt.
    model = get_peft_model(model, LoraConfig(
        r=args.rank,
        lora_alpha=2 * args.rank,
        # No dropout, so the model stays in train mode throughout (see below) and
        # validation is still deterministic.
        lora_dropout=0.0,
        target_modules=r".*language_model\.layers\.\d+\.(self_attn\.(q|k|v|o)_proj|mlp\.(gate|up|down)_proj)",
        task_type="CAUSAL_LM",
    ))
    model.print_trainable_parameters()
    print(f"GPU memory after load: {torch.cuda.memory_allocated() / 2**30:.1f} GiB")

    params = [p for p in model.parameters() if p.requires_grad]
    opt = torch.optim.AdamW(params, lr=args.lr, weight_decay=0.0)
    warmup = max(1, steps // 10)

    def lr_at(step):  # linear warmup, then cosine decay to 10%
        if step < warmup:
            return args.lr * (step + 1) / warmup
        t = (step - warmup) / max(1, steps - warmup)
        return args.lr * (0.1 + 0.9 * 0.5 * (1 + math.cos(math.pi * t)))

    def loss_of(ids, n_reply):
        x = torch.tensor([ids])
        embeds = cpu_emb(x).to("cuda")  # text only, so positions are simply 0..len-1
        # Keep the logits that predict the reply: positions len-n_reply-1 .. len-2.
        logits = model(inputs_embeds=embeds, logits_to_keep=n_reply + 1).logits[0, :-1].float()
        target = x[0, -n_reply:].to("cuda")
        return torch.nn.functional.cross_entropy(logits, target)

    @torch.no_grad()
    def validate():
        if not val:
            return float("nan")
        # No model.eval()/model.train() here: in transformers 5 each mode switch
        # re-resolves the hub GPU kernels over the network, and a rate limit (HTTP 429)
        # then crashes the run. With no dropout, train mode gives the same loss.
        return sum(loss_of(ids, n).item() for ids, n in val) / len(val)

    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    log = (out / "train-log.jsonl").open("a", encoding="utf-8")
    # The one mode switch of the run (it enables gradient checkpointing). It may
    # contact the Hugging Face hub, so retry through a short rate limit.
    for attempt in range(1, 4):
        try:
            model.train()
            break
        except Exception as e:  # noqa: BLE001 - hub errors vary by library version
            if attempt == 3:
                raise
            print(f"model.train() failed ({type(e).__name__}); retrying in 60 s", flush=True)
            time.sleep(60)
    print(f"validation loss before training: {validate():.4f}")
    step, started = 0, time.time()
    for epoch in range(1, args.epochs + 1):
        order = list(range(len(train)))
        random.Random(args.seed + epoch).shuffle(order)
        for start in range(0, len(order), args.accum):
            batch = order[start:start + args.accum]
            for g in opt.param_groups:
                g["lr"] = lr_at(step)
            running = 0.0
            for k, i in enumerate(batch, 1):
                ids, n = train[i]
                t0 = time.time()
                loss = loss_of(ids, n) / len(batch)
                loss.backward()
                running += loss.item()
                if step == 0:  # show speed early: the first step is the slowest to appear
                    print(f"  example {k}/{len(batch)}: {len(ids)} tokens, {time.time() - t0:.1f} s, "
                          f"peak {torch.cuda.max_memory_allocated() / 2**30:.1f} GiB, "
                          f"reserved {torch.cuda.memory_reserved() / 2**30:.1f} GiB", flush=True)
            torch.nn.utils.clip_grad_norm_(params, 1.0)
            opt.step()
            opt.zero_grad(set_to_none=True)
            step += 1
            per_step = (time.time() - started) / step
            print(f"epoch {epoch} step {step}/{steps} loss {running:.4f} lr {lr_at(step - 1):.2e} "
                  f"peak {torch.cuda.max_memory_allocated() / 2**30:.1f} GiB "
                  f"reserved {torch.cuda.memory_reserved() / 2**30:.1f} GiB "
                  f"eta {(steps - step) * per_step / 60:.0f} min", flush=True)
            log.write(json.dumps({"epoch": epoch, "step": step, "loss": running}) + "\n")
        model.save_pretrained(out / f"epoch-{epoch}")  # save first: never lose an epoch
        log.flush()
        v = validate()
        print(f"epoch {epoch} validation loss {v:.4f}")
        log.write(json.dumps({"epoch": epoch, "val_loss": v}) + "\n")
        log.flush()
    model.save_pretrained(out / "adapter")
    tokenizer.save_pretrained(out / "adapter")
    print(f"adapter saved to {out / 'adapter'}")


if __name__ == "__main__":
    main()
