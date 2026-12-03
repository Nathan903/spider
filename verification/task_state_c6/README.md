# C6 task state machine — Verus proof

A Verus proof of invariant C6 of `notionsdoc.md` §7.2 for the task control blocks of
`spider-storage`'s job cache:

> **C6: Task state machine, and one success per task.** `Pending → Ready → Running →
> `Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task
> accepts no new instance, and an unknown instance is rejected.

The proof lives in [`src/lib.rs`](src/lib.rs). It contains a sequential model of one task
control block ([`TaskStateMachine`](src/lib.rs)), with every operation written as a
line-by-line mirror of the corresponding function in
`components/spider-storage/src/cache/task.rs`, carrying the C6 invariant
([`inv`](src/lib.rs)) as a `requires`/`ensures` pair.

## Reproduce

```bash
verus verification/task_state_c6/src/lib.rs
```

Expected output:

```text
verification results:: 32 verified, 0 errors
```

Integrity check (rejects `assume`, `admit`, `external_body`, and `assume_specification`):

```bash
verus verification/task_state_c6/src/lib.rs --no-cheating
```

Verified with `verus 0.2026.05.03.8b81855` (toolchain `1.95.0-aarch64-unknown-linux-gnu`).
Verification takes under a second. Run it from the repository root.

The run also compiles the model (with the ghost code erased) and leaves a small `lib`
binary named after the input file in the current directory; it is a build artifact, safe to
delete. That the model compiles and links is itself a check that its executable code is
real Rust and not only a specification.

## What the proof proves

Every operation preserves `inv` from `create` through any sequence of operations, which
gives, for every task, at every point of its life:

1. **The state machine.** The task's recorded history is a walk of the machine's edges
   starting from an initial state (`Pending` or `Ready`): every state change is a planned
   move — `Pending → Ready` (last parent succeeded), `Ready → Running` (instance
   registered), `Running → Succeeded` (report admitted), `Running → Failed` (retries
   exhausted), `Running → Ready` (retry re-enqueue or removal of the last live instance),
   or `{Pending, Ready, Running} → Cancelled` (job cancel) — and a rejected operation
   leaves the state unchanged.
2. **Terminal states are final.** Once the history enters a terminal state, every later
   entry is that same state (`proof_terminal_state_is_final`).
3. **One success per task.** The `Running → Succeeded` move occurs at most once in any
   history (`proof_at_most_one_success_transition`), and `succeed_task_instance` is the only
   operation that admits a success — it returns `Ok` only as that move and only when the
   reporting instance is live, and it is the only operation that increments
   `num_successes`. So no sequence of reports, retries, cancels, or instance-pool removals
   can ever admit a second success for the same task, whether the second report is a replay
   of the same instance id (rejected as unknown, since success removes the instance from
   the pool) or a straggler instance of the now-terminal task (rejected as
   already-terminated, and removed from the pool by the rejection).
4. **A terminal task accepts no new instance.** Registration on a terminal task is rejected
   and changes nothing.
5. **An unknown instance is rejected.** A success or failure report from an instance id
   that is not in the live-instance pool is rejected and changes nothing.
6. By-product: **the number of live instances never exceeds the task's instance limit**
   (the task-level part of C9).

Five witness functions at the end of `src/lib.rs` drive concrete scenarios through the
verified contracts (success then terminal rejection, retry then terminal failure, straggler
rejection, parent completion, force-remove re-enqueue), checking that the contracts are
usable and that the invariant is not vacuous.

## What is assumed or not proved

* **The model–code correspondence is an audit, not a proof.** Verus cannot parse the real
  `spider-storage` crate (tokio, async, `HashMap`, `thiserror`), so the proof verifies a
  model whose operations mirror the state-machine core of
  `components/spider-storage/src/cache/task.rs` line by line. The correspondence table in
  the module doc of `src/lib.rs` maps every model item to the real one. A change to the real
  code must be mirrored by hand into the model; the proof does not detect a drift.
* **Per-task serialization is assumed.** Every operation on one task in the real code runs
  under that task's `tokio::sync::Mutex` (`SharedTaskControlBlock::inner`), so the model is
  the per-task sequential object that the mutex produces. The proof assumes the mutex does
  its job; it does not verify the locking protocol itself.
* **`SharedTaskControlBlock::reset` is excluded**, per the proof's mandate. It moves a
  terminal task back to `Pending`/`Ready`, clears the live-instance pool, and resets the
  retry counter, which would break C6's terminal-finality and one-success claims. It has no
  callers in the repository — C6 holds for the code as it runs; it is false for a variant
  where `reset` can execute.
* **Data-plane steps are out of scope.** The input fetch of the registration path
  (`fetch_inputs`, which can fail without touching any state the model tracks), the output
  writes, the prepared children, the test hooks, and the TDL context and timeout policy
  never touch the task's state, live instances, retry counter, or unfinished-parent count,
  so the model omits them. The job-level bookkeeping around them (C7's counters, C5's job
  states) is a separate invariant.
* **The `Pending → Ready` edge relies on a C7 fact**, which the model proves as part of
  `inv`: a task with unfinished parents is `Pending` or `Cancelled`. This is what makes the
  child-completion block's write `state = Ready` fire only from `Pending`; without it, the
  write could in principle move a `Ready` or `Running` child (the real code checks only
  terminality). The real code maintains the same coupling by construction, but the global
  C7 statement (each task's count equals its predecessors that have not succeeded) is not
  proved here.
* **`TaskState::Failed(String)` is modeled as `Failed(u64)`**, and the
  `TaskAlreadyTerminated` error's state payload is dropped from the model's error type:
  nothing in the state machine inspects either, and every proved property is independent of
  the payload.
