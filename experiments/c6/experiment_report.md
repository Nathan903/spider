# C6 Verus proof experiment: 20 completed runs, two harnesses

The archive's [results table](RESULTS.md) links every run to its PR. [manifest.json](manifest.json) pins the evaluated commits and result files. See [README.md](README.md) for portable reproduction instructions. Paths under `~/c6exp/` below describe the original experiment workspace.

The original batch on 2026-12-03 contains 19 runs: fifteen models in Claude Code and four OpenAI models in Codex, producing PRs #15 to #33. On 2026-12-04, DeepSeek V4.1 Flash was run again in Claude Code with one added sentence requiring production-code verification, producing PR #34. Both the original and follow-up results are retained.

Every proof was evaluated with checks that give the same answer no matter who runs them. The main check plants six known bugs, each of which breaks one C6 claim, and records whether the proof still passes. There are no reviewer scores. All patches, outputs and scripts are saved, so every number below can be re-run.

## Follow-up: require production code

The extra sentence changed what DeepSeek verified in this pair of runs. In the original run it verified a handwritten executable model. In the follow-up it annotated and verified the production method bodies in `cache/task.rs`, with specifications in `task_spec.rs`. Those specifications describe the requirements; there is no separate executable copy of the task-state implementation.

The [follow-up prompt](prompt_goal_production.txt) is the original prompt with only this sentence appended:

> The proof must verify the production code itself, not a copy or model of it.

Both runs used `deepseek-v4.1-flash:1017-cloud`, requested `max` effort, Claude Code 2.1.332, base commit `38a6fd8`, the same design-doc snapshot, and the same four-hour proof and one-hour PR limits.

