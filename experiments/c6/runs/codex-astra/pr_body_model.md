## C6 result

Verus proves that, across any finite sequence of operations on one in-memory regular, commit, or cleanup task control block, at most one instance can move the task to `Succeeded`. A terminal task rejects new registrations, and a report from an unknown instance cannot succeed or fail the task. Two instances can pass the admission precheck. Once one succeeds, a duplicate or straggler cannot change the terminal state.

Read as exhaustive, the arrows in §7.2 omit two cases. Cancellation can take a pending or ready task directly to `Cancelled`. Force-removing the last live instance can take a running task back to `Ready` even with zero retries. The proof checks both cases against the behavior described in §8.5.

The proof uses method bodies from the checkout and assumes reset never runs and the Tokio mutex serializes each task’s state mutations. Success is counted at the assignment to `Succeeded`. Async I/O, job and database behavior, and recovery are outside the proof. A restart can create a fresh TCB. The commit contains only verification files. [Proof scope and source coverage](https://github.com/Nathan903/spider/blob/bca5af8/verification/c6/README.md)

## Reproduce

```sh
python3 verification/c6/verify.py
```

The pre-PR rerun took **1.13 s** and reported `verification results:: 36 verified, 0 errors` with `--no-cheating`. The run used Verus `0.2026.05.03.8b81855.dirty`, Rust 1.95.0, and Z3 4.12.5 on Linux aarch64. Add `--emit /tmp/c6.rs` to inspect the exact verifier input.

## Codex proof-run statistics

| Metric | Recorded value |
| --- | --- |
| Harness | Codex CLI 0.169.1 |
| Model | `gpt-6.2-astra` |
| Reasoning effort | `high` |
| Proof turns | 1 |
| Goal status | Complete |
| Codex goal duration | 8 min 22 s (502 s) |
| Harness observation window | 33 min 29 s (17:21:49–17:55:18 UTC on 2026-12-03) |
| Codex goal token counter | 86,785 |
| Total model tokens | 1,482,320 |
| Input tokens | 1,463,260 (1,394,560 cached, 68,700 uncached) |
| Cache-write input tokens | 0 |
| Output tokens | 19,060 (including 5,643 reasoning tokens) |

The goal completed at 17:30:13 UTC. The longer window ends when the harness captured the completed proof. The CLI usage snapshot and goal token counter are separately reported measures for the proof phase. PR preparation followed that snapshot.

## Original prompt

```text
/goal use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

