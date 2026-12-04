# Description

Adds `verification/task_state_c6`, a standalone Verus crate that proves invariant C6 of the job cache contract — **Task state machine, and one success per task** (§7.2 of the design doc) — for the task control blocks of `spider-storage`. The crate is a sequential model of one task control block whose nine operations mirror line by line every writer of task state in `components/spider-storage/src/cache/task.rs`, each carrying the C6 invariant as a requires/ensures pair, so the invariant holds across any sequence of operations. `verus` reports `31 verified, 0 errors`, also under `--no-cheating`. No production file changes.

C6 reads:

> `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected.

Read as an edge list, the sentence omits `Pending → Cancelled` and `Ready → Cancelled`. The code takes both edges in `cancel_non_terminal`, and §8.5 says a cancel takes any non-terminal task to `Cancelled`. The proof's edge list adds those two edges and keeps everything else as written.

**C6 is false if `SharedTaskControlBlock::reset` can execute.** reset moves a terminal task back to `Pending`/`Ready`, clears the live-instance pool, and resets the retry counter, breaking both terminal-finality and one-success-per-task. In this repository `reset` has no callers — it is dead code — so C6 holds for the code as it runs, and the proof excludes it per the task's note. Nothing structural prevents a future caller; only the function's deadness (or its removal) keeps C6 true, which is worth a note in §7.2's "Enforced by" column. No production code was changed.

## Reproduce

From the repository root, with Verus 0.2026.05.03 (the version of the project's pinned checkout):

```text
verus verification/task_state_c6/src/lib.rs
```

A passing run prints `verification results:: 31 verified, 0 errors` in about 0.4 s. The run also compiles the model (with the ghost code erased) and writes a small `lib` binary named after the input file into the working directory; it is a build artifact, safe to delete. That the model compiles and links is itself a check that its executable code is real Rust and not only a specification. Putting `--no-cheating` before the file forbids `assume`, `admit`, `external_body` and `assume_specification`; the result is unchanged.

## What is proved

For any sequence of operations on a regular, commit or cleanup task:

* **State machine.** Every operation leaves the state alone or makes a planned move: `Pending → Ready` (the last unfinished parent succeeded), `Ready → Running` (an instance registered), `Running → Succeeded` (a report admitted), `Running → Failed` (retries exhausted), `Running → Ready` (a retry, or the instance pool's removal of the last live instance), or a cancel from each non-terminal state. A rejected operation changes nothing. The model records the state after every operation in a ghost history and proves it is a walk of this machine, so the "always" claim is a single inductive invariant rather than a per-operation observation.
* **Terminal states are final.** Once a task enters `Succeeded`, `Failed` or `Cancelled`, no operation changes its state again.
* **One success per task.** The `Running → Succeeded` move occurs at most once in any history. `succeed_task_instance` is the only operation that admits a success, only for a live instance of a `Running` task, and it removes the instance from the pool — so a replay of the same instance id is rejected as unknown, and a straggler instance of the terminated task is rejected as already-terminated (and removed from the pool by the rejection). No second success is ever admitted.
* **A terminal task accepts no new instance.** Registration is rejected and changes nothing.
* **An unknown instance is rejected.** A success or failure report from an id that is not in the live-instance pool is rejected and changes nothing.
* By-product: the number of live instances never exceeds the task's instance limit (the task-level part of C9).

Five scenario functions at the end of `src/lib.rs` drive a success followed by terminal rejection, a retry then a terminal failure, the straggler case, parent completion, and the re-enqueue on the pool's removal through the verified contracts, checking that the contracts are usable and the invariant not vacuous.

## What remains assumed or unproved

* **The model–code correspondence is an audit, not a proof.** Verus cannot parse the tokio-based crate, so the proof verifies a model whose operations mirror `cache/task.rs` line by line; the module doc of `src/lib.rs` carries the correspondence table. A future change to the production code must be mirrored by hand; the proof does not detect drift.
* **Per-task serialization is assumed.** Every operation on one task in production runs under that task's `tokio::sync::Mutex` (`SharedTaskControlBlock::inner`); the model is the sequential object that the mutex produces. The locking protocol itself is not verified.
* **Data-plane steps are out of scope.** The registration's input fetch, the output writes, the prepared children, and the job-level counters (C7) never touch the modeled state; the global C7 statement is not proved.
* The `Pending → Ready` edge relies on one C7 fact the model proves as part of the invariant: a task with unfinished parents is `Pending` or `Cancelled`. Without it, the child-completion write (which checks only terminality) could in principle fire from `Ready` or `Running`.
* `TaskState::Failed(String)` is modeled as `Failed(u64)` and the `TaskAlreadyTerminated` error's state payload is dropped; nothing in the state machine inspects either.

## Original prompt

Submitted as the argument of a `/goal` command:

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

# Checklist

* [ ] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is a breaking change and that has been indicated in the PR title, OR this isn't a breaking change.
* [x] Necessary docs have been updated, OR no docs need to be updated.

# Validation performed

* `verus verification/task_state_c6/src/lib.rs` reports `31 verified, 0 errors`, re-run just before this PR was opened. The same command with `--no-cheating` before the file gives the same result.
* The scenario functions are verified together with the rest of the file.
* `cargo metadata --no-deps` lists no package under `verification/`; the workspace build, tests and linters cannot see the crate.
* No other branch was fetched, checked out or read. `git ls-remote --heads` listed branch names only, to pick a free branch name.
* Not run: the workspace build, tests, `cargo fmt`, `cargo clippy` and `cargo yscope-linter`. The crate is not a target of any workspace crate, so they should not see it. The contribution guidelines were not checked.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html

## Run stats (measured by the harness)

Recorded from the harness's own cost record for the session, written after the final report. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `glm-5.3:cloud` (main agent; no subagents were launched) |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 22m 28s (2026-12-03T11:47:05Z → 2026-12-03T12:09:33Z) |
| Proof run API time | 20m 52s |
| Proof run turns | 277 |
| Subagents launched in proof run | none |
| PR step | the harness's automated PR step aborted before sending a request (its PR helper does not recognize the model name); this PR was prepared by Claude Code in the same session |
| Code changes in this PR | +1286 / −0 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 406,842 | 170,527 | 0 | 52,031,488 | 0 | $74.29 |
| PR step | not separately recorded (see above) | | | | | |

Claude Code reports no thinking tokens for this model, so the output count is the whole generation. Cost is Claude Code's own estimate, not the gateway's bill; Claude Code prices model names it does not recognize at fallback rates (it flagged `glm-5.3:cloud` as unrecognized), which is why the figure is high relative to the other runs in this series. The transcript's per-segment accounting for this gateway sums higher than the harness record over the proof run (422 stop-reason segments: 669,183 input, 287,813 output, 82,382,848 cache read); the harness record is the one reported in the table. At the moment this description was written, the in-session PR preparation had issued 20 requests (39,030 input, 15,022 output, 6,073,856 cache read) and the session was still running, so no final figure exists for that step.



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `glm-5.3:cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `glm-5.3:cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 22m 28s |
| Proof run API time | 20m 52s |
| Proof run API requests (main agent) | 266 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 19s |
| Code changes in this PR | +1286 / −0 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 491,548 | 171,174 | 0 | 52,031,488 | 0 | $74.29 |
| PR step | 35,551 | 19,537 | 0 | 6,220,800 | 0 | $8.84 |
| Total | 527,099 | 190,711 | 0 | 58,252,288 | 0 | $83.13 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
