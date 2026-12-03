# C6 proof

This directory contains a Verus proof of invariant C6 in `notionsdoc.md` section 7.2, over the task state machine in `components/spider-storage/src/cache/task.rs`. It verifies with Verus 0.2026.05.03:

```sh
verus verification/c6_task_state_machine.rs --out-dir /tmp/c6-verus
```

The run reports `38 verified, 0 errors`. `verus --no-cheating verification/c6_task_state_machine.rs --out-dir /tmp/c6-verus` gives the same result, so the proof contains no `assume`, `admit`, or `external_body`. `--out-dir` only keeps the compiled artifact out of the repository.

## What it proves

`verification/c6_task_state_machine.rs` transcribes the pure operations of `TaskControlBlockBase`, the initial state built by `TaskControlBlock::create`, and the child update inside `SharedTaskControlBlock::succeed_task_instance`. Every executable operation is proved to implement one spec transition relation, `step`. These lemmas then prove C6 over that relation, including over arbitrary operation sequences:

| C6 claim | Lemma |
| --- | --- |
| Every state change follows a planned edge | `lemma_step_allowed_edge`, `lemma_run_follows_edges` |
| Terminal states are final | `lemma_step_terminal_state` |
| A terminal task accepts no new instance | `lemma_terminal_rejects_registration` |
| A terminal task rejects reports from live instances | `lemma_terminal_rejects_report` |
| An unknown instance is rejected without a state change | `lemma_unknown_instance_rejected` |
| At most one succeed report is accepted | `lemma_succeed_outcome`, `lemma_no_success_from_terminal`, `lemma_at_most_one_success`, `lemma_run_c6` |
| A duplicate report from the succeeding instance is rejected | `lemma_duplicate_report_rejected` |
| A freshly created task is well formed and every step preserves that | `lemma_initial_wf`, `lemma_step_preserves_wf`, `lemma_run_wf` |

## What the model omits

- `SharedTaskControlBlock::reset` (and the pool and retry-counter `reset` helpers) is excluded by assumption, as requested. It would move a terminal task back to a non-terminal state and clear its outputs, so C6 does not hold with it.
- `TaskState::Failed(String)` drops its message; `InternalError::TaskGraphCorrupted(String)` drops its detail; `TaskControlBlockBase` drops `tdl_context` and `timeout_policy`. No state-machine operation reads them.
- The wrapper-level `fetch_inputs` call in `SharedTaskControlBlock::register_task_instance`, the output-count check on success reports, and output writes are not modeled. They either reject before any state change or run after the success transition; they cannot add a state-machine edge.

## Assumptions

- The tokio mutex on each TCB serializes operations, so each `step` is atomic. Every `SharedTaskControlBlock` operation takes that lock first.
- The only writes to a task's state are the transcribed ones. A grep of `components/spider-storage/src` finds `base.state` writes only in `cache/task.rs` (the transcribed operations and the excluded `reset`) and the child update.
- Instance ids are issued uniquely; C6 only needs that reports name the instance they were issued to.

## C6 as written

The safety claims hold. The edge list in C6's sentence is incomplete: the implementation also moves `Running -> Ready` when the instance pool removes the last instance of a dead execution manager (`force_remove_task_instance`), which is not a retry and does not consume the retry counter. C6 also does not name `Pending -> Cancelled` or `Ready -> Cancelled`, which a job cancel performs. Both edges are documented in section 8.5, so this is an abbreviated invariant rather than a design violation. `allowed_edge` in the proof includes them explicitly.
