# C6: task control blocks

The task supplied `notionsdoc.md` separately; it is not tracked in this repository. Its
section 7.2 states C6 as follows:

> **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`,
> `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no
> new instance, and an unknown instance is rejected.

This proof concerns C6 and the current source in this worktree. It proves the
terminal-state, one-success and ID-membership parts under the boundary below. The short
state diagram omits real transitions, and an instance's identity cannot always be
recovered from its ID; the counterexamples are described below.

## Reproduce

From the repository root, with Python 3 and Verus on `PATH`:

```sh
verus --version
python3 proofs/c6/verify.py
cargo test --locked -p spider-storage --lib c6_ -- --nocapture
cargo test --locked -p spider-storage --lib cache::task::tests:: -- --nocapture
cargo test --locked -p spider-storage --lib --features test-hooks cache::job::tests::a_report_ -- --nocapture
```

`VERUS=/path/to/verus python3 proofs/c6/verify.py` selects another verifier. To inspect
the complete source submitted to Verus, add `--emit /tmp/spider-c6.rs`. The proof was run
with Verus `0.2026.05.03.8b81855.dirty`, Linux aarch64, toolchain
`1.95.0-aarch64-unknown-linux-gnu`: it reported **33 verified, 0 errors** with
`--no-cheating`. The task-control group passed 21 tests, including a concurrent
success-report test; the job-level group passed 6 tests. The exact verifier version
matters if a later Verus release changes its syntax or standard-library specifications.

## What is checked

`verify.py` reads the current `task.rs` and `TaskState` source. It checks the production
method signatures, inserts their **actual bodies** into the Verus contracts in
`c6.rs.in`, and invokes Verus. The extracted code covers `TaskState::is_terminal`,
`InstancePool` creation and membership operations, `RetryCounter::new` and `retry`,
and the registration, admission, success, failure, removal and cancellation methods of
`TaskControlBlockBase`. It also extracts the per-successor update in regular-task
success. The one transformation in that update replaces its `continue` with `return
Ok(())`: the wrapper handles one successor, while the production code continues its
successor loop. Error conversion is represented by the corresponding local error enums.

The proof establishes the following for one TCB, starting from its normal Pending or
Ready construction, and for **any finite sequence** of the modeled, serialized
operations. Its invariants hold at operation boundaries, as observed under the task
lock; intermediate instructions within one locked operation are not separate steps.

- The only state changes are Pending to Ready, Ready to Running, Running to Ready,
  Succeeded or Failed, and any nonterminal state to Cancelled. Self-transitions are
  allowed. A Ready task may be initial, and a Running task with another live instance
  can remain Running after a retryable failure or registration.
- Once Succeeded, Failed or Cancelled, the exact terminal state stays unchanged. A
  terminal task rejects registration. Terminality does not freeze all bookkeeping: a
  report from a known surviving instance can remove its ID and then return an error.
- A success is accepted only from Running and changes the state to Succeeded. A ghost
  counter starts at zero, increases exactly when the success method accepts, and is
  always at most one. `run_suffix` inductively proves preservation for arbitrary-length
  finite action sequences, and preserves an already-terminal state across the suffix.
- For admission, success, or failure, an ID absent from the TCB's set is rejected and
  the task state is unchanged. Direct base-method contracts also specify the check order
  and effects on the live-ID set and retry counter. If a regular report fails output
  validation first, the service can subsequently handle it as a failure; that later
  failure is another modeled action.

The proof includes a parent-count invariant: for a nonterminal task, its remaining
parent count is positive exactly when it is Pending. Parent-completion actions are
allowed nondeterministically, including repeated or otherwise invalid ones, with the
same guards and counter effects as the extracted code. A failed check may still have
changed the parent count, as in the implementation.

## Missing edges and ID reuse

If C6's displayed chain is read as the complete list of edges, it is false. A job
cancellation calls `cancel_non_terminal`, so both **Pending to Cancelled** and **Ready
to Cancelled** are possible. Removing the final live instance of a Running task also
causes **Running to Ready** without spending a retry. These are consistent with the more
complete description in section 8.5. The proof contains constructive examples of all
three; `c6_cancel_pending_and_ready` exercises the first two on actual TCBs, and the
existing `force_remove_only_instance_resets_to_ready` test exercises the last.

At the TCB boundary, “unknown” means an ID absent from the current live-ID set. That
membership check is proved; a stronger claim that *every report from an instance which
has left is forever rejected* is false if an ID is reused. The constructive proof and
`c6_removed_instance_id_reuse_accepts_late_report` do the following: register A with ID
1, remove A, register B with ID 1, and submit a report carrying ID 1. The TCB accepts the
report because it cannot distinguish A's report from B's. The test directly supplies
the reused ID; it does not run the allocator through a full wraparound. In production,
`TaskInstancePoolHandle::get_next_available_task_instance_id` uses a `u64` atomic
`fetch_add`, which wraps, so freshness is not unconditional for a sufficiently long
session. This does not invalidate the proved at-most-one success **per TCB lifetime**:
the stale report itself consumes that one success. It does invalidate the stronger
instance-provenance interpretation unless ID reuse is ruled out while old reports can
arrive.

## Assumptions and limits

- **Reset never runs**, as allowed by the task. `SharedTaskControlBlock::reset` remains
  present in production; it can take a terminal task back to Pending or Ready and would
  invalidate this proof and permit another success. The proof excludes reset rather than
  changing production behavior.
- The asynchronous wrappers, Tokio mutex, scheduling, and the connection between the
  model's atomic actions and all callers are not verified by Verus. The correspondence
  assumes that operations on the same TCB are serialized by its mutex, that the regular
  registration's check and add remain under the same lock even across input reads, and
  that no other unmodeled operation mutates the modeled fields. The source digest covers
  the unextracted production part of `task.rs`, including constructors and wrappers;
  changes make the script fail until reviewed. After checking the changed constructors,
  lock scopes, callers and state writes, update the digest in `verify.py` to the value
  reported by the script. This guards a manual review, not a formal refinement proof.
  The graph, job checks, RPCs, failure recovery, and behavior
  across reconstruction/restart are not verified. A newly reconstructed TCB starts a new
  proof lifetime, so this is not a durable exactly-once execution proof.
- The proof abstracts failure-message strings to opaque copyable tokens: the checked
  code stores or clones them without inspecting their contents. It omits contexts,
  timeout policies, output values, child jobs and error payload details unrelated to the
  state/ID properties. The standard `max` function is represented by a verified local
  equivalent, and standard-library `HashSet` behavior is taken from Verus/vstd's trusted
  specifications. `--no-cheating` rules out user-written assumptions and unverified
  proof bodies in this harness; it does not prove those standard-library specifications.
- The model permits arbitrary ID reuse and therefore does **not** assume allocator
  freshness for the at-most-one-success or absent-ID results. Identifying an ID with one
  physical execution forever needs the additional freshness condition discussed above.
  Liveness, output publication, task-graph consistency, instance bounds, and other
  invariants C1-C5/C7-C15 are outside this proof.
