# Description

This PR adds a Verus proof that the task control blocks (TCBs) in `src/cache/task.rs` satisfy invariant C6 of the job cache contract. It also removes `SharedTaskControlBlock::reset`, which had no callers and would have broken C6. The design doc states C6 as:

> **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected.

## What the proof covers

`components/spider-storage/verus/task_control_block_c6.rs` transcribes every function in `src/cache/task.rs` that writes a TCB's state, live instances or retry counter, for both regular tasks and commit or cleanup tasks. Each transcribed function names its source. For that code, Verus proves:

- Every operation either leaves the state unchanged or moves it `Pending → Ready`, `Ready → Running`, `Running → Ready`, `Succeeded` or `Failed`, or from any non-terminal state to `Cancelled`. `Pending → Ready` happens only when a task's last unfinished parent succeeds.
- For any sequence of operations on a new TCB (`run_regular_task` and `run_termination_task`), the states form such a history. Terminal states never change, and no task returns to `Pending`.
- A TCB accepts at most one success report in any sequence and stays `Succeeded` afterwards. A ghost counter tracks the accepted reports.
- Registering an instance on a terminal task returns `TaskAlreadyTerminated` and changes nothing.
- Success, admit and failure reports from an instance that is not live return an error and change nothing. Force-removing such an instance returns `false`.

The file verifies with `--no-cheating`, so it contains no `assume`, `admit`, `external_body` or `assume_specification`.

## Where C6's text is incomplete

The code takes two transitions that C6 does not list. Section 8.5 of the design doc documents both, so the C6 row needs updating, not the code. Two verified example functions in the proof file exercise them:

- A cancel moves a `Pending` or `Ready` task straight to `Cancelled` (`cancel_moves_pending_to_cancelled`). C6's chain reaches `Cancelled` only after `Running`.
- When the instance pool removes the last live instance, the task moves `Running → Ready` without using a retry, even with a retry limit of 0 (`force_removal_moves_running_to_ready_without_a_retry`). C6 names only "on a retry".

## What the proof assumes

- **The transcription matches `src/cache/task.rs`.** I checked this by reading. No tool checks it, so a later change to `task.rs` will not make the proof fail. The deviations: fields that no check reads are dropped, `fetch_inputs` is replaced by its result, the body of the successor-update loop is a separate function (`record_parent_success`), `std::cmp::max(x, 1)` is written as `x.max(1)` (the standard library's definition of `max`), and the derived `Clone` and `PartialEq` of `TaskState` are written out.
- **Each operation runs alone.** Each operation changes a TCB in one synchronous block while it holds the TCB's tokio mutex, and the TCB fields are private to `cache::task`. I checked this by reading; Verus does not model the mutex or a dropped future.
- **Each task has one TCB per storage session.** This depends on C2 and on task graphs being built only when a job control block is created. After a restart, recovery rebuilds TCBs from the DB, so a task whose success was not committed can succeed again.
- **Instance ids are unique.** The proof shows that a report from an instance outside the live set is rejected. That an instance which left never returns depends on unique ids from the allocator in `task_instance_pool.rs`, which is not proven.
- **The tools are trusted:** vstd's specs for `HashSet<u64>`, `String` and integer ordering, and Verus and Z3 themselves.

## Removing `reset`

`SharedTaskControlBlock::reset` moved a task from any state, `Succeeded` included, back to `Pending` or `Ready` and cleared its outputs, so a task could succeed twice. Nothing in the workspace called it. This PR deletes it along with the `InstancePool::reset` and `RetryCounter::reset` helpers, and the fields `RetryCounter::max_num_retries_allowed` and `TaskControlBlock::num_parents`, which only `reset` read.

# Checklist

* [ ] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is a breaking change and that has been indicated in the PR title, OR this isn't a breaking change. (`reset` was `pub`, but nothing in the workspace called it.)
* [ ] Necessary docs have been updated, OR no docs need to be updated. (The C6 row in the design doc should list the two transitions above. That doc is not in this repository.)

# Validation performed

- `verus --crate-type=lib --out-dir "$(mktemp -d)" components/spider-storage/verus/task_control_block_c6.rs` prints `verification results:: 41 verified, 0 errors` in about 1.5 s. The same command with `--no-cheating` gives the same result. Verus version: `0.2026.05.03.8b81855`.
- Seven deliberately broken copies of the model each fail verification with failed postconditions or assertions. The breakages: a cancel that overwrites a terminal state, a success without the state checks, registration of a `Pending` task, registration without the terminal check, a parent's success that revives a terminal child, a forced removal that revives a terminal task, and a success from an unknown instance. These copies are not committed.
- `cargo +nightly clippy -p spider-storage --all-targets --all-features -- -D warnings` passes.
- `cargo test -p spider-storage --lib`: 249 passed, 5 ignored.

# Original prompt

Given to Claude Code through its `/goal` command:

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

# Run details

| Item | Value |
| --- | --- |
| Harness | Claude Code 2.1.332 |
| Model | Claude Opus 5.5 (`claude-opus-5-5`) |
| Reasoning effort | `xhigh`, with adaptive thinking |
| Wall-clock time, prompt to final report | 15 min 38 s |
| Model API time | 852.1 s |
| Tool execution time | 90.8 s |
| Model requests | 63 |
| Tool calls | 71 |
| Subagents | 0 |
| Uncached input tokens | 130 |
| Cache-write input tokens | 366,136 |
| Cache-read input tokens | 8,385,560 |
| Output tokens | 94,030, including 52,301 thinking tokens |
| Cost, as reported by Claude Code | $0.78 |

These figures cover the proof run up to its final report, not the later step of opening this PR. Token counts, cost and API and tool times come from Claude Code's session cost record. The wall-clock time and the request and tool-call counts come from the session transcript.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-opus-5-5[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-opus-5-5` |
| Reasoning effort | `xhigh` |
| Proof run outcome | success (completed) |
| Proof run wall time | 15m 44s |
| Proof run API time | 14m 12s |
| Proof run API requests (main agent) | 63 |
| Subagents launched in proof run | none |
| PR step wall time | 3m 6s |
| Code changes in this PR | +1120 / −29 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 130 | 94,030 | 52,301 | 8,385,560 | 366,136 | $0.78 |
| PR step | 30 | 18,541 | 9,470 | 3,551,902 | 30,987 | $0.18 |
| Total | 160 | 112,571 | 61,771 | 11,937,462 | 397,123 | $0.96 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
