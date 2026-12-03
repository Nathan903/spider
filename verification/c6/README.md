# C6 · task state and one success per task

The supplied `notionsdoc.md` states C6 in §7.2.

> **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected.

For one in-memory regular, commit, or cleanup task control block (TCB), with
`SharedTaskControlBlock::reset` never called, **at most one live instance can
move the task to `Succeeded`**. The count is zero for a task that fails, is
cancelled, or has yet to succeed. A success is counted at the assignment to
`Succeeded`, even if the enclosing async operation later fails.

## Reproduce

From the repository root, with Python 3 and `verus` on `PATH`, run

```sh
python3 verification/c6/verify.py
```

The run on Linux aarch64 used Verus `0.2026.05.03.8b81855.dirty` (commit
`8b818557779fbdf85fa6cbff10b8b35f86cddd4e`), Rust 1.95.0, and Z3 4.12.5.
It reported `verification results:: 36 verified, 0 errors`. The runner invokes
`verus --crate-type=lib --no-cheating` on a temporary file. To also inspect
the exact Rust input, run `python3 verification/c6/verify.py --emit /tmp/c6.rs`.

## What the proof checks

- A regular task with parents starts `Pending`. Completion of its last
  unfinished parent makes it `Ready` if it is still pending. A regular task without parents and a termination task
  start `Ready`. Registration is allowed in `Ready` and `Running` with room
  in the pool. Regular registration must also read the inputs successfully.
- A task accepts a success or failure only from one of its live instances
  while it is running.
  A failure with retries left consumes one and keeps the task `Running` if
  another instance is live, otherwise it makes the task `Ready`. A failure
  with no retry left makes it `Failed`. Cancellation preserves every terminal
  state and can cancel any nonterminal state.
- All three terminal states are absorbing and reject registration. An ID
  absent from this task's live set is rejected. With matching arity, a winning
  instance's duplicate gets `InvalidTaskInstanceId`. A still-live straggler
  gets `TaskAlreadyTerminated` and its report removes it from the pool.
  Both reports preserve the retry count and terminal state. Regular success checks
  output count before checking membership, so a malformed report can get
  `OutputsLengthMismatch` first. An admission precheck can pass for two
  instances. The final success operation checks again under the task lock.
- `step` proves the allowed state changes and rejection conditions for each
  operation. `check_execution` starts with an arbitrary configuration, runs
  an arbitrary sequence of operations, and records their actual results.
  `one_success_per_task` proves by induction on finite histories that the
  number of accepted success operations is one exactly when the final state
  is `Succeeded`, and zero otherwise. `duplicate_and_straggler` checks a
  two-instance execution for both a late success and a late failure.

**Reading the arrows in §7.2 as an exhaustive diagram gives a false invariant.**
Cancel a newly created task before registration to get `Pending → Cancelled`
or `Ready → Cancelled`. Or register a single instance with zero retries and
force-remove it to get `Running → Ready`. That edge consumes no retry and
requires no failure report. Both witnesses are checked in Verus. Section 8.5
describes these cases.

## Source coverage and assumptions

The runner inserts method bodies from the current checkout into the
[Verus proof](task.rs.in). It checks the terminal predicate, hash-set pool
operations, retry initialization and consumption, and the base methods for
registration, admission, success, failure, forced removal, and cancellation.
It also uses the constructors' initial state expressions, the regular
registration and success checks inside their locks, and one iteration of the
parent-completion update under the successor's lock. This includes the case
where the successor counter is decremented before a terminal-state error.
[Storage implementation](../../components/spider-storage/src/cache/task.rs) ·
[Task states](../../components/spider-core/src/task/mod.rs)

The connection to the running service has the following assumptions.

- One TCB retains its identity. Its Tokio mutex serializes these operations
  across all handles. The async wrappers and callers must perform their
  C6-relevant mutations in the checked order and under that lock. Read-only
  work on these fields and early returns before their mutation leave the
  projection unchanged. The only excluded state writer is the authorized
  regular-task reset. It remains present in production.
- The harness projects construction onto state, parent count, instance limit
  and retries. It represents output vectors by length, input reads by their
  result, failure messages by opaque values, and errors by the discriminants
  used by the checks. It uses a checked integer maximum and Verus's standard
  library specifications for Rust's `HashSet<u64>`. The task chooses the next
  state independently of message contents. Instance IDs may repeat. Membership
  is tested at report time.
- The proof permits arbitrary interleavings of operations on one task,
  including arbitrary parent notifications. It does not verify Tokio, graph
  construction or notification delivery, output writes, shutdown, job/DB/RPC
  behavior, or eventual progress. A service-level conversion of a rejected
  success into a failure is another checked task operation if it reaches the
  TCB. A restart can rebuild the TCB and re-execute a logical task (§9.1).
  The count applies separately to each TCB lifetime.
