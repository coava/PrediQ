# Learning experiments with `propose`

Hands-on experiments for [the agentic RL learning notes](../../docs/prediq_agentic_rl_learning_notes.md). Each script builds what it needs, runs from any folder and writes logs to `target/learn/`.

Start llama-server first, in its own terminal:

```powershell
llama-server -m D:\zModels\Qwen\Qwen3.5-9B-GGUF\Qwen3.5-9B-Q8_0.gguf -ngl 99 -c 8192 -fa on --jinja --port 8080 --alias qwen3.5-9b
```

| Script | Learn | Note | Time |
|---|---|---|---|
| `exp1-watch.ps1` | The propose → verify → feedback loop | 7 | ~10 s |
| `exp2-pass-rate.ps1` | pass@1 vs pass@3 with feedback | 8 | ~2 min |
| `exp3-temperature.ps1` | Temperature, variety and why GRPO samples hotter | 3 | ~1 min |
| `exp6-reward-hack.ps1` | A query that verifies but is brittle | 4 | ~5 s, no model |
| `exp7-grpo-group.ps1` | Rewards and GRPO advantages by hand; check with `-Reuse -ShowAnswer` | 4, 7 | ~1 min |
| `teacher.ps1` | A hosted teacher model (OpenAI or NVIDIA) on the same task; compare with Qwen | 9a | ~30 s |
| `exp8-sft.ps1 [-Mode repair]` | Build an SFT dataset from run logs: verified and re-verified only, no NVIDIA, no held-out sites, no duplicates | 9, 9a, 12 | seconds |
| `exp9-record-site.ps1 -Url URL -Name NAME` | Record one page of your site and mine single-element tasks from it | 5, 9 | ~20 s |
| `exp9-record-sitemap.ps1 -Sitemap URL -Site NAME` | Record and mine every page of a sitemap, removing header/footer duplicates across pages; resumable | 10 | ~20 s per page |
| `exp9-run-tasks.ps1 -Name NAME` | Run propose on every mined task of a page, or of a whole site with `-Name SITE/*`; repeated vs unique labels. `-Provider openai` or `nvidia` for the teachers | 8, 9 | ~3 s per task locally |
| `exp9-compare.ps1 -Name NAME` | Per task, which models verified it; coverage of two teachers together | 8, 9a | instant |
| `exp10-train.ps1 [-DryRun]` | QLoRA fine-tune of Qwen3.5-9B on `sft-final.jsonl`, validation split by page, adapter converted to GGUF for `llama-server --lora`. Stop llama-server first | 13 | ~1–3 h |
| `exp11-train-qwen4.ps1 [-DryRun \| -Steps 3 \| -Export N]` | LoRA fine-tune of Qwen4-35B-A3B with Unsloth, directly on Unsloth's 4-bit GGUF (layers streamed from RAM); same data and split as exp10. Dry run, then a timed trial, then the full run; `-Export N` turns the saved epoch N into `q4sft1-eN` | 14 | ~2 h (78 steps × 87 s) |
| `exp12-harden.ps1` | Hard variants of the development pages (woo, igood): the block around each target is copied exactly into another named region, so only a scope by owner finds it. Writes `sites\hard` | 14 | seconds |
| `exp12-hard-data.ps1 -Model q4sft1-e1` | Training set weighted toward the tasks that model missed on the first try: all finals, the hard finals again, and the hard repair conversations. Writes `sft-hard.jsonl` | 14 | seconds |
| `serve.ps1 [-Lora sft1 \| -Qwen4 [-Lora q4sft1] \| -Qwen38]` | Start llama-server with the base model, a trained adapter, Qwen4-35B-A3B (experts in RAM) with or without its adapter, or dense Qwen3.8-27B (split GPU/CPU); run in its own terminal | 13 | stays running |

Options: `-Runs N` on experiments 2, 3 and 7; `-Temperatures 0,0.5,1.0` on experiment 3.

Experiments 4 and 5 change code, so they have no script:

- **4. Feedback ablation:** in `crates/prediq-assist/src/verify.rs`, replace `"  (contains the TARGET)"` with `""`, then run experiment 2. Undo afterwards.
- **5. Few-shot ablation:** in `crates/prediq-assist/src/lib.rs`, delete the two `Example excerpt: … Query: …` blocks from `SYSTEM_PROMPT`, then run experiment 2. Undo afterwards.

If PowerShell refuses to run scripts, use `pwsh -File .\scripts\learn\exp1-watch.ps1`.

`teacher.ps1` reads `OPENAI_API_KEY` or `NVIDIA_API_KEY` from `scripts\.env` (or `.env` at the repo root), one `NAME=value` per line, and falls back to keys saved with `setx`. `.env` is listed in `.gitignore`. Never paste keys into a chat or commit them. Check each provider's terms before using its output as training data.
