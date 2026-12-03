# Proof of invariant C6 (task state machine) with Verus

This crate (`verus/c6`) proves invariant C6 from `notionsdoc.md` §7.2 for the task
control block of `components/spider-storage/src/cache/task.rs`:

> **C6: Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`,
> `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new
> instance, and an unknown instance is rejected.

C6 holds in the production code as written, with one exclusion that the task
description permits: `SharedTaskControlBlock::reset` (task.rs:453). `reset` moves a task
back to `Ready`/`Pending` and would break the state machine (`Succeeded → Ready`); it has
no callers anywhere in the repository (it exists only as dead code), so the model omits it.

## Reproduction

Requirements: Verus 0.2026.05.03 (`/home/nathan/verus/source`, built with
`target-verus/release/{rust_verify,cargo-verus}`) and its `vstd`. The `Cargo.toml` paths
point at that checkout; adjust them for another install.

```sh
cd verus/c6
export PATH=/home/nathan/verus/source/target-verus/release:$PATH

# Verify the crate (the proof):
cargo-verus build
#   verification results:: 41 verified, 0 errors

# Integrity check: the crate uses no assume/admit/axioms/external_body
# (forwarded to the root crate only; vstd itself is the standard trusted base):
cargo-verus verify --fwd-verus-args-to roots -- --no-cheating
#   verification results:: 41 verified, 0 errors

# Run the verified scenario proofs as plain code (panics on any violation):
cargo-verus build --examples && ./target/debug/examples/scenarios
#   C6 scenarios: all passed
```

## What is proven

The crate contains two layers, tied together machine-checked:

- **An executable model** (`TaskControlBlockBase`, `InstancePool`, `RetryCounter`) whose
  method bodies are transcribed branch-for-branch from the production code, with
  `requires`/`ensures` contracts. Each modeled operation (`register`, `admit_success`,
  `succeed_task_instance`, `fail_task_instance`, `force_remove_task_instance`,
  `cancel_non_terminal`, `become_ready`) has the postcondition
  `spec_eq(view(self), step(view(old(self)), op))`: the effect of the executable code
  equals the effect of one `step` of the spec transition system.
- **A spec transition system** (`SpecTcb`, `Op`, `step`) plus theorems over it.

Theorems (all `pub proof fn` in `src/lib.rs`):

| Theorem | Statement |
| --- | --- |
| `step_edge_valid` | Every operation takes only the edges of the C6 automaton (`edge_valid`): `Pending → Ready/Cancelled`, `Ready → Running/Cancelled`, `Running → Ready/Running/Succeeded/Failed/Cancelled`, terminal self-loops only. |
| `seq_edges_valid` | The same, inductively over any finite sequence of operations (`edges_valid`). |
| `step_preserves_inv`, `seq_preserves_inv` | The invariant `inv` — Pending/Ready tasks have no live instances, Running tasks have at least one — holds at creation and after every step and every sequence. |
| `step_terminal_absorbing`, `seq_terminal_absorbing` | A terminal state (`Succeeded`/`Failed`/`Cancelled`) never changes along any sequence: terminal states are final. |
| `at_most_one_success` | **One success per task**: along any history, the task enters `Succeeded` at most once (`success_count ≤ 1`). |
| `success_count_implies_succeeded` | Once entered, `Succeeded` persists to the end of the history. |
| `lemma_remove_absent` | Helper: removing a non-member is the identity (used for the error paths). |

The executable methods' contracts additionally pin the rejection semantics of C6:

- `register_task_instance` / `ensure_registrable` return `TaskAlreadyTerminated` for a
  terminal task (a terminal task accepts no new instance), `TaskNotReady` for a
  non-ready task, and `TaskInstanceLimitExceeded` at the instance limit — with the task
  state unchanged on every rejection.
- `admit_success`, `succeed_task_instance`, `fail_task_instance` return
  `InvalidTaskInstanceId` for an instance id not in the pool (an unknown instance is
  rejected) and `TaskAlreadyTerminated`/`TaskNotRunning` for the other checks, with the
  exact production pool mutations mirrored on the error paths.
- `fail_task_instance`'s `Ok` postcondition pins the retry law: with retries left it
  returns the task to `Ready` iff the failed instance was the last live one (else
  `Running`), and with no retries left it returns `Failed`.

Executable scenario proofs (`scenario_*`, verified statically and run at runtime by
`examples/scenarios.rs`) demonstrate each C6 clause end-to-end:

- `scenario_terminal_accepts_no_new_instance` — registration on a terminal task fails,
  state unchanged.
- `scenario_unknown_instance_is_rejected` — admit/succeed/fail all reject an unknown id,
  `force_remove` returns false, state unchanged.
- `scenario_one_success_per_task` — the first success report moves the task to
  `Succeeded`; a report from a surviving instance, a duplicate report, and a new
  registration are all rejected.
- `scenario_retry_then_terminal` — the retry cycle `Ready → Running → Ready → Running`,
  then `Failed` when retries are exhausted, then no further registration.
- `scenario_pending_becomes_ready` — the parent-completion edge `Pending → Ready`, then
  `Ready → Running` on registration.

## Transcription

Model item (`src/lib.rs`) ↔ production code (`components/spider-storage/src/cache/task.rs`):

