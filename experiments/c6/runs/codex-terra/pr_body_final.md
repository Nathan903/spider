## Summary

Verify the task-control-block safety properties behind C6 with Verus. The harness extracts the current Rust method bodies and successor update into a proof of their contracts, then proves preservation over arbitrary finite sequences of serialized operations. It checks that terminal states remain final, terminal tasks reject registration, an absent instance ID is rejected, and at most one success changes a TCB to `Succeeded`.

Add executable counterexamples and Rust tests, including concurrent success reports. The proof notes include the C6 wording because `notionsdoc.md` was provided separately and is not tracked in the repository. No production behavior is changed.

C6's short state chain is incomplete if interpreted as exhaustive: a pending or ready task can be cancelled directly, and removing the last live instance can return a running task to ready without spending a retry. Also, after an ID is reused, a report from a removed instance is indistinguishable from a report by the new instance. The test supplies the reused ID directly; the production `u64` ID allocator can eventually wrap.

The proof assumes `SharedTaskControlBlock::reset` never runs, as allowed in the prompt. The relationship between the serialized model and the asynchronous wrappers/mutex, Verus's standard-library specifications, and behavior across restart remain outside the verified boundary. The exact limits and counterexamples are documented in [proofs/c6/README.md](https://github.com/Nathan903/spider/blob/2b059fe0d32052c658b802edbe5522003ae6cfc6/proofs/c6/README.md).

## Validation

- `python3 proofs/c6/verify.py` — Verus with `--no-cheating`: **33 verified, 0 errors**.
- `cargo test --locked -p spider-storage --lib cache::task::tests:: -- --nocapture` — **21 passed**.
- `cargo test --locked -p spider-storage --lib --features test-hooks cache::job::tests::a_report_ -- --nocapture` — **6 passed**.
- `cargo test --locked -p spider-storage --lib c6_ -- --nocapture` — **3 passed**.
- `cargo fmt --all --check` still reports pre-existing formatting differences in other files and an unchanged line in `task.rs`; the new test additions have no reported formatting differences.

The verifier was `0.2026.05.03.8b81855.dirty` on Linux aarch64, with Verus toolchain `1.95.0-aarch64-unknown-linux-gnu`.

## Codex run statistics

These statistics cover the completed proof/implementation turn, **not** the follow-up turn that created this PR. Token totals below come from that turn's final Codex session usage event; they aggregate usage across model calls. Cached input is a subset of input, and reasoning output is a subset of output.

| Measure | Value |
| --- | ---: |
| Harness | Codex CLI `0.169.1` |
| Model | `gpt-6.1-terra` |
| Reasoning effort | `max` |
| Agents | 1; no subagents |
| Turn duration | 20 min 59.048 s (2026-12-03 16:38:00.305–16:58:59.353 UTC) |
| Goal-tracker duration | 20 min 42 s |
| Input tokens | 12,015,652 |
| Cached input tokens | 11,868,672 |
| Non-cached input tokens | 146,980 |
| Output tokens | 56,178 |
| Reasoning output tokens | 26,918 |
| Total input + output tokens | 12,071,830 |
| Separately reported goal-tracker token count | 200,332 |

The goal-tracker count and the cumulative model-call usage are distinct reported metrics; neither is a dollar cost. The final proof invocation took about 1.3 s wall time; the task-test run took 47.44 s including a clean build, and the hook-enabled job-test run took 19.75 s including its feature build.

## Original prompt

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```



## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | codex-cli 0.169.1, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `gpt-6.1-terra` |
| Model names in thread logs | `gpt-6.1-terra` |
| Reasoning effort | `max` (thread logs: max) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `complete` |
| Proof run wall time | 21m 1s |
| Goal time reported by Codex | 20m 42s |
| Proof run turns (main thread) | 1 |
| Subagent threads | none |
| PR step wall time | 3m 57s (1 turn) |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +801 / −0 in 4 files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
| Proof run | 12,015,652 | 11,868,672 | 56,178 | 26,918 |
| PR step | 3,861,937 | 3,843,840 | 9,806 | 4,949 |
| Total | 15,877,589 | 15,712,512 | 65,984 | 31,867 |

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in.
