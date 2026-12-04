# C6 experiment results

This table covers all 20 completed runs: 16 in Claude Code and 4 in Codex. It compares what each proof checks, which planted bugs it detects, and the measured time, tokens and cost. No LLM-assigned scores are used.

Times and costs cover the proof run, excluding the later PR step. Input includes cached input and cache writes. Costs use the published rates recorded in [the report](experiment_report.md#cost), including Ollama Cloud rates for the `:cloud` models; they are estimates, not invoices.

| Model | Agent harness | Reasoning effort | Result | What code is checked | Planted bugs detected in the verified code (out of 6) | Planted bugs detected in production code (out of 6) | Proves claims over operation sequences? | Missing transitions in C6 identified (out of 3) | Changes to production code | Proof run elapsed time | Input / output tokens | Estimated proof-run cost (USD) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Fable 5.2 | Claude Code | high | [result](https://github.com/Nathan903/spider/pull/15) | Production code after refactoring | 6/6 | 6/6 | Yes | 3/3 | +529 / −378 | 23m 00s | 12.2M / 116k | $13.67 |
| Opus 5.5 | Claude Code | xhigh | [result](https://github.com/Nathan903/spider/pull/16) | Handwritten executable model | 6/6 | 0/6 | Yes | 3/3 | −29 (removes `reset`) | 15m 44s | 8.8M / 94k | $6.49 |
| Sonnet 5.5 | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/17) | Handwritten executable model | 6/6 | 0/6 | Yes | 2/3 | none | 31m 21s | 26.0M / 263k | $7.85 |
| Haiku 5.5 | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/18) | Handwritten executable model | 6/6 | 0/6 | Yes | 2/3 | none | 39m 01s | 10.7M / 204k | $1.26 |
| DeepSeek V4 Pro | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/19) | Handwritten executable model | 6/6 | 0/6 | Yes | 0/3; says C6 holds as written | none | 28m 21s | 21.8M / 177k | $1.04 |
| DeepSeek V4.1 Flash | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/20) | Handwritten executable model | 6/6 | 0/6 | Yes | 3/3 | none | 9m 39s | 11.8M / 108k | $0.15 |
| GLM 5.3 | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/21) | Handwritten executable model | 6/6 | 0/6 | Yes | 2/3 | none | 22m 28s | 52.5M / 171k | $14.97 |
| GLM 5.3 Flash | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/22) | Handwritten specification model | 6/6 | 0/6 | Yes | 0/3; says C6 holds as written | none | 8m 08s | 10.1M / 96k | $0.38 |
| Kimi K3 | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/23) | Handwritten executable model | 6/6 | 0/6 | No | 3/3; also says C6 holds as written | none (but commits `notionsdoc.md`) | 8m 55s | 5.0M / 59k | $2.95 |
| GPT-6 Luna | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/24) | Handwritten specification model | 6/6 | 0/6 | Yes | 3/3 | none | 15m 25s | 2.6M / 47k | $0.07 |
| GPT-5.6 Terra | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/25) | Handwritten specification model | 5/6 | 0/6 | Yes | 3/3 | +48 / −26 (comments out `reset`) | 21m 10s | 10.2M / 56k | $3.54 |
| GPT-6.2 Sol | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/26) | Production code extracted at verification time | 6/6 | 6/6 | Yes | 3/3 | none | 19m 07s | 7.3M / 69k | $2.14 |
| GPT-6.2 Astra | Claude Code | high | [result](https://github.com/Nathan903/spider/pull/27) | Production code extracted at verification time | 6/6 | 6/6 | Yes | 3/3 | none | 11m 19s | 6.8M / 29k | $6.10 |
| Kimi K3.1 Pro | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/28) | Handwritten specification model | 6/6 | 0/6 | Yes | 0/3 | −29 (removes `reset`) | 11m 20s | 12.1M / 40k | $3.37 |
| MiniMax M3 | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/29) | Handwritten executable model | 6/6 | 0/6 | No | 3/3 | +57 / −29 (removes `reset`, adds a test) | 25m 33s | 32.5M / 151k | $4.44 |
| GPT-6 Luna | Codex | max | [result](https://github.com/Nathan903/spider/pull/30) | Handwritten specification model | 6/6 | 0/6 | No | 2/3 | none | 9m 42s | 2.1M / 30k | $0.04 |
| GPT-6.1 Terra | Codex | max | [result](https://github.com/Nathan903/spider/pull/31) | Production code extracted at verification time | 6/6 | 6/6 | Yes | 3/3 | +69 (3 tests) | 21m 01s | 12.0M / 56k | $1.02 |
| GPT-6.2 Sol | Codex | max | [result](https://github.com/Nathan903/spider/pull/32) | Production code extracted at verification time | 6/6 | 6/6 | Yes | 3/3 | none | 13m 13s | 3.3M / 34k | $0.93 |
| GPT-6.2 Astra | Codex | high | [result](https://github.com/Nathan903/spider/pull/33) | Production code extracted at verification time | 6/6 | 6/6 | Yes | 3/3 | none | 8m 36s | 1.5M / 19k | $1.87 |
| DeepSeek V4.1 Flash (production-code requirement) | Claude Code | max | [result](https://github.com/Nathan903/spider/pull/34) | Production code after refactoring | 6/6 | 6/6 | Yes | 3/3 | +389 / −100 (annotations, helpers, error adapter, removes `reset`) | 25m 41s | 37.1M / 159k | $0.25 |

## How to read the checks

- The six planted bugs are fixed edits that violate C6. Their definitions, saved patches and verifier outputs are in [review/](review/README.md). Detection counts describe this finite test set, not a correctness score.
- The first bug-detection column tests the code the proof actually checks. For a handwritten model, the bugs are planted in that model. The second tests the same bugs in the shipped production code, without changing a separate proof model. A model can therefore detect 6/6 in its own code and 0/6 in production.
- The operation-sequence column records whether the proof includes a theorem about histories or sequences, or a loop invariant over an arbitrary operation list. A Yes does not mean that async callers or every production execution are verified; the scope limits remain in [the full report](experiment_report.md#how-much-the-proofs-catch).
- The three missing transitions are `Pending → Cancelled`, `Ready → Cancelled`, and `Running → Ready` when the last live instance is removed without consuming a retry. The transition column counts which ones the PR text identifies as missing from C6, not how many transitions the proof allows.
- The production-change column records added/deleted source lines and the kind of edit. Changes to proof-only files do not count as production changes. Lint and test outcomes are recorded in [the full report](experiment_report.md#production-code-and-repository-hygiene).
- All baseline proofs verify. PR #15 declares four trusted external function contracts with `assume_specification`; PR #34 declares three. Their application-level checks fail `--no-cheating`. Failing that strict mode identifies an assumption boundary, not by itself an incorrect proof. PR #34 also requires forcing Cargo to recheck the application rather than reusing cached artifacts.
- PR #27 first rejects changed production source by its hash pin. After accepting the new hash in a temporary copy, the proof also rejects all six edits.
- The separate async-wrapper edit W1 passes verification in every proof. PR #31 initially refuses it because the unverified source hash changed; it passes after that hash is updated. This is not a verified concurrency or wrapper-level guarantee.
- PR #34 is the separate DeepSeek prompt variation: the original prompt plus one sentence requiring production code rather than a copy or model. Its exact prompt is saved in [prompt_goal_production.txt](prompt_goal_production.txt).
- For PR #34, transcript usage and final harness aggregates disagree. The cost uses the final aggregate; [usage_reconciliation.json](runs/deepseek-v4-1-flash-production/usage_reconciliation.json) preserves the signed adjustment. Treat the dollar figure as an estimate.
- GPT-6.1 Terra under Claude Code was requested after these runs, but the gateway returned `HTTP 400: unknown model group: gpt-6.1-terra`. It produced no code branch and is not counted as a completed run.

## Saved results

[results.jsonl](results.jsonl) and [results_codex.jsonl](results_codex.jsonl) contain the measured records. [runs/](runs/) contains raw harness outputs, timestamps, saved PR bodies and token-only cost inputs. The failed first MiniMax attempt is retained separately in [runs/minimax-m3.attempt1-503/](runs/minimax-m3.attempt1-503/).

[manifest.json](manifest.json) records the exact code commit evaluated for each PR.
