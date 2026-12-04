# Description

This PR adds a Verus model of the task control block of `components/spider-storage/src/cache/task.rs`, with proofs of C6 of the storage service's job cache contract, and the correspondence between the model and the production code.

C6 reads:

> **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected.

The proofs cover four claims. Every operation of the control block either leaves the task's state alone or moves it along an allowed edge, and the terminal states have no outgoing edge. A task admits at most one success report. A terminal task accepts no new instance. A success or failure report for an instance that is not live is rejected.

**The model is a transcription of the production code, not the production code.** The production control block is asynchronous, holds its lock in a `tokio::sync::Mutex`, and reaches the job cache, the DB layer and the task graph, so it cannot be verified as it stands. The model keeps the part C6 is about, and `components/spider-storage/verus/README.md` maps every model function to its production counterpart and lists the differences.

**C6's arrow chain is not the transition table the implementation follows.** A job's cancellation reaches every non-terminal task of its graph, including a task that still waits for a parent, so the implementation has `Pending → Cancelled` and `Ready → Cancelled`, which the chain does not list. §8.5 gives both ("a non-terminal task becomes `Cancelled`"). The chain also attributes `Running → Ready` to a retry alone, while the implementation also moves a task back to `Ready` when the instance pool removes the last live instance of a dead execution manager. The model follows §8.5, which lists them, and the README records the difference. No behaviour changed to fit the invariant.

**`SharedTaskControlBlock::reset` is removed.** Nothing called it, and it would have broken C6: it moved a terminal task back to `Ready` or `Pending`, which un-terminates a task and lets it succeed twice. The two fields that only it read, `TaskControlBlock::num_parents` and `RetryCounter::max_num_retries_allowed`, go with it.

The new test `a_task_admits_one_success` checks the same claims in the production code.

# Checklist

* [x] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is a breaking change and that has been indicated in the PR title, OR this isn't a breaking change. The removed method was never called, so the service's behaviour is unchanged.
* [x] Necessary docs have been updated, OR no docs need to be updated.

# Validation performed

* `verus --crate-type=lib components/spider-storage/verus/task_state_machine.rs` — `verification results:: 21 verified, 0 errors`, on Verus `0.2026.05.03.8b81855`.
* `cargo test -p spider-storage --lib` — 250 passed, 0 failed, 5 ignored.
* `cargo clippy -p spider-storage --all-targets --all-features` — no warnings from the crate.
* Five mutations of the model each break the verification. They are listed in `components/spider-storage/verus/README.md`.

# How this PR was produced

An autonomous agent run wrote the change. The numbers come from the run's transcript.

| | |
| --- | --- |
| Harness | Claude Code 2.1.332 |
| Model | `minimax-m3:cloud` (336 requests) |
| Reasoning effort | `max` |
| Wall clock | 25m 47s |
| Model API time | 23m 34s |
| Tool time | 2m 00s |
| Total run time | 25m 33s |
| Cost | $4.44 |
| Input tokens | 372,502 |
| Output tokens | 151,103 |
| Cache-read tokens | 32,113,088 |
| Cache-creation tokens | 0 |
| Thinking tokens | 0 |
| Change size | 994 insertions, 29 deletions across 5 files |

The run was given the following prompt through the harness's `/goal` command:

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html

