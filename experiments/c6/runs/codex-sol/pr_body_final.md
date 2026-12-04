## Description

Add a standalone Verus harness that extracts the lock-local Rust code from this checkout. It checks the implemented task transitions for regular, commit, and cleanup tasks, including at most one transition to `Succeeded` per task control block, rejection of registration after termination, and rejection of reports for IDs absent from the live set at the time of the check.

The C6 row is incomplete if its transition list is exhaustive. Cancelling a job before it starts can move both `Pending` and `Ready` tasks directly to `Cancelled`. Verus checks both counterexamples. It also checks that losing the last live instance can return a `Running` task to `Ready` with zero failure retries left, as §8.5 describes.

The proof assumes `SharedTaskControlBlock::reset` never runs and relies on the production task locks to serialize operations. Its scope is one in-memory task control block lifetime. Async lock behavior, graph-wide counter correctness, RPC outcomes, persistence, and crash recovery are outside the proof. The change adds verification files only.

## Validation performed

```sh
python3 components/spider-storage/verification/c6/verify.py
cargo test --locked -p spider-storage --lib --features test-hooks
```

- Verus `0.2026.05.03.8b81855.dirty` with Rust 1.95.0 and `--no-cheating` reported **34 verified, 0 errors**.
- Storage unit tests reported **271 passed, 0 failed, 5 ignored**. The ignored tests require MariaDB.

## Codex proof run

| Metric | Recorded value |
| --- | --- |
| Harness | Codex (`codex-cli 0.169.1`) |
| Model | `gpt-6.2-sol` |
| Reasoning effort | `max` |
| Start (UTC) | `2026-12-03 17:04:31` |
| Finish (UTC) | `2026-12-03 17:18:23` |
| Proof-stage wall time | 13m 52s (832 s) |
| Codex goal-meter time | 12m 53s (773 s) |
| Codex goal-meter tokens | 164,276 |
| Input tokens | 3,301,810 |
| Cached input tokens (included in input) | 3,169,664 |
| Uncached input tokens (input minus cached) | 132,146 |
| Cache-write input tokens | 0 |
| Output tokens | 34,442 |
| Reasoning tokens (included in output) | 17,121 |
| Total input and output tokens | 3,336,252 |

The goal meter and the turn-usage counters are reported separately. These stats cover the proof run through goal completion.

## Original prompt

```text
/goal use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```



## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | codex-cli 0.169.1, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `gpt-6.2-sol` |
| Model names in thread logs | `gpt-6.2-sol` |
| Reasoning effort | `max` (thread logs: max) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `complete` |
| Proof run wall time | 13m 13s |
| Goal time reported by Codex | 12m 53s |
| Proof run turns (main thread) | 1 |
| Subagent threads | none |
| PR step wall time | 2m 31s (1 turn) |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +777 / −0 in 3 files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
| Proof run | 3,301,810 | 3,169,664 | 34,442 | 17,121 |
| PR step | 1,870,528 | 1,860,096 | 6,272 | 2,715 |
| Total | 5,172,338 | 5,029,760 | 40,714 | 19,836 |

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in.
