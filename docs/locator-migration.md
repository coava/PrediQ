# Experimental locator migration

[PrediQ](../README.md) · [Quick starts](../README.md#use-prediq-in-your-own-project)

> [!IMPORTANT]
> Locator migration is experimental and excluded from the first release. We plan to ship it after publishing results from self-hosted sites outside the model’s training set.

`migrate` turns the XPath or CSS locators you already have into PrediQ queries. It runs your locator once on the live page to see which elements it selects. A model, local by default, then proposes a typed query for those same elements. PrediQ checks each proposal against them and returns precise feedback when one fails: which condition the target does not meet, or which owner tells two identical copies apart. Code is printed only for a query that selects exactly those elements; otherwise the locator is reported as not converted.

```powershell
cargo run -p prediq-assist --example migrate -- --url URL --xpath EXPR
```

Add `--batch FILE` for one locator per line, `--lang rust` for Rust output, or `--provider openai` for a hosted model. With the default local provider, page content stays on your machine.

## Propose a query for a saved capture

`make propose` asks a local model for a query that selects the saved answer. The model only proposes; PrediQ replays each proposal on the snapshot, returns mismatches as feedback, and prints a query only after it verifies. Start an OpenAI-compatible server first, for example:

```powershell
llama-server -m Qwen3.5-9B-Q8_0.gguf -ngl 99 -c 8192 -fa on --jinja --port 8080 --alias qwen3.5-9b
make propose SNAPSHOT=conformance/customers.json ANSWER=conformance/alex.answer.json
```

The same command works with hosted models: `--provider openai` or `--provider nvidia` with `--model NAME` reads `OPENAI_API_KEY` or `NVIDIA_API_KEY` from the environment, and `--list-models` prints the available names. Keys are never accepted as arguments or written to logs.

## Model training roadmap

- **A small local model for query proposal.** We fine-tune an open model on verified queries from development sites only. The current adapter verifies every task on two held-out sites, 183 of 183 on Gitea and 130 of 130 on MediaWiki, using at most three attempts with PrediQ's feedback. Next come the dataset, the adapter and how they were trained, then reinforcement learning (GRPO) on verified rewards, as specification section 8 describes.
