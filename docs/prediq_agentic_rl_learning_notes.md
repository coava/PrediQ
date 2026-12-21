# Agentic RL Learning Notes

Concepts explained while building PrediQ's AI track. Companion to a personal agentic RL study plan; the plan weeks below refer to it. Each note says what the concept is, why it mattered in the PrediQ work, and the question an expert would ask.

| # | Note | Plan weeks | Date |
|---|---|---|---|
| 1 | [Quantization](#1-quantization) | 3–4 | 2026-12-15 |
| 2 | [Why training needs the full weights (gradients, optimizer state, LoRA, QLoRA)](#2-why-training-needs-the-full-weights) | 3–4 | 2026-12-15 |
| 3 | [Tokens, temperature and constrained decoding](#3-tokens-temperature-and-constrained-decoding) | 3–6 | 2026-12-15 |
| 4 | [Verifiable rewards](#4-verifiable-rewards) | 5–8 | 2026-12-15 |
| 5 | [Held-out evaluation](#5-held-out-evaluation) | 9–10 | 2026-12-15 |
| 6 | [Schema key order in constrained decoding](#6-schema-key-order-in-constrained-decoding) | 3–6 | 2026-12-15 |
| 7 | [Feedback loops, trajectories and multi-turn rewards](#7-feedback-loops-trajectories-and-multi-turn-rewards) | 5–8 | 2026-12-15 |
| 8 | [Pass rates are noisy: pass@k and sample size](#8-pass-rates-are-noisy-passk-and-sample-size) | 9–10 | 2026-12-15 |
| 9 | [What "RL training data" means: tasks, trajectories and rejection sampling](#9-what-rl-training-data-means-tasks-trajectories-and-rejection-sampling) | 3–8 | 2026-12-15 |
| 10 | [How much SFT data: size, diversity and near-duplicates](#10-how-much-sft-data-size-diversity-and-near-duplicates) | 5–8 | 2026-12-15 |
| 11 | [Check the pipeline before blaming the model](#11-check-the-pipeline-before-blaming-the-model) | 7, 9 | 2026-12-15 |
| 12 | [When to stop prompting and start training](#12-when-to-stop-prompting-and-start-training) | 7, 9, 11 | 2026-12-16 |

---

## 1. Quantization

**Context:** choosing the Qwen3.5-9B file to run on the RTX 3060 (12 GB) and the Mac mini (24 GB).

A model is billions of numbers (weights). Normally each is stored in 16 bits (BF16), so 9B parameters × 2 bytes ≈ 18 GB. Quantization stores them with fewer bits:

| Format | Bits per weight | Qwen3.5-9B size |
|---|---|---|
| BF16 | 16 | 18 GB |
| Q8_0 | ~8.5 | 9.5 GB |
| Q4_K_M | ~4.8 | 5.7 GB |

Fewer bits means less memory and faster runs, but small rounding errors in every weight. 8-bit is nearly lossless; 4-bit loses a little; 2-bit loses a lot.

We picked **Q8_0** because it fits entirely in the 3060's GPU memory. A model that spills into system RAM runs much slower, so this matters for speed.

**Expert question:** did quantization change accuracy on *our* task? Don't assume. Run the 50-case benchmark on Q8_0 and Q4_K_M and compare.

## 2. Why training needs the full weights

**Context:** why we downloaded both the 9.5 GB GGUF and the 19 GB safetensors.

Running a model only needs the weights. **Training** also needs, for every trained weight:

- a **gradient**: which direction to nudge it, and how much;
- **optimizer state**: Adam keeps two running averages per weight.

Full fine-tuning of 9B therefore needs roughly 4–8× the model's size in memory, far beyond 12 GB.

- **LoRA** freezes the original weights and trains small add-on matrices, maybe 0.1–1% of the size. Only those get gradients and optimizer state.
- **QLoRA** additionally stores the frozen weights in 4-bit, so a 9B model fits in about 6 GB.

Training starts from the original safetensors, which are used to build the 4-bit training copy. GGUF is a format for running models only. The trained LoRA adapter is small and can be applied on both the PC and the Mac.

**Expert question:** is the LoRA rank (adapter size) big enough to learn the task, but small enough not to memorize the training set?

## 3. Tokens, temperature and constrained decoding

**Context:** designing `QueryProposer`, which asks the model for typed-query IR JSON.

The model doesn't write text directly. At each step it outputs a probability for every possible next **token** (a word piece), and one is picked.

- **Temperature** controls the randomness of that pick. For PrediQ proposals use a low value (about 0–0.3), because we want the most likely answer.
- **Constrained decoding** blocks any token that would break the JSON Schema, so the output is always valid IR. The model can still be *wrong*, but never *malformed*. PrediQ's verifier then decides whether it's right.

**Link to GRPO:** during training you deliberately use a *higher* temperature to get several different answers to the same prompt (a "group"). The verifier scores each one. Answers that score better than the group's average are reinforced. How much better than average an answer is, is its **advantage** (covered properly in weeks 5–6).

**Expert question:** does the temperature used in evaluation match what users will run? Report it with every result.

### 3a. What Qwen actually receives and how one token is chosen (added 2026-12-15)

**Input.** Our code sends chat messages (system: rules, vocabulary and 2 examples; user: task and page excerpt). llama-server's **chat template** joins them into one string with role markers: `<|im_start|>system … <|im_end|><|im_start|>user … <|im_end|><|im_start|>assistant <think></think>`. The empty `<think></think>` is how `enable_thinking: false` skips the reasoning phase. That string becomes **994 tokens**; for example `pat@example.test` is `pat` + `@example` + `.test`.

**The model has no memory between calls.** Each retry resends the whole conversation with the previous answer and the feedback appended. The server reuses the already-computed prefix (the **KV cache**), so a resend costs little.

**One step of generation:**

1. A forward pass gives a score (logit) for every token in the vocabulary (about 250k).
2. The **grammar** built from the JSON Schema sets every token that would break the schema to probability 0.
3. **Temperature** reshapes what's left; one token is sampled.
4. The token is appended, the grammar state advances, and the loop repeats until the JSON object closes (about 150–250 tokens).

**Measured:** after `…"scopes":[{"op":"` the model gives `eq` 0.99 and `and` 0.01. That 99% preference for a simple condition is why the first answer is usually the too-broad scope `tag = tr`. The grammar can't fix that: it only removes *invalid* tokens and never picks between valid ones. Feedback fixes it at run time; training fixes it in the weights.

**The grammar follows the generated text, not the prompt.** When a partial answer was pasted into the prompt, the grammar still began at the start of a JSON object and allowed only `{`.

## 4. Verifiable rewards

**Context:** asking whether Qwen3.5-9B is good enough for RL training on PrediQ.

RL works best when a program can score each answer automatically, with no human or AI judge involved. This is often called **RL with verifiable rewards (RLVR)**. PrediQ's verifier is exactly such a program: did the query find the right element, exactly once, and does it still work after the page is perturbed?

Small models gain the most from RL on tasks that are both:

- **narrow:** one output format and one vocabulary, not broad world knowledge;
- **verifiable:** the reward is computed, not guessed.

PrediQ's query proposal is both, which is why 9B is a good size for it. Multi-step agent episodes (spec §7–8) are harder: longer context, and the reward arrives only at the end.

Practical consequences:

- RL training needs **open weights**. You can't run GRPO on a hosted API model.
- Do **SFT first** (learn from verified correct examples), then GRPO. SFT is cheaper and usually gives the biggest single jump.
- Debug the pipeline on a **small model first** (Qwen3.5-2B), because training steps are about four times faster.

**Expert question:** can the policy get reward without doing the task? This is **reward hacking**. Test it with deliberately bad policies (always abstain, always pick the first row, claim success without saving) and confirm they earn no credit. Spec §7.3 requires this.

## 5. Held-out evaluation

**Context:** the 50-case benchmark split (8 development + 2 held-out cases per group) and measuring base → SFT → GRPO.

A model is only useful if it works on problems it has never seen. So keep some cases out of everything: no training, no prompt examples, no tuning. These are **held-out** cases. Report results on them separately.

If held-out cases leak into training (even as few-shot prompt examples), the score measures memorization, not skill. This is called **evaluation leakage**.

In PrediQ:

- few-shot prompt examples come only from development cases;
- related templates stay together on one side of the split, so near-duplicates don't leak;
- base, SFT and GRPO results are compared on the same held-out cases.

**Expert question:** is the evaluation set independent of the training set, and does the improvement hold on unfamiliar layouts? These are the same questions as in section 3 of the strategy document.

## 6. Schema key order in constrained decoding

**Context:** the first live `QueryProposer` run with Qwen3.5-9B returned `{"op":"has_class","value":""}` on every attempt.

Constrained decoding (note 3) turns the JSON Schema into a grammar. llama.cpp's grammar writes object properties **in the order the schema lists them**. Rust's `serde_json::Value` sorts keys alphabetically, so the schema we sent put `args`, `left` and `value` before `op`. The model then had to write operands before it had decided which operator it was writing, and it fell into a degenerate answer. Sending the schema in file order (`version, operation, scopes, predicate`; `op` first) fixed it at once: same model, same prompt.

The lesson: **output structure is part of the prompt.** The model writes left to right, so put the field that decides everything else (`op`, a plan, a label) first. The same idea is why "think, then answer" helps: later tokens can depend only on earlier ones.

**Expert question:** when constrained output looks oddly bad, check the grammar or schema before you blame the model.

## 7. Feedback loops, trajectories and multi-turn rewards

**Context:** `Assistant::propose` replays each proposal and sends the failure back as a new user message, for up to 3 attempts.

On the customer table the model's first answer was usually wrong: it treated `scopes` as a list of AND conditions, so the `tr` scope matched both rows. What fixed it was **feedback quality**, not a bigger model:

| Feedback | Result |
|---|---|
| "Scope 0 matched 2: `table > tr`, `table > tr`" | 1 of 3 runs verified; the rows looked identical |
| + mark the row that "(contains the TARGET)" + a concrete repair hint | 10 of 10 verified, about 2.6 attempts |
| + each row's text (`tr containing "alex@example.test Edit"`) | 8 of 10 verified (see note 8 on why that is not worse) |

Each run stores its full **trajectory**: prompt → answer → feedback → answer → … → verdict (`Proposal::transcript`, `Attempt::feedback`). That record is the raw material for training:

- **SFT data:** keep the verified final answer (or the whole repair conversation) as a correct example.
- **RL reward shaping:** a multi-turn reward can pay less when more attempts were needed, for example 1.0 / 0.7 / 0.4. That pushes the model to get it right first time instead of relying on the loop.

**Expert question:** does the reward depend only on the final verdict, or also on how the model got there? A per-attempt discount rewards efficiency. Rewarding intermediate steps (process rewards) is harder to make hack-proof.

## 8. Pass rates are noisy: pass@k and sample size

**Context:** after a feedback-wording change the customer case went from 10/10 to 8/10 verified.

With temperature above 0 every run differs, so a pass rate is an *estimate*. With 10 runs, 8/10 and 10/10 are well within each other's error bars: a 95% interval for 8/10 is roughly 0.49–0.94. Neither result shows the change helped or hurt. Don't tune a prompt against one case; that overfits it just as training would (note 5).

Terms you will see in papers:

- **pass@1:** chance that a single sample is correct.
- **pass@k:** chance that at least one of k samples is correct. Our retry loop is close to "pass@3 with feedback", which is easier than pass@1, so report which one you measured.

To compare two variants, run both on the **same set of cases** with many samples each, and look at per-case differences (a paired comparison), not two headline numbers.

**Expert question:** how many cases and samples per case were used, and is the difference larger than the run-to-run noise?

## 9. What "RL training data" means: tasks, trajectories and rejection sampling

**Context:** "so we're basically generating RL training data?" — about `make propose` with `--log`.

Partly. The loop produces three different things, and each method uses a different one:

| Output | Used by | How |
|---|---|---|
| **Tasks** (snapshot + trusted answer) | GRPO | The prompts. The model generates fresh answers *during* training. |
| **Verifier** (replay + compare) | GRPO | The reward function, called on every sampled answer. |
| **Trajectories** (`--log` JSONL) | SFT, diagnosis | Verified answers become correct examples. Failures show where the model goes wrong. |

The key difference:

- **SFT is offline:** it learns from a fixed dataset collected beforehand. Here, the logged verified queries.
- **GRPO is online:** it doesn't train on stored answers. Each step samples a new group of answers from the *current* model and scores them with the verifier (note 3). Old answers came from an older model, so they no longer represent what it does now.

So for RL, the scarce resource is **tasks**, not logs. Today we have one task (Alex's Edit button). The 50 benchmark cases, `make record` on real sites and generated layout variants are how we get hundreds.

Keeping only the model's own verified answers and fine-tuning on them is called **rejection sampling fine-tuning** (also RFT, or STaR in the literature). It's a cheap first step between SFT and GRPO: generate many, keep what the verifier accepts, train, repeat. Its limit: it never learns from failures, and it can't learn tasks the model never solves even once. GRPO's advantage signal (better or worse than the group) uses failures too.

### 9a. Distillation (added 2026-12-15)

**Distillation** means a stronger *teacher* model writes the labels and the smaller *student* (our Qwen3.5-9B) is fine-tuned on them. It fills the gap rejection sampling leaves: the teacher can solve tasks the student never solves.

Rules for PrediQ:

- **Check the teacher's license.** Open-weight models under permissive licenses (for example Apache-2.0 Qwen models) allow it. Hosted commercial APIs usually forbid using their output to train competing models. Read the terms before generating any data.
- **Still verify every label.** Teacher answers are guesses too. Run them through the same replay verifier and robustness filter.
- **Run it offline.** Label generation is a batch job, so a slow teacher is fine. A mixture-of-experts teacher with few active parameters can run on the PC with its experts in system RAM.
- **Two sets of terms apply: the model's license and the service's terms.** Example (checked 2026-12-15): `nemotron-3.5-super-vl-120b-a12b` is under OpenMDW-1.1, which puts no restriction on outputs. But calling it through NVIDIA's free API trial is governed by the NVIDIA API Trial Terms of Service (v. September 19, 2025): trial use is for internal testing and evaluation only, with no production use of Generated Content (§1.2, §1.4); you may not distribute Generated Content (§4.2); and NVIDIA may use your inputs and outputs to improve its products (§3.3). So the trial is fine for *comparing* teachers, but labels meant for a published dataset or a shipped model need a paid subscription or self-hosted weights.
- **Read the usage policy, not only the contract.** OpenAI (checked 2026-12-15): the Services Agreement (effective 2026-01-01, §3.3(e)) bars using Output "to develop artificial intelligence models that compete with OpenAI's products and services". The Usage Policies (effective 2026-11-20) go further: no generating, labelling, selecting or validating training data "for models that are intended as alternatives to or substitutes for OpenAI models or services". Evaluation and benchmarking are explicitly allowed. Whether a fine-tuned open model counts as a "substitute" is a question of interpretation, so ask the provider before publishing.
- **Mind the style gap.** If the teacher's answers use patterns the student can't learn from the prompt alone, training on them works poorly. Prefer, for each task, the simplest verified answer from any source.

**Expert question:** where does each training example come from: a human, a stronger model, or the model itself filtered by a verifier? And are the tasks used for training separate from the ones used for evaluation (note 5)?

## 10. How much SFT data: size, diversity and near-duplicates

**Context:** "is only 20–30 data enough for SFT?" after mining 34 tasks from the igood.us home page.

No. Rough orders of magnitude for LoRA fine-tuning a ~9B model on one narrow, structured task:

| Examples | What it can teach |
|---|---|
| ~30 | Almost nothing reliable; it mostly memorizes those pages |
| a few hundred | Output style and common patterns |
| ~1,000–3,000 varied | A strategy that transfers to new layouts |

**Diversity matters more than count.** 34 tasks from one page are one layout seen 34 times. What the model must learn here is a *strategy*: find the owner (card, row, landmark) and add a distinguishing condition. Only many different layouts teach that. Constrained decoding already guarantees valid JSON, so format isn't what SFT needs to teach.

**Near-duplicates inflate the count.** The header and footer appear on every page of a site, so "Blog link in the footer" mined from 20 pages is one example, not 20. Deduplicate by (element structure, answer pattern) before counting.

**The evaluation set needs size too.** By note 8, telling 70% from 80% apart needs on the order of 100+ held-out tasks.

Ways to get more varied tasks:

1. **More pages per site:** list, detail, article and form pages, found through the sitemap.
2. **More sites you own** or have permission to use. Never use other sites' pages without permission.
3. **Generated layouts:** a fixture generator that varies wrappers, order, duplicate labels and regenerated ids (spec §8.2).
4. **Perturbed copies:** the same task on a shuffled or re-wrapped snapshot, which also trains robustness.
5. **Varied hints:** the same target with an XPath, a description, or no hint.

**Expert question:** how many *distinct layouts* are in the training set, and how many examples are left after deduplication?

## 11. Check the pipeline before blaming the model

**Context:** on igood-home, local Qwen verified 10/34 while gpt-6.3-astra verified 34/34, and Qwen failed even unique labels such as `Privacy Policy`.

Reading the run logs showed why. The excerpt shortened long values with `…`, for example `href="https://igood-studio.itch.io/color-sort-…"`. Qwen copied the shortened value, `…` included, into an `eq` condition. No element has that exact href, so its narrowing step failed and the query stayed ambiguous on every attempt (72 of 91 attempts were *ambiguous*). The large teachers recognised the `…` as a truncation and wrote around it; the 9B model did not.

Fixes: longer clip limits (80 characters) and an explicit prompt rule (never copy `…`; use `starts_with` or another condition).

Lessons:

1. **A big gap between student and teacher on easy tasks is a pipeline smell.** Read a few failing trajectories before concluding the model is weak.
2. **The observation is part of the task.** Anything lossy in it (truncation, hidden attributes, omitted siblings) is a trap that small models fall into first.
3. **Fixing the pipeline is cheaper than training.** SFT on these logs would have taught Qwen to work around a bug in the excerpt instead of a real skill.
4. **Re-measure after every pipeline change.** Old run logs no longer describe the current prompt; keep them apart from new ones.

## 12. When to stop prompting and start training

**Context:** on igood-home, local Qwen went 10 → 12 → 13 of 34 across three pipeline fixes (truncation, target-in-scope feedback, an owner rule in the prompt). gpt-6.3-astra verified 34/34.

The fixes changed *how* Qwen failed, not how often. First it put target conditions in scopes; after the feedback it chose the right owner (the game card) but split the owner's conditions over several scopes. A counterfactual replay of its failed queries measured the ceiling of further prompt work:

| Automatic repair of Qwen's own failed queries | Tasks fixed (of 21) |
|---|---|
| Merge all scopes into one `and` scope | 4 |
| Drop the scopes, keep the predicate | 7 |
| Either | 8 |

So even perfect structural feedback would leave about 13 tasks unsolved. Those need a distinguishing condition (the card *titled* Bloxit) that Qwen never finds. That is missing skill, not a pipeline bug.

Lessons:

1. **Fix the pipeline first** (note 11): bugs in the observation or feedback would be baked into training data.
2. **Measure the ceiling of the next prompt fix** before writing it. Counterfactual replays are cheap because the verifier is deterministic.
3. **A plateau with a large teacher gap is the signal to train.** The teacher's verified trajectories show the right structure hundreds of times. SFT teaches it; GRPO then sharpens it against the verifier.
4. **Keep the prompt fixed once training starts.** A model fine-tuned on one prompt is evaluated with that prompt.

## 13. The first fine-tune: QLoRA, loss masking and an honest validation split

**Context:** 247–293 verified teacher trajectories (note 10), an RTX 3060 with 12 GB and Qwen3.5-9B. Script: `exp10-train.ps1`.

**Why not train every weight?** Full fine-tuning keeps weights, gradients and optimizer state for 9 billion parameters, more than 100 GB. Two tricks make it fit in 12 GB:

| Trick | What it does | Memory |
|---|---|---|
| **LoRA** | Freezes the model and learns a small low-rank change `W + B·A` for chosen weight matrices (rank 16). Only A and B get gradients | ~40 M trained parameters instead of 9 B |
| **QLoRA** | Stores the frozen weights in 4-bit NF4 and computes in bf16 | ~5 GB for the transformer layers instead of ~18 GB |

The result is a small adapter file (tens of MB). llama-server applies it on top of the unchanged GGUF with `--lora`, so the base model stays as it is and you can compare with and without the adapter.

**Loss masking:** the model learns only the final reply, about 115 tokens, not the 2,000-token prompt. Learning to reproduce the page excerpt would waste capacity and teach nothing useful. In repair mode the earlier failed replies and feedback are context too, so the model learns to *fix* a query, never to *make* the mistake. The script also computes logits only for reply tokens. With a 248k-token vocabulary, logits for the whole prompt would need several GB.

**Train exactly as you infer.** The prompt is rendered with the same chat template llama-server uses, including `enable_thinking=false` (an empty `<think></think>` block). If training and serving formats differ, the adapter learns a format it never sees later.

**Validation split by page, not by row.** Rows from one page share most of their prompt. Splitting rows randomly puts near-copies on both sides, so validation loss looks great and means nothing. Whole pages are held out instead. Remove pages recorded twice (`exp8-sft.ps1 -Exclude igood-home`) for the same reason.

**Reading the numbers:**

- **Train loss falls, validation loss falls:** it is learning.
- **Validation loss turns up while train loss keeps falling:** overfitting. Use the adapter from the epoch with the lowest validation loss (`epoch-N`) or train fewer epochs.
- **Loss is not the goal; the verifier is.** The real test is the held-out score: `exp9-run-tasks.ps1 -Name forum/* -Model sft1` before and after training. Forum pages were never seen by the teacher or the trainer.

Lessons:

1. **Adapters make experiments cheap:** the base model never changes, and each run produces one small file to compare.
2. **Mask the loss to what you want learned.**
3. **Split by the unit that can leak** (page, site), never by row.
4. **Judge the model with the verifier on held-out tasks, not with loss.**

**Result of the first run (sft1, 2026-12-17):** 205 astra trajectories from igood and woo, 3 epochs, about 1 hour on the RTX 3060. Validation loss fell from 0.140 to 0.035. On the held-out forum site:

| Forum (132 tasks, never seen in training) | Base Qwen | Qwen + sft1 |
|---|---|---|
| Verified within 3 attempts | 33 (25%) | 99 (75%) |
| Verified on the first attempt | 7 (5%) | 89 (67%) |
| Repeated labels (need a structural owner) | | 14/40 |
| Unique labels | | 85/92 |

72 tasks were fixed and 6 broke. All 33 remaining failures are no-match or ambiguous: the model still picks a scope that is too narrow or too broad when a label repeats.

What this shows:

1. **A small, clean dataset goes a long way** when every label is verified: 205 examples tripled the held-out success rate.
2. **First-attempt success moved most** (5% to 67%). The base model mostly succeeded by repairing after feedback; the trained model gets the structure right immediately, so it also needs a third of the model calls.
3. **The weakest skill is still the weakest.** Repeated labels need more structure-heavy data, repair-mode SFT and then GRPO, where the verifier rewards the right owner directly.
4. **Mind what "held out" means.** All forum pages share one template, so this measures transfer to one new site, not to the web at large.

