# C6: at most one success per task control block

This Verus proof checks C6 (the task state machine and one success per task, from §7.2 of `notionsdoc.md`) for one in-memory task control block, from construction until discard, assuming that `SharedTaskControlBlock::reset` never runs. A success is the assignment to `TaskState::Succeeded`. It is not an admission check, a worker execution, an RPC acknowledgment, or a durable job commit.

## Reproduce

From the repository root, with Python 3 and `verus` on `PATH`, run:

```sh
python3 verification/c6/check.py
```

With Verus `0.2026.05.03.8b81855.dirty`, Rust `1.95.0`, and Z3 `4.12.5`, `base.rs` reported **24 verified, 0 errors** and `c6.rs` reported **6 verified, 0 errors**. The runner extracts code from the current working tree into a temporary directory and uses `--no-cheating` for both proofs. It does not build the Spider workspace or require a database.

## What holds

[`c6_history`](c6.rs) counts accepted `Succeed(id)` operations in an arbitrary finite history. It proves that the count is exactly one if the final state is `Succeeded`, and zero otherwise. The proof uses induction on the history length, with no bound on the number of reports, retries, or competing instances. Neither eventual success nor unique IDs across registrations is a premise.

[`c6_step`](c6.rs) checks every operation against a separate list of legal state changes. A terminal task keeps its state and rejects registration. An admission check, success, or failure for an ID absent from the task's live set returns `Unknown` without changing the task. A known ID reporting after termination is removed and rejected as `Terminal`. The proof includes both a duplicate report from the winning instance and a straggler report from a different live instance. An earlier successful admission check does not reserve the right to succeed.

## Where the shorthand in C6 needs qualification

- `Running → Ready` can happen with **zero retries**: start a parentless task with no retries, register its only instance, then [force-remove that instance](../../components/spider-storage/src/cache/task.rs#L1138). No failure report occurs. Verus checks this trace in `removal_without_retry`. On a reported failure with a retry left, the task becomes `Ready` only if no other instance is live; otherwise it stays `Running`.
- A parentless regular task and a termination task start `Ready`. [Cancellation](../../components/spider-storage/src/cache/task.rs#L1152) can take `Pending` or `Ready` directly to `Cancelled`, without visiting `Running`. Verus checks both cases in `cancel_before_dispatch`. These edges agree with §8.5 of `notionsdoc.md`; the arrows in C6 are not an exhaustive linear sequence.
- One success is not a durable guarantee for a logical `(job ID, task index)`. Suppose a running root job has two independent regular tasks. The first succeeds while the second is unfinished, so [the job remains running without a job-level commit](../../components/spider-storage/src/cache/job.rs#L889). If storage restarts, [recovery rebuilds the graph from its submission](../../components/spider-storage/src/cache/job.rs#L188). The first task can register a new instance and succeed again. Neither control block was reset. This counterexample follows from the caller and recovery code; Verus does not verify recovery.

## Proof boundary

The [model](model.rs) records the task phase, live IDs, instance limit, retries left, and unfinished-parent count. It ignores failure message contents. Each operation acts on a single task under its lock. `ParentDone` acts on the successor, separately from `Succeed` on the parent. It mirrors [the decrement and terminal check](../../components/spider-storage/src/cache/task.rs#L580), even when the decrement precedes an error. The proof does not assume that the caller sends exactly one notification per parent. Instead it proves from initialization that a nonterminal task with unfinished parents is `Pending`.

The [base contracts](base.rs.in) prove that the extracted `TaskControlBlockBase` methods produce the state and reply specified by the model, using the actual pool and retry-counter bodies. The [successor contract](successor.rs.in) verifies the update under one successor's lock; `continue` in the loop becomes a return from that single iteration. The harness uses vstd's specifications for `HashSet<u64>` and other standard-library operations. The source correspondence also relies on the [extractor](check.py) and its adapters: pattern matching for comparisons with `Running`, `Ord::max` for `std::cmp::max`, an explicit clone for the derived `Clone`, and stand-ins for error conversions and unused payload types. These adaptations affect only the proof harness.

The correspondence between the model and the [regular](../../components/spider-storage/src/cache/task.rs#L643) and [termination](../../components/spider-storage/src/cache/task.rs#L844) constructors, and the ordering and locking of calls in async wrappers, is a source-level argument. The regular wrapper [checks the output count before dispatch](../../components/spider-storage/src/cache/task.rs#L559). The [service can route a malformed success report through failure handling](../../components/spider-storage/src/state/service/state.rs#L506), so an acknowledgment of that RPC need not mean that the task succeeded. An input-read error before registration leaves the modeled state unchanged. An output-write or successor error *after* the success assignment does not undo it. The proof assumes mutex exclusion and that calls on the same task refer to the same control block. It does not verify Tokio, job locks, RPC routing, output or child publication, scheduler progress, the database, or recovery.