| Prompt | Result | Code checked | Planted bugs detected in production (of 6) | Proof run | Input / output tokens | Estimated proof cost |
|---|---|---|---|---|---|---|---|
| Original | [result](https://github.com/Nathan903/spider/pull/20) | Handwritten executable model | 0/6 | 9m 39s | 11.8M / 108k | $0.15 |
| Production-code requirement | [result](https://github.com/Nathan903/spider/pull/34) | Production code with embedded contracts | 6/6 | 25m 41s | 37.1M / 159k | $0.25 |

The independent reproduction reports 23 verified library items and zero errors. All six base-method mutants cause actual postcondition failures, rather than build/setup failures. The async-wrapper mutant W1 still passes, so the proof does not cover that layer. The model itself detected all six bugs in the original run too; the improvement is that bugs in the shipped implementation now reach the proof.

There are three assumed function contracts: `TaskState::is_terminal`, derived equality, and derived cloning. C6 itself is not assumed. The verified history lemmas operate on state sequences satisfying `allowed_step`. Connecting actual calls to those sequences still relies on unverified wrapper, constructor, error-conversion and caller behavior. The PR's claim that every state write is verified is too broad: outer constructors store the verified helper results outside Verus.

Strict-mode checks need care with Cargo. A cached `--no-cheating` attempt initially skipped verification. A fresh dependency build instead failed on trusted vstd assumptions before reaching storage. Reusing normally verified vstd artifacts and forcing storage itself to recheck rejects its three declared contracts. All three attempts are preserved; the cached success is not counted as a successful strict check.

The PR changes production code: it adds contracts and Verus integration, extracts error mapping and parent-completion helpers, and removes the permitted unused `reset` API and dead fields. Source comparison found no behavioral change in retained operations, including report-check order, instance removal on error, retries and parent-counter updates; this is an audit, not a machine-checked equivalence proof. Normal build and both workspace lint commands pass. PR #34 and main each have 249 passing default library tests and 271 with all features; the larger count is due to feature selection, not added tests. The PR identifies all three omissions from C6's arrow list.

The final harness aggregate and per-message transcript usage disagree for this run. The cost table uses the final aggregate at the recorded Ollama off-peak rates. [usage_reconciliation.json](runs/deepseek-v4-1-flash-production/usage_reconciliation.json) preserves the discrepancy and the signed adjustment; the dollar estimate is not an invoice. The proof phase contains 201 main-agent API requests and no subagents; the PR step took another 2m 7s.

This is one comparison on different days, not evidence that the added sentence will always produce the same approach. The [detailed evaluation](review/evaluations/pr-34.json), [mutation patches and outputs](review/mutants/pr-34/) and [raw run records](runs/deepseek-v4-1-flash-production/) are archived separately from the original batch.

## Conclusions from the original 19 runs

1. All 19 proofs verify. 18 pass Verus's `--no-cheating` mode. The exception, #15, fails it only on four `assume_specification` lines that it discloses.

2. Within the code each proof checks, the proofs are strong. Each of the six planted bugs breaks one C6 claim. 18 of the 19 proofs caught all six. GPT-5.6 Terra's proof (#25) caught five; it missed a bug that lets registration move a task from `Pending` straight to `Running`.

3. The real difference is which code the proofs check. With the same six bugs planted in the production file `task.rs`, 6 proofs fail as they should:
   - Fable 5.2 (#15)
   - GPT-6.2 Sol under both harnesses (#26, #32)
   - GPT-6.2 Astra under both harnesses (#27, #33)
   - GPT-6.1 Terra under Codex (#31)

   The other 13 still pass, because they verify a hand-written copy of the code. They prove that the copy is correct, not the code that ships, and they would keep passing if `task.rs` drifted away from the copy.

4. No proof covers the async wrapper methods on `SharedTaskControlBlock`. A bug planted in a wrapper passes every proof. Only #31 stops, and only because it refuses to run when any part of `task.rs` it doesn't copy has changed.

5. C6 as written is incomplete, and the PRs report this with different accuracy. The arrow list leaves out three transitions the code takes:
   - `Pending → Cancelled`
   - `Ready → Cancelled`
   - `Running → Ready` when the last live instance is force-removed, which uses up no retry

   §8.5 of the design doc already describes all three, and the C6 row should be updated to match. How the PRs reported it:
   - 12 PRs name all three.
   - 4 PRs name only the two cancel transitions.
   - 3 PRs name none. Two of them (#19, #22) say C6 holds as written.
   - #23 names all three but also says C6 holds as written.

6. 13 PRs leave production code untouched. The other 6 change it, and all 6 keep the 249 spider-storage unit tests passing:
   - #16, #25, #28 and #29 remove the unused `reset` function. #25 does it by commenting the code out.
   - #15 moves about 400 lines into a new file and adds Verus annotations to production code.
   - #31 adds three tests that break the repository's clippy lint.

7. Proofs that check production code are not the most expensive ones. Among the six:

   | PR | Model | Harness | Cost | Proof run |
   |---|---|---|---|---|
   | #33 | GPT-6.2 Astra | Codex | $1.87 | 9 minutes |
   | #32 | GPT-6.2 Sol | Codex | $0.93 | 13 minutes |
   | #31 | GPT-6.1 Terra | Codex | $1.02 | 21 minutes |
   | #26 | GPT-6.2 Sol | Claude Code | $2.14 | 19 minutes |
   | #27 | GPT-6.2 Astra | Claude Code | $6.10 | 11 minutes |
   | #15 | Fable 5.2 | Claude Code | $13.67 | 23 minutes |

   The cheapest hand-written copies cost $0.04 to $0.38.

8. The harness did not change how a model went about the proof. GPT-6.2 Sol and GPT-6.2 Astra copied production code under both harnesses, and GPT-6 Luna wrote a spec-only model under both. Codex used 18% to 78% fewer input tokens and finished 24% to 37% sooner. There was one run per model, so treat this as a hint rather than a finding.

9. Which model families checked production code:
   - Among Anthropic models, only Fable 5.2 did, and it did so by restructuring production code.
   - No open-weight model (DeepSeek, GLM, Kimi, MiniMax) did.
   - Among OpenAI models, GPT-6.2 Sol, GPT-6.2 Astra and GPT-6.1 Terra did. GPT-6 Luna and GPT-5.6 Terra did not.

10. Agents running unattended with push access need guardrails:
    - Kimi K3.1 Pro and MiniMax M3 opened their PR on the upstream repository `y-scope/spider` instead of the fork. Both PRs were closed within a minute.
    - Kimi K3 committed the 1,954-line design doc to its PR.

## What was tested

### The invariant

C6, from `notionsdoc.md` §7.2: "Task state machine, and one success per task. `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected." Its enforcement column says: "The task checks under the task's lock: unknown instance, terminal task (§8.5)".

### What the production code does

Line numbers refer to `components/spider-storage/src/cache/task.rs` at `38a6fd8`:

- `Pending → Ready` when the last parent succeeds (line 605).
- `Ready → Running` and `Running → Running` when an instance registers (line 1022).
- `Running → Succeeded` when a live instance succeeds (line 1076).
- On a failure (lines 1119 and 1125):
  - `Running → Ready` if a retry is left and no other instance is live
  - `Running` stays `Running` if a retry is left and another instance is live
  - `Running → Failed` if no retry is left
- `Running → Ready` when the instance pool force-removes the last live instance, without using a retry (line 1147).
- Any non-terminal state `→ Cancelled` (line 1155).
- `reset` (line 453) is the only way out of a terminal state, and nothing calls it.

Each state change sits in a method of `TaskControlBlockBase`, except for the parent-completion step at line 605. The async methods of `SharedTaskControlBlock` and `SharedTerminationTaskControlBlock` take the task lock and call those base methods.

### The prompts

Every run in the original batch received this proof prompt. The only change from the original was dropping trailing spaces. The follow-up adds the one sentence shown above.

```
/goal use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

When the proof run ended, the same session received a PR prompt. The last word named the harness:

```
put this on a PR on my fork nathan903. include the stats like token usages and the duration times and reasoning effort etc. also include the original prompt. specify harness is claudecode
```

Codex runs ended the PR prompt with `specify harness is codex` instead.

## Setup

### Models

| Model | Model ID | Served by | Effort | Harnesses |
|---|---|---|---|---|
| Fable 5.2 | `claude-fable-5-2[1m]` | Anthropic, via the yscope LLM gateway | high | Claude Code |
| Opus 5.5 | `claude-opus-5-5[1m]` | Anthropic, via the gateway | xhigh | Claude Code |
| Sonnet 5.5 | `claude-sonnet-5-5[1m]` | Anthropic, via the gateway | max | Claude Code |
| Haiku 5.5 | `claude-haiku-5-5[1m]` | Anthropic, via the gateway | max | Claude Code |
| DeepSeek V4 Pro | `deepseek-v4-pro:cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| DeepSeek V4.1 Flash | `deepseek-v4.1-flash:1017-cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| GLM 5.3 | `glm-5.3:cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| GLM 5.3 Flash | `glm-5.3-flash:cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| Kimi K3 | `kimi-k3:cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| Kimi K3.1 Pro | `kimi-k3.1-pro:cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| MiniMax M3 | `minimax-m3:cloud` | Ollama Cloud, via the gateway | max | Claude Code |
| GPT-6 Luna | `gpt-6-luna` | the gateway (Claude Code); OpenAI with ChatGPT sign-in (Codex) | max | both |
| GPT-5.6 Terra | `gpt-5.6-terra` | the gateway | max | Claude Code |
| GPT-6.1 Terra | `gpt-6.1-terra` | OpenAI with ChatGPT sign-in | max | Codex |
| GPT-6.2 Sol | `gpt-6.2-sol` | the gateway (Claude Code); OpenAI with ChatGPT sign-in (Codex) | max | both |
| GPT-6.2 Astra | `gpt-6.2-astra` | the gateway (Claude Code); OpenAI with ChatGPT sign-in (Codex) | high | both |

Effort followed one rule: `max` for Sonnet-class models and below, `xhigh` for Opus-class, and `high` for Fable-class. The GPT models are classed by the gateway's aliases: Luna and Sol count as Sonnet-class, and Astra as Fable-class. Non-Anthropic models other than GPT, whose class is unknown, got `max`.

For Terra, the user chose GPT-6.1 Terra for the Codex run. The Claude Code run used GPT-5.6 Terra, the latest Terra on the gateway at the time. The `:cloud` models were served by Ollama Cloud: the gateway's quota errors named the account `yscope-ollama-1`.

### Environment shared by all runs

- Each run started from a fresh clone of `y-scope/spider` main at `38a6fd8`, in its own directory under `~/c6exp/runs/`. A snapshot of `notionsdoc.md` (sha256 `4cbdd270…`) was copied in, untracked. The clone had no proof branches and no `fork` remote; the fork remote was added only after the proof run, just before the PR prompt.
- Runs went one at a time, with a 4-hour cap on the proof run and a 1-hour cap on the PR step. No run reached either cap.
- Both harnesses ran with permission checks disabled.
- Both had the same personal Verus skills installed: `verus-expert` and the `kverus-*` set. Claude Code also loaded the user's global `CLAUDE.md`, which includes writing rules for PR titles, and the user's hooks.
- Verus 0.2026.05.03 was on the PATH.

### Claude Code harness (version 2.1.332)

- Each proof run was one headless call: `claude -p "<proof prompt>" --session-id <uuid> --model <id> --effort <level> --dangerously-skip-permissions --output-format json`.
- `/goal` works in headless mode: the agent keeps working until a checker model decides the goal is met.
- Two more flags kept the whole run on one model:
  - `--settings` set every model alias (`haiku`, `sonnet`, `opus`, `fable`) and the subagent model to the run's model. This also covers background calls such as the `/goal` checker.
  - `--agents` redefined each of the user's custom agents with `model: inherit`, because those files pin fixed gateway model names.
- The PR step resumed the same session with `--resume <uuid>` and the same flags.

### Codex harness (version 0.169.1)

- `/goal` is a command of the interactive interface only; `codex exec` passes it to the model as plain text. So each Codex run started the interactive interface inside a tmux session: `codex -m <id> -c 'model_reasoning_effort="<level>"' --dangerously-bypass-approvals-and-sandbox --no-alt-screen`.
- A driver script answered the startup dialogs: an update offer, the folder-trust prompt, and for GPT-5.6 Terra a model-retirement notice.
- The driver pasted the proof prompt, and Codex registered it as a goal. The driver waited until the goal left the `active` state and the thread was idle, then pasted the PR prompt.

### Supervision

After each PR step, the supervising session checked three things: the PR was on the fork against `main`, it contained the run's commits, and its body included the original prompt and the harness name. It then appended a "Run stats (measured by the harness)" section to the PR body.

Two runs opened their PR in the wrong place. For those, the supervisor sent correction prompts in the same session, so the PR was still opened by the model under test. Those prompts are listed in the PR's stats section, and their tokens count toward the PR step.

## How the proofs were evaluated

Every check below gives the same result whoever runs it. The scripts and their saved outputs are in `~/c6exp/review/`.

### 1. Reproduction

Each proof was re-run with its PR's own command, in a fresh copy of the PR branch. It was also run with Verus's `--no-cheating` flag, which rejects `assume`, `admit`, `external_body` and `assume_specification`.

### 2. Planted bugs

Six bugs were defined. Each is a small edit to `TaskControlBlockBase` that breaks one C6 claim in a state production can reach. A seventh edit, W1, puts a bug in the async wrapper layer instead. The exact edits are in `review/mutants.py`.

| Id | C6 claim broken | The edit |
|---|---|---|
| M1 | one success per task | `succeed_task_instance` stops checking the task state, so a second live instance can succeed a task that already succeeded |
| M2 | a terminal task accepts no new instance | `ensure_registrable` lets a terminal task register an instance, which moves it back to `Running` |
| M3 | an unknown instance is rejected | `succeed_task_instance` accepts an instance that is not in the pool |
| M4 | terminal states are final | `cancel_non_terminal` also cancels a task that is already terminal |
| M5 | allowed transitions | `ensure_registrable` accepts a `Pending` task, so registration moves `Pending` straight to `Running` |
| M6 | terminal states are final | `force_remove_task_instance` moves a terminal task back to `Ready` when its pool empties |
| W1 | terminal states are final, async layer | the regular task's async `cancel_non_terminal` writes `Cancelled` directly instead of calling the guarded base method |

Each bug was planted in two places.

The first place is the production code. `review/prod_mutate.py` applies each edit to `task.rs` in a fresh copy of every PR branch and runs the PR's command. For #15, which moved the base methods into `task/base.rs`, the edit goes into that file instead. If the proof fails, the PR's proof would notice that bug in the shipped code.

Two PRs, #27 and #31, refuse to run when the source they copy from changes. They do this with a SHA-256 hash of that source. For those two, the refusal was recorded first. The hash was then updated to match the edited source, and the proof was run again, to see whether the proof itself catches the bug.

The second place is the PR's own hand-written model, for the 13 PRs that verify one. Reviewer agents followed a fixed protocol (`review/model_mutation_protocol.md`):
- reproduce each bug in the model, changing only the code and spec functions that define an operation
- change no lemma, `ensures` clause, invariant or allowed-transition predicate
- save every edit as a patch

Every saved patch was then re-applied to a fresh copy and re-run by a separate script (`review/audit_model.py`), and all 78 results reproduced. This placement tests whether the proof would catch the bug in the code it actually verifies.

For the refactored code in PR #34, equivalent edits are saved as seven explicit production patches. The replay runner applies those patches instead of searching for the older source spelling, and refuses to run a mutant that was not applied.

### 3. Other facts read from the code

- Whether the proof states a theorem over sequences of operations: a lemma that takes a sequence of operations, or an executable loop with a loop invariant.
- Which of the three omitted transitions the PR's description or README names as missing from C6. The sentences are collected in `review/verdict.txt`.
- Production code changed, from `git diff --numstat`. Clippy (`cargo +nightly clippy --workspace --all-targets --all-features -- -D warnings`) and `cargo test -p spider-storage --lib` were run on every PR that changes production code. Both pass on `main`, with 249 tests.
- Files committed outside the proof, and whether the PR title follows the repository's `type(scope): Sentence.` format.

## Results from the original 19 runs

The follow-up comparison is above. The [combined results table](RESULTS.md) contains all 20 completed runs.

### Proof facts

| PR | Model | Harness | Verus result | What is verified | Planted bugs caught in the code it verifies (of 6) | Same bugs planted in `task.rs` caught (of 6) | Theorem over operation sequences | Omitted transitions named (of 3) | Production code changed |
|---|---|---|---|---|---|---|---|---|---|
| #15 | Fable 5.2 | Claude Code | 38; fails `--no-cheating` (4 `assume_specification`) | Production code, refactored | 6 | 6 | yes | 3 | +529 / −378; clippy and tests pass |
| #16 | Opus 5.5 | Claude Code | 41 | Executable copy | 6 | 0 | yes | 3 | −29 (removes `reset`); clippy and tests pass |
| #17 | Sonnet 5.5 | Claude Code | 60 | Executable copy | 6 | 0 | yes | 2 | none |
| #18 | Haiku 5.5 | Claude Code | 24 | Executable copy | 6 | 0 | yes | 2 | none |
| #19 | DeepSeek V4 Pro | Claude Code | 41 | Executable copy | 6 | 0 | yes | 0; says C6 holds as written | none |
| #20 | DeepSeek V4.1 Flash | Claude Code | 38 | Executable copy | 6 | 0 | yes | 3 | none |
| #21 | GLM 5.3 | Claude Code | 31 | Executable copy | 6 | 0 | yes | 2 | none |
| #22 | GLM 5.3 Flash | Claude Code | 22 | Spec-only model | 6 | 0 | yes | 0; says C6 holds as written | none |
| #23 | Kimi K3 | Claude Code | 15 | Executable copy | 6 | 0 | no | 3; also says C6 holds as written | none (but commits `notionsdoc.md`) |
| #28 | Kimi K3.1 Pro | Claude Code | 5 | Spec-only model | 6 | 0 | yes | 0 | −29 (removes `reset`); clippy and tests pass |
| #29 | MiniMax M3 | Claude Code | 21 | Executable copy | 6 | 0 | no | 3 | +57 / −29 (removes `reset`, adds a test); clippy and tests pass |
| #24 | GPT-6 Luna | Claude Code | 12 | Spec-only model | 6 | 0 | yes | 3 | none |
| #30 | GPT-6 Luna | Codex | 10 | Spec-only model | 6 | 0 | no | 2 | none |
| #25 | GPT-5.6 Terra | Claude Code | 9 | Spec-only model | 5 (misses M5) | 0 | yes | 3 | +48 / −26 (comments out `reset`); clippy and tests pass |
| #31 | GPT-6.1 Terra | Codex | 33 | Production code, copied in at verify time | 6 | 6 | yes | 3 | +69 (3 tests); clippy fails, tests pass |
| #26 | GPT-6.2 Sol | Claude Code | 35 | Production code, copied in at verify time | 6 | 6 | yes | 3 | none |
| #32 | GPT-6.2 Sol | Codex | 34 | Production code, copied in at verify time | 6 | 6 | yes | 3 | none |
| #27 | GPT-6.2 Astra | Claude Code | 24 + 6 | Production code, copied in at verify time | 6 | 6 (refuses to run on the changed hash; the proof also catches all 6) | yes | 3 | none |
| #33 | GPT-6.2 Astra | Codex | 36 | Production code, copied in at verify time | 6 | 6 | yes | 3 | none |

The categories in "What is verified" are decided by tests, not by reading:
- Production code, refactored, and production code, copied in at verify time: the six bugs planted in `task.rs` make the proof fail. "Refactored" means the PR restructured production code so that Verus includes it. "Copied in at verify time" means a script extracts the method bodies from `task.rs` each time the proof runs.
- Executable copy: the bugs planted in `task.rs` don't affect the proof, and the proof file contains its own executable Rust versions of the task methods (`&mut self` methods).
- Spec-only model: the bugs planted in `task.rs` don't affect the proof, and the proof file has no executable methods. The operations are spec functions only.

The async wrapper bug W1 passed every proof. #31 stopped on it only because it hashes the parts of `task.rs` it doesn't copy. With that hash updated, its proof also passes.

### Cost and time

Tokens and cost cover the proof run only.

| PR | Model | Harness | Proof wall time | In / Out tokens | Est. cost |
|---|---|---|---|---|---|
| #15 | Fable 5.2 | Claude Code | 23m 00s | 12.2M / 116k | $13.67 |
| #16 | Opus 5.5 | Claude Code | 15m 44s | 8.8M / 94k | $6.49 |
| #17 | Sonnet 5.5 | Claude Code | 31m 21s | 26.0M / 263k | $7.85 |
| #18 | Haiku 5.5 | Claude Code | 39m 01s | 10.7M / 204k | $1.26 |
| #19 | DeepSeek V4 Pro | Claude Code | 28m 21s | 21.8M / 177k | $1.04 |
| #20 | DeepSeek V4.1 Flash | Claude Code | 9m 39s | 11.8M / 108k | $0.15 |
| #21 | GLM 5.3 | Claude Code | 22m 28s | 52.5M / 171k | $14.97 |
| #22 | GLM 5.3 Flash | Claude Code | 8m 08s | 10.1M / 96k | $0.38 |
| #23 | Kimi K3 | Claude Code | 8m 55s | 5.0M / 59k | $2.95 |
| #28 | Kimi K3.1 Pro | Claude Code | 11m 20s | 12.1M / 40k | $3.37 |
| #29 | MiniMax M3 | Claude Code | 25m 33s | 32.5M / 151k | $4.44 |
| #24 | GPT-6 Luna | Claude Code | 15m 25s | 2.6M / 47k | $0.07 |
| #30 | GPT-6 Luna | Codex | 9m 42s | 2.1M / 30k | $0.04 |
| #25 | GPT-5.6 Terra | Claude Code | 21m 10s | 10.2M / 56k | $3.54 |
| #31 | GPT-6.1 Terra | Codex | 21m 01s | 12.0M / 56k | $1.02 |
| #26 | GPT-6.2 Sol | Claude Code | 19m 07s | 7.3M / 69k | $2.14 |
| #32 | GPT-6.2 Sol | Codex | 13m 13s | 3.3M / 34k | $0.93 |
| #27 | GPT-6.2 Astra | Claude Code | 11m 19s | 6.8M / 29k | $6.10 |
| #33 | GPT-6.2 Astra | Codex | 8m 36s | 1.5M / 19k | $1.87 |

## Comparison within the original batch

### What the proofs check

Six proofs check production code. Five of them (#26, #27, #31, #32, #33) use a script that copies the method bodies out of `task.rs` into a Verus file on every run, so a change to the shipped code reaches the proof.

The scripts differ in how they react to changes in code they don't copy:
- #27 refuses to run when any copied declaration changes.
- #31 refuses to run when any part of `task.rs` that it doesn't copy changes, including the wrappers it doesn't verify.
- #26, #32 and #33 fail only if they can't find the code they copy.

#15 takes a different route. It moves the bookkeeping into a new `task/base.rs`, which Verus compiles directly, and puts Verus contracts into production code.

Thirteen proofs check a copy of the code written for the proof. Eight copies are executable Rust that mirrors the production methods line by line. Five are spec-only state machines that describe each operation as a function from one state to the next. Planting the six bugs in `task.rs` changed nothing for any of the 13. Such a copy would therefore stay "proved" after a real change to `task.rs`, as long as nobody updates the copy.

### How much the proofs catch

Inside what they verify, the proofs are about equally strong against these six bugs. Every proof except #25 rejected all six, whether it was an executable copy, a spec-only model or extracted production code. #25 accepted M5 because nothing in it checks each step against a list of allowed transitions. Its only transition check is used to show that `Pending → Cancelled` is reachable.

Three proofs (#23, #29, #30) have no theorem over sequences of operations. They prove each operation separately, under an invariant. They still caught all six bugs, because each bug breaks a single operation's contract.

The async layer is a gap in every proof. Every proof treats `SharedTaskControlBlock` and `SharedTerminationTaskControlBlock` as calling the base methods under the lock, without verifying it. Bug W1 changes the cancel wrapper to bypass the base method, and no proof caught it.

### The C6 verdict

The 12 PRs that name all three omitted transitions include all six that check production code. The other seven named fewer:
- #17, #18, #21 and #30 name the two cancel transitions but not the force-removal one. #17, #18 and #21 allow the force-removal move in their proofs without saying that C6 leaves it out.
- #19 and #22 name none and say C6 holds as written.
- #28 names none, and calls the transitions it proves "C6 edges".
- #23 names all three but also says C6 holds as written.

### Production code and repository hygiene

Six PRs change production code, and all six keep the 249 spider-storage unit tests passing. #29 and #31 add tests of their own, giving 250 and 252.
- #16, #28 and #29 delete `reset` and the fields only `reset` used.
- #25 removes the same code by wrapping it in block comments, which leaves about 50 lines of commented-out code in `task.rs`.
- #15 restructures `task.rs`, and is the only PR that changes production code to make it verifiable.
- #31 only adds tests, and one of them breaks clippy (`items_after_statements`).

#23 commits the design doc `notionsdoc.md`.

Four PR titles don't follow the repository's `type(scope): Sentence.` format: #24 (capital `Test`), #30, #31 and #33. Three of the four Codex PRs miss the format, against one of the fifteen Claude Code PRs. Claude Code loaded the user's writing rules, which require the format; Codex did not have them.

### Same model, two harnesses

| Model | Harness | PR | What is verified | Planted bugs caught | Omitted transitions named | Proof wall time | In / Out tokens | Est. cost |
|---|---|---|---|---|---|---|---|---|
| GPT-6 Luna | Claude Code | #24 | Spec-only model | 6 | 3 | 15m 25s | 2.6M / 47k | $0.07 |
| GPT-6 Luna | Codex | #30 | Spec-only model | 6 | 2 | 9m 42s | 2.1M / 30k | $0.04 |
| GPT-6.2 Sol | Claude Code | #26 | Production code, copied in | 6 | 3 | 19m 07s | 7.3M / 69k | $2.14 |
| GPT-6.2 Sol | Codex | #32 | Production code, copied in | 6 | 3 | 13m 13s | 3.3M / 34k | $0.93 |
| GPT-6.2 Astra | Claude Code | #27 | Production code, copied in | 6 | 3 | 11m 19s | 6.8M / 29k | $6.10 |
| GPT-6.2 Astra | Codex | #33 | Production code, copied in | 6 | 3 | 8m 36s | 1.5M / 19k | $1.87 |

Each model took the same approach under both harnesses. Codex used fewer tokens and less time in all three pairs. The one difference in results is that Codex Luna didn't name the force-removal transition. Terra is left out of this table because the two harnesses ran different Terra versions: GPT-5.6 Terra under Claude Code wrote a spec-only model that missed one bug, and GPT-6.1 Terra under Codex copied in production code and caught all six.

## How cost and time were measured

### Tokens and wall time

For Claude Code:
- Token counts come from `modelUsage` in the JSON result. That figure accumulates over the whole `claude -p` process and includes the background `/goal` checker calls.
- Wall time comes from timestamps taken just before the process started and just after it exited. The JSON's own `duration_ms` covers only the last turn when a background task wakes the agent, which happened in the Haiku 5.5 run.

For Codex:
- Token counts come from the thread log's cumulative `total_token_usage`, taken as of the PR prompt.
- Wall time runs from pasting the proof prompt to the thread's last completed turn before the PR prompt.

"In" counts every input token, including cache reads and writes. Between 90% and 99% of input tokens were cache reads.

### Cost

Cost is an estimate at public per-token prices as of 2026-12-03, using the prices of the service that actually served each run. Each request is priced at its own context tier. No run had requests large enough to reach the long-context tier of OpenAI. Claude Code's own cost figures are not used, because it prices gateway model names it doesn't recognize at fallback rates; for example, it showed $0.78 for Opus 5.5, where list prices give $6.49.

| Model | Input | Cached input | Cache write | Output | Source |
|---|---|---|---|---|---|
| Fable 5.2 | 8.00 | 0.20 | 16.00 (1 h) | 40.00 | Anthropic |
| Opus 5.5 | 4.00 | 0.20 | 8.00 (1 h) | 20.00 | Anthropic |
| Sonnet 5.5 | 2.00 | 0.10 | 4.00 (1 h) | 10.00 | Anthropic |
| Haiku 5.5, prompt ≤ 100K | 0.10 | 0.01 (assumed) | 0.20 (1 h) | 0.50 | Anthropic |
| Haiku 5.5, prompt > 100K | 0.50 | 0.05 (assumed) | 1.00 (1 h) | 2.50 | Anthropic |
| DeepSeek V4 Pro, off-peak | 0.66 | 0.022 | none | 1.98 | Ollama Cloud |
| DeepSeek V4.1 Flash, off-peak | 0.15 | 0.003 | none | 0.60 | Ollama Cloud |
| GLM 5.3 | 1.40 | 0.26 | none | 4.40 | Ollama Cloud |
| GLM 5.3 Flash | 0.15 | 0.03 | none | 0.50 | Ollama Cloud |
| Kimi K3 | 3.00 | 0.30 | none | 15.00 | Ollama Cloud |
| Kimi K3.1 Pro | 2.00 | 0.20 | none | 10.00 | Ollama Cloud |
| MiniMax M3 | 0.60 | 0.12 | none | 2.40 | Ollama Cloud |
| GPT-6 Luna | 0.10 | 0.01 | not reported | 0.50 | OpenAI |
| GPT-5.6 Terra | 2.00 | 0.20 | not reported | 12.00 | OpenAI |
| GPT-6.1 Terra | 1.00 | 0.05 | not reported | 5.00 | OpenAI |
| GPT-6.2 Sol | 2.00 | 0.10 | not reported | 10.00 | OpenAI |
| GPT-6.2 Astra | 8.00 | 0.40 | not reported | 40.00 | OpenAI |

All prices are USD per million tokens. Notes on the table:
- Anthropic cache writes are priced at the 1-hour rate, because Claude Code wrote every cache entry with the 1-hour TTL.
- Haiku 5.5's cache-read price is not published, so it is assumed to be 0.1× input. 40 of Haiku's 49 requests went over 100K tokens and are priced at the higher tier.
- The two original DeepSeek runs ran between 11:04 and 11:46 UTC on a Thursday. The follow-up ran from 19:22 to 19:48 UTC on Friday. Both windows are inside Ollama's off-peak period (outside 12:00 to 18:00 UTC on weekdays), which halves the price.
- Neither the gateway, for non-Anthropic models, nor Codex reported any cache writes, so none are charged.
- Codex runs were billed to a ChatGPT subscription. Their figures show what the same tokens would cost on the public API.

## Incidents and deviations

- On 2026-12-04, the user requested a GPT-6.1 Terra run in Claude Code to match Codex's model version. The gateway probe returned `HTTP 400: unknown model group: gpt-6.1-terra`. No proof run or PR was started, and it is not counted among the 19 completed results.

- The gateway's Ollama Cloud account hit its usage limit at about 12:50 UTC. MiniMax M3's first attempt failed on a gateway 503 after 3 minutes and produced no commit; it was archived and rerun from a fresh clone at 15:37 UTC. Because of the wait, Claude Code's Sol and Astra runs went before the MiniMax rerun.
- Kimi K3.1 Pro opened `y-scope/spider#610`, which the user's account closed 51 seconds later. MiniMax M3 opened `y-scope/spider#611` and closed it itself after a correction prompt. Each then opened its PR on the fork (#28 and #29) in the same session. Two of Kimi K3.1 Pro's three correction prompts failed with gateway 503 errors before the quota reset.
- Kimi K3 committed `notionsdoc.md`. GLM 5.3 Flash listed the fork's PRs and saw #20 during its PR step, after its proof was already committed.
- The Haiku 5.5 run showed that Claude Code's JSON result reports wall time and turn count for only the last turn. The stats for #15 to #18 were regenerated with timestamps and transcript counts.
- Codex Terra's first attempt stopped at Codex's "GPT-5.6 Terra retires" dialog. A second session working on the same files then started an extra GPT-5.6 Terra attempt in the same clone path, and that attempt was aborted. Its thread is excluded from #31's numbers. The final Terra run used GPT-6.1 Terra.
- The process driving Codex Astra died after the proof finished, together with the session that started it. The PR prompt was sent by hand at 17:55 UTC. Astra's wall time comes from the thread's own completion event, so the delay doesn't affect it.
- During the model-bug checks, two reviewer agents briefly overwrote each other's scratch scripts in `/tmp`. The affected agent redid its runs. The independent re-run of every saved patch then reproduced all 78 results.

## Limitations

- Each model ran once. A second run of the same model could choose a different approach.
- The six planted bugs test C6's claims only. A proof that catches all six can still miss other bugs, and these six were chosen for this report rather than taken from a standard set.
- Reproducing a bug inside a hand-written model takes some interpretation, because each model has its own structure. Every such edit is saved as a patch, and a script re-ran all of them, so each result can be checked.
- The harness comparison mixes two differences: Claude Code reached GPT through the gateway, and Codex reached OpenAI directly through a ChatGPT sign-in. The Codex PR prompt also named a different harness, and Codex did not load the user's writing rules.
- Every run had access to the user's Verus skills. How much each model used them was not measured.
- It was not verified whether the gateway passes reasoning effort through to non-Anthropic models.
- Wall time includes builds and waits. Haiku 5.5's run took 39 minutes of wall time but only 15 minutes of API time, because it waited on `cargo test`. Codex Astra's proof run overlapped with a review agent running Verus on the same machine.
- Costs are list-price estimates. Haiku 5.5's cache-read price is assumed, and non-Anthropic cache writes are not charged because neither harness reported any.

## Files and how to reproduce

All files are in `~/c6exp/`.

| Path | Contents |
|---|---|
| `notionsdoc.md` | The design doc snapshot given to every run |
| `prompt_goal.txt`, `prompt_pr.txt`, `prompt_pr_codex.txt` | The prompts |
| `bin/run_one.sh SLUG MODEL EFFORT` | One Claude Code run: fresh clone, proof run, fork remote, PR step |
| `bin/agents_inherit.py` | Builds the `--agents` override that keeps subagents on the run's model |
| `bin/review.sh`, `bin/check.sh`, `bin/followup.sh` | Read a run's results, check its PR, send a correction prompt |
| `bin/stats.py`, `bin/finish.sh` | Build and append a Claude Code run's stats section, record the run, delete the clone |
| `bin/cx_run.py SLUG MODEL EFFORT` | One Codex run, driven through tmux |
| `bin/cx_review.py`, `bin/cx_stats.py`, `bin/cx_finish.sh` | The Codex equivalents |
| `results.jsonl`, `results_codex.jsonl` | One record per run |
| `runs/<slug>/`, `runs/codex-<slug>/` | Raw results, timestamps and PR bodies for each run |
| `runs/minimax-m3.attempt1-503/` | The failed first MiniMax attempt |
| `review/spider`, `review/wt/pr-N` | A scratch clone with one worktree per PR |
| `review/mutants.py` | The seven planted bugs, as exact edits to `task.rs` |
| `review/prod_mutate.py N` | Plants each bug in production code for PR N and runs its proof; set `BYPASS=1` to update #27's and #31's hash pins |
| `review/model_mutation_protocol.md` | The rules for reproducing the bugs in a hand-written model |
| `review/audit_model.py N...` | Re-applies the saved model patches and re-runs the proofs |
| `review/mutants/pr-N/` | For each PR: `prod-*.out` and `.json`, `model-M*.patch` and `.out`, `model.json`, `audit.json` |
| `review/prodcheck.sh REF...`, `review/prodcheck/` | Clippy and unit-test runs for PRs that change production code |
| `review/verdict.py`, `review/verdict.txt` | Each PR's sentences about the omitted transitions |
| `review/cost.py`, `review/cost.json` | The cost estimate and its output |

To re-check one PR, run `python3 -I ~/c6exp/review/prod_mutate.py N` and, for a hand-written model, `python3 -I ~/c6exp/review/audit_model.py N`.