| Production | Model | Notes |
| --- | --- | --- |
| `TaskState` (spider-core/src/task/mod.rs:42) | `TaskState` | `Failed(String)` modeled as `Failed` without the message payload; no transition reads it. |
| `CacheError::StaleState(StaleStateError)`, `CacheError::InternalError(InternalError)` | `Error` | Flattened to the five variants the task checks produce. |
| `InstancePool` (task.rs:865) | `InstancePool` | Same `HashSet` via `vstd::hash_set::HashSetWithView<u64>` (`TaskInstanceId` is `u64`, spider-core/src/types/id.rs:176); `create` clamps `max` to ≥ 1 like production. |
| `RetryCounter` (task.rs:928), `retry()` (task.rs:950) | `RetryCounter` | Same saturating decrement. |
| `TaskControlBlockBase` (task.rs:970) | `TaskControlBlockBase` | |
| `TaskControlBlock::create` (task.rs:638), `TerminationTaskControlBlock::create` (task.rs:845) | `TaskControlBlockBase::new` | Initial state `Ready` (no parents / termination tasks) or `Pending`. |
| `ensure_registrable` (task.rs:1005) | `ensure_registrable` | Same check order: terminal → not Ready/Running → instance limit. |
| `add_task_instance` (task.rs:1020) | `add_task_instance` | Unconditional, as in production; production only calls it after `ensure_registrable` admits. |
| `register_task_instance` (task.rs:989) | `register_task_instance` | |
| `admit_success` (task.rs:1038) | `admit_success` | Includes production's pool removal on the terminal path. |
| `succeed_task_instance` (task.rs:1066) | `succeed_task_instance` | Pool removal precedes the state checks, as in production. |
| `fail_task_instance` (task.rs:1103) | `fail_task_instance` | |
| `force_remove_task_instance` (task.rs:1138) | `force_remove_task_instance` | `Running → Ready` only when the pool empties. |
| `cancel_non_terminal` (task.rs:1153) | `cancel_non_terminal` | Any non-terminal state → `Cancelled`. |
| Child update in `succeed_task_instance` (task.rs:597-606) | `become_ready` / `Op::BecomeReady` | See assumptions below. |
| `SharedTaskControlBlock::reset` (task.rs:453) | omitted | Dead code; excluded per the task description. |
| `fetch_inputs` between the checks in the shared-TCB `register` (task.rs:405-419) | not modeled | Fails without state change; irrelevant to C6. |
| Output-count checks and output writes (task.rs:560-577) | not modeled | C8's concern, not C6. |

`Op` is exhaustive for the production state-mutation sites: every assignment to
`base.state` in `spider-storage/src` is one of the modeled operations, or the initial
`create` state, or `reset` (excluded).

## Assumptions and what is not machine-checked

- **The model is a transcription, not the production code itself.** The link from the
  model to production is by inspection: same fields, same checks, same check order, same
  mutation order (verified in the transcription table above), plus the runtime scenario
  run. Machine-checked are the model's behavior, the rejection semantics, and the
  automaton theorems. Production's own unit tests (e.g.
  `fail_instance_then_reject_stale_and_surviving`,
  `only_a_live_instance_of_a_running_task_with_matching_outputs_is_succeedable`) exercise
  the same behavior but are not part of this proof.
- **`reset` never runs.** `SharedTaskControlBlock::reset` has no callers in the
  repository. If it ran, C6 would be false: it sets a terminal task back to
  `Ready`/`Pending` and clears the pool.
- **`BecomeReady` applies to a `Pending` child.** Production sets the child `Ready`
  when its unfinished-parents counter reaches 0 (task.rs:590-605). A child with 0
  unfinished parents cannot be `Ready`/`Running` already, because registration requires
  `Ready`, which requires that counter to have reached 0 — so at the moment the last
  parent completes the child is `Pending` (and the site also checks the child is not
  terminal). That bookkeeping argument (C7's counter invariant) is not itself
  machine-checked here; the model takes `Pending → Ready` and leaves other states
  unchanged.
- **Instance ids are unique.** `TaskInstanceId` is a `u64` issued per instance. Like
  production, the model does not remember succeeded ids, so a *reused* id could be
  registered again after a `Running → Ready` transition; with fresh ids (production's
  behavior) every registration adds a new pool member.
- **Sequential semantics.** C6 is enforced "under the task's lock". The proof covers
  the per-call semantics; linearizability of concurrent callers through the
  `tokio::sync::Mutex` is by inspection, and production's existing concurrency tests
  cover the interleavings.
- **`vstd` is trusted**, including `HashSetWithView` (the standard Verus trusted base;
  the crate itself passes `--no-cheating`).
- **The instance-limit bound is not proved.** The `is_full` guard
  (`pool.len() >= max_instances`) is modeled faithfully as a condition, but the
  preservation bound `len(pool) ≤ max_instances` (part of C9, not C6) is not stated.
- **The `Failed(String)` message payload is dropped**, and the error enum is flattened;
  neither affects the state machine.

## Verification summary

- `cargo-verus build`: **41 verified, 0 errors** (crate contents: the model, its
  contracts, the theorems, and the scenario proofs).
- `cargo-verus verify --fwd-verus-args-to roots -- --no-cheating`: **41 verified, 0
  errors** (no assume, admit, axiom, or external_body in this crate; vstd, the standard
  trusted base, is excluded from the check).
- `./target/debug/examples/scenarios`: **all scenarios pass at runtime**.
