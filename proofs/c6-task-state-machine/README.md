# C6 task state machine proof

A Verus model and proof of invariant C6 from `notionsdoc.md` §7.2: the task state machine and the
one-success-per-task rule. It is for anyone changing `SharedTaskControlBlock`,
`TaskControlBlockBase`, or the successor loop in `components/spider-storage/src/cache/task.rs`.

## Reproduce

The proof runs with the Verus binary on `PATH` (0.2026.05.03.8b81855 in this workspace):

```sh
verus --crate-type=lib proofs/c6-task-state-machine/src/lib.rs
```

Expected output:

```text
verification results:: 47 verified, 0 errors
```

The stricter integrity check, which rejects `assume`, `admit`, `external_body`, and similar
escapes, passes with the same result:

```sh
verus --crate-type=lib --no-cheating proofs/c6-task-state-machine/src/lib.rs
```

The production change was checked with:

```sh
cargo check -p spider-storage --all-targets
```

## What it proves

Every claim below is a Verus postcondition or a verified harness in `src/c6.rs`.

- **Transition soundness.** Every state change made by `ensure_registrable`,
  `register_task_instance`, `admit_success`, `succeed_task_instance`, `fail_task_instance`,
  `force_remove_task_instance`, `cancel_non_terminal`, and `parent_completed` is one of the
  transitions in `allowed_transition` (`src/task_state.rs`), or leaves the state alone. The
  operation postconditions name the exact from-state and to-state and the error variant for
  every rejected path.
  `allowed_transition` contains `Pending -> Ready`, `Ready -> Running`, `Running -> Succeeded`,
  `Running -> Failed`, `Running -> Ready`, the cancel edges from every non-terminal state, a
  `Running -> Running` self-loop for a second live instance, and stuttering.
- **Terminal states are final.** `c6_terminal_state_absorbs` applies register, admit, succeed,
  fail, force-remove, and cancel to an arbitrary terminal task and proves the state does not
  change.
- **A terminal task accepts no new instance.** On a terminal task, `register_task_instance`
  returns `TaskAlreadyTerminated` and leaves the state and the live instances unchanged. The
  harness `c6_terminal_accepts_no_instance` checks this for `Succeeded`, `Failed`, and
  `Cancelled`.
- **One success per task.** A successful `succeed_task_instance` requires the pre-state
  `Running` and produces `Succeeded`; `c6_no_second_success` proves that two succeed calls on the
  same task cannot both return `Ok`. With terminal absorption, at most one success report is
  accepted over any run. `c6_one_success_per_task` shows the multi-instance case: of two live
  instances that report success, the first is accepted and the second is rejected without
  changing the state. The proof establishes at most one accepted success. It does not prove that
  a task eventually succeeds; that is a liveness property outside C6's safety statement.
- **Unknown instances are rejected.** `c6_unknown_instance_is_rejected` proves that succeed,
  fail, admit, and force-remove all reject an instance that is not live and leave the state and
  live set unchanged. `c6_removed_instance_report_rejected` covers a straggler whose instance
  timed out while another instance of the task is still live.
- **`Pending -> Ready` only on the last parent.** `parent_completed` decrements the count and
  moves the task to `Ready` only when the count reaches 0; the postcondition proves the
  pre-state was `Pending`. A count of 0 before the call, or a terminal child whose count
  reaches 0, returns the internal error without changing the state
  (`c6_cancelled_child_is_not_resurrected`).
- **Inductive invariants.** `TaskControlBlockBase::inv` and `TaskControlBlock::inv` state the
  conditions C6 relies on: a `Running` task has a live instance, a `Pending` or `Ready` task has
  none, a `Pending` task has unfinished parents, and a `Ready` or `Running` task has none. The
  constructors establish them and every operation preserves them.
- **Every allowed edge is reachable.** `src/c6.rs` contains a witness for each non-stuttering
  edge, including commit and cleanup tasks starting `Ready`.

## The model

| Model | Production |
| --- | --- |
| `src/task_state.rs` | `spider_core::task::TaskState` and `is_terminal` |
| `src/pool.rs` | `InstancePool` membership: `contains`, `add`, `remove`, `is_empty` |
| `src/retry.rs` | `RetryCounter::new` and `retry` |
| `src/tcb.rs` `TaskControlBlockBase` | the same methods in `cache/task.rs`, in the same check order |
| `src/tcb.rs` `TaskControlBlock::parent_completed` | one iteration of the successor loop in `SharedTaskControlBlock::succeed_task_instance` |
| `src/c6.rs` | verification harnesses; they are checked by Verus and never run |

Production's task methods are `async` and lock a `tokio::sync::Mutex`, so the proof models the
sequential state machine of their critical sections rather than the Rust functions themselves.

## What remains assumed or unproved

- **Locking.** The model is the sequential state machine that the task mutex induces. The proof
  assumes each method body runs atomically under the task lock, which production's
  `self.inner.lock().await` provides. The tokio mutex and async scheduling are not verified.
- **`HashSet` semantics.** The pool is vstd's trusted `HashSetWithView`. Its insert, remove,
  contains, and is-empty specifications are used; cardinality is not. The model does not prove
  that production's `HashSet` refines a set beyond vstd's trusted wrapper.
- **Omitted guards and effects.** Each omission is either an extra rejection in production or an
  effect outside the task state, so it cannot add a C6 transition:
  - the per-task instance limit and its `is_full` check (invariant C9);
  - `fetch_inputs` and the input-slot read locks (a failure leaves the state unchanged);
  - the output-count check, the output writes, prepared children, and test hooks (C8);
  - the job counter and job-state checks in callers (C7 and the caller-side guards);
  - dropping a job's regular tasks, and the DB round around a success report.
- **`Failed(String)` payload.** The message is dropped because no C6 transition depends on it.
- **Parent counts.** `parent_completed` trusts that `num_unfinished_parents` equals the number of
  predecessors that have not succeeded. That is invariant C7. C6's state transitions hold even
  if a completion is delivered twice: the second delivery at count 0 returns the internal error
  and changes no state.
- **`reset` removed.** `SharedTaskControlBlock::reset` was dead code, and it was the only
  operation that could take a terminal task back to `Pending` or `Ready`. It and the
  now-unused `InstancePool::reset`, `RetryCounter::reset`, `TaskControlBlock::num_parents`, and
  `RetryCounter::max_num_retries_allowed` were removed, so C6 holds without a conditional
  premise. `cargo check -p spider-storage --all-targets` passes after the removal.
- **Liveness.** C6 is a safety invariant. The proof says nothing about whether a task eventually
  moves to `Ready` or `Running`; C12 covers that.

## Where C6's prose is incomplete

C6 as written holds. Read as an exhaustive edge list, its summary is incomplete; the model follows
the enforcement table in §8.5, which the code implements:

- `cancel_non_terminal` moves `Pending` and `Ready` tasks to `Cancelled`, not only `Running`
  tasks.
- A second instance registration keeps a `Running` task `Running` when the instance limit allows
  more than one live instance.
- The instance pool's removal of the last live instance moves `Running` to `Ready` in addition to
  the retry path.
- A rejected report from a live instance of a terminal task removes that instance from the pool
  while the task state stays terminal.

None of these adds a transition that C6 forbids, and none changes the one-success or
terminal-rejection rules.
