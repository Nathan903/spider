# Description

Adds `components/spider-storage/verus/c6_task_state_machine.rs`, a Verus proof of invariant C6 of the job cache contract, "Task state machine, and one success per task" (§7.2 of the design doc). The proof covers a model of the task control blocks in `cache/task.rs` at 38a6fd8. The model keeps the production bodies of the `InstancePool`, `RetryCounter` and `TaskControlBlockBase` methods, and Verus checks each method against an abstract state machine whose lemmas state C6. A lock layer then puts each task behind a lock whose invariant is the control block's invariant, so the guarantees hold in every interleaving of the lock-held steps. `verus` reports `60 verified, 0 errors`, also under `--no-cheating`. No production file changes.

C6 reads:

> `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected.

Read as an edge list, it omits `Pending → Cancelled` and `Ready → Cancelled`. The code takes both edges in `cancel_non_terminal`, and §8.5 and §3.5.1 say that a cancel takes any non-terminal task to `Cancelled`. The proof uses the list with those two edges added (`c6_edge`), and the scenario function `cancel_takes_edges_that_c6_does_not_list` shows that the code takes them. The rest of C6 holds as written.

## Reproduce

From the repository root, with Verus 0.2026.05.03 or later:

```text
verus components/spider-storage/verus/c6_task_state_machine.rs -- --out-dir "$(mktemp -d)"
```

A passing run prints `verification results:: 60 verified, 0 errors` in about 1.4 s. Verus also writes an executable named after the file, and `--out-dir` keeps it out of the working directory. Putting `--no-cheating` before the file forbids `assume`, `admit`, `external_body` and `assume_specification` in the file. The file writes the post-state of `&mut` parameters as `final(x)`, which needs a Verus with the new mutable reference support.

## What is proved

For any sequence of operations on a regular, commit or cleanup task:

* **State machine.** Every operation leaves the state alone or follows `Pending → Ready → Running → Succeeded | Failed`, `Running → Ready`, or a cancel from a non-terminal state. The operations are instance registration, success admission, success, failure, removal by the instance pool, cancel, and a parent's success reaching a successor. A successor leaves `Pending` only for `Ready`.
* **One success per task.** A task accepts a success report only for a live instance of a `Running` task, which then becomes `Succeeded`. No other operation moves a task into `Succeeded`, and terminal states never change. Over any sequence of operations a task accepts at most one success report, and none once it is terminal (`lemma_one_success_per_run`).
* **A terminal task accepts no new instance.** Registration is rejected as stale (`TaskAlreadyTerminated`) and changes nothing, and no operation adds a live instance to a terminal task.
* **An unknown instance is rejected** as stale (`InvalidTaskInstanceId`) and changes nothing.
* **The code refines the machine.** Each `TaskControlBlockBase` and `TaskControlBlock` method is verified against it, and each task lock keeps the invariant.
* **By-product.** The internal "task not running" error is unreachable once the invariant holds, so that check is redundant. `TaskNotReady` is reachable from a `Pending` task, so only the hint discipline (C11, C13) keeps it from happening.

## Assumed or not proved

* The model is a hand-written copy at 38a6fd8, and nothing enforces that it stays equal to `task.rs`. Every deviation carries an `Origin Rust:` comment. `Clone` and `PartialEq` for `TaskState` are written by hand because `String` is not `Structural`. The error enums keep only the modeled variants. The `max(.., 1)` clamp on the instance limit is left out, so the proofs hold for any limit. Fields that no state change reads are left out, the outcome of `fetch_inputs` is an argument, and async becomes sync.
* `SharedTaskControlBlock::reset` is left out, as the prompt below allows. Nothing in the workspace calls it. If it ran on a terminal task, C6 would not hold, because it moves a `Succeeded` task back to `Ready`.
* `tokio::sync::Mutex` is modeled by the exclusive mode of vstd's `RwLock`. That assumes mutual exclusion and that every access to a task's fields goes through the mutex. Deadlock freedom is not checked. Production holds a task's lock while it locks each successor, and the model runs the successor step as a separate critical section, which allows more interleavings than production does.
* No `.await` sits between two writes to the same task, so a cancelled future cannot expose a half-updated task. This is read off the code, and Verus does not check it.
* The vstd specifications of `HashSet<u64>`, `String`, `str::to_owned`, `Into` and `RwLock` are trusted, together with Verus and Z3.
* Out of scope: C7 (which tasks become ready, when the job counter reaches 0), C11 to C13, and the job-level state checks.

## Run details

| Item | Value |
| --- | --- |
| Harness | Claude Code 2.1.332 (VS Code extension) |
| Model | `claude-sonnet-5-5` |
| Reasoning effort | max (`output_config.effort`), adaptive thinking |
| Started | 2026-12-03 09:37 UTC |
| Duration, total | 31 min 22 s |
| Duration, API calls | 29 min 46 s |
| Duration, tools | 1 min 33 s |
| First prompt to final report | 31 min 17 s |
| First complete proof (60 verified) | 23 min 13 s after the first prompt |
| Input tokens (uncached) | 192 |
| Output tokens | 263,077, of which 185,350 are thinking tokens |
| Cache read tokens | 25,343,353 |
| Cache write tokens | 671,867 (1-hour cache) |
| Largest request context | 436,830 tokens |
| Cost | US$0.99 (harness estimate) |
| Tool calls | 117: Bash 85, Read 21, Edit 7, Skill 3 (verus-expert, rust-style, kverus-common), Write 1 |
| Subagents | none |

The token, duration and cost figures come from the harness's own cost record for the session, written after the final report and before this PR was prepared. The 94 requests that appear as messages in the session transcript sum to 188 input, 262,825 output and 427,451 cache write tokens, with the same cache read and thinking tokens. The harness total is higher by 4 input, 252 output and 244,416 cache write tokens, probably because it also counts the `/goal` completion check that ran after the final report. The largest request context and the tool call counts come from the transcript. After the first complete proof, the remaining time went to mutation checks, the comparison with `task.rs`, docstrings and the header.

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

* `verus components/spider-storage/verus/c6_task_state_machine.rs -- --out-dir "$(mktemp -d)"` reports `60 verified, 0 errors`, re-run just before this PR was opened. The same command with `--no-cheating` before the file gives the same result.
* Mutation check on a temporary copy of the file: 15 bugs planted in the executable code, for example cancel overwriting a terminal task, a registration without the terminal check, a removal by the instance pool that ignores other live instances, and a late success accepted for a terminal task. Verus rejected 14. The survivor removes the `Running` check before `Succeeded`, which is equivalent under the invariant because a live instance implies a `Running` or terminal task. The script is not part of this PR.
* Comparison with `task.rs`: a script compared the body of each `InstancePool`, `RetryCounter` and `TaskControlBlockBase` method with production, ignoring comments, proof blocks and whitespace. All match except `InstancePool::create`, which carries an `Origin Rust:` comment. The regular-task critical sections are re-expressed, so they were compared by reading. The script is not part of this PR.
* Scenario functions in the file replay the straggler and duplicate-report cases of §8.8 (a) and §8.9, a retry, the removal of the last instance, a cancel, and a successor's last parent. Verus checks them together with the rest of the file.
* `cargo metadata --no-deps` lists no target under a `verus/` directory.
* No other branch was fetched, checked out or read. `git branch -a` and `git ls-remote --heads` listed branch names only, to pick a free branch name.
* Not run: the workspace build, tests, `cargo fmt`, `cargo clippy` and `cargo yscope-linter`. They operate on workspace crates, and the file is not a target of any crate, so they should not see it. The contribution guidelines were not checked.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-sonnet-5-5[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-sonnet-5-5` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 31m 21s |
| Proof run API time | 29m 46s |
| Proof run API requests (main agent) | 94 |
| Subagents launched in proof run | none |
| PR step wall time | 6m 58s |
| Code changes in this PR | +1527 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 192 | 263,077 | 185,350 | 25,343,353 | 671,867 | $0.99 |
| PR step | 26 | 57,401 | 43,428 | 6,314,170 | 77,516 | $0.20 |
| Total | 218 | 320,478 | 228,778 | 31,657,523 | 749,383 | $1.20 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
