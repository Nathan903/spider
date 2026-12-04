<!-- markdownlint-disable MD012 -->

# Description

This PR moves the bookkeeping protected by a task's lock (`TaskControlBlockBase`, `InstancePool`, `RetryCounter`) from `cache/task.rs` into `cache/task/base.rs`, and adds a Verus crate in `components/spider-storage/verus` that verifies that same source file. Verus proves invariant C6 of the storage design document for every sequence of operations on one task. The proof is of a corrected statement, because the transition list in the C6 row is false as written in two places. Behavior is unchanged.

The design document (`notionsdoc.md`, §7.2) is not in the repository and is not part of this PR. Its C6 row reads:

> **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected.

## Where C6 is false as written

* The row lists `Cancelled` only after `Running`. `TaskControlBlockBase::cancel_non_terminal` moves every non-terminal task to `Cancelled`, so `Pending → Cancelled` and `Ready → Cancelled` happen. `cancel_pending_task` and `cancel_ready_task` in `verus/src/c6.rs` prove both on the production code.
* The row says that `Running → Ready` happens on a retry. `TaskControlBlockBase::force_remove_task_instance` also makes that change when it removes the last live instance, for a task with no retries, and it consumes no retry. `force_remove_last_instance` in `verus/src/c6.rs` proves it. §8.5 of the design document already describes this case.

A wording that matches the code: "`Pending → Ready → Running → Succeeded` or `Failed`; `Running → Ready` on a retry or when the last live instance is removed; a cancel moves any non-terminal task to `Cancelled`."

## What is proved

`theorem_c6` in `verus/src/c6.rs` holds for a task created with any parameters, after any sequence of operations in any order:

* Every change of state is one of: `Pending → Ready` when a parent succeeds, `Ready → Running` on a registration, `Running → Succeeded`, `Running → Failed`, `Running → Ready` on a failure with a retry left or on a forced removal (each only when the last live instance leaves), and non-terminal `→ Cancelled` on a cancel.
* No operation changes a terminal state, including the message of `Failed`.
* A terminal task accepts no new instance: registration returns `TaskAlreadyTerminated`, and the set of live instances never grows.
* A success report, a success admission or a failure report for an instance that is not live returns `InvalidTaskInstanceId` and changes nothing.
* A task accepts at most one success report, and it ends `Succeeded` exactly when it accepted one.

## How the proof reaches the production code

* Each function in `base.rs` carries a contract in a `#[cfg_attr(verus_only, verus_spec(...))]` attribute. The contract says that the function changes the control block exactly as the pure function of the same name in `verus/src/task_model.rs` does. Verus checks all 19 function bodies of `base.rs` against these contracts.
* `verus/src/lib.rs` includes `base.rs` by path, so Verus reads the file compiled into `spider-storage`. A normal build ignores the `verus_only` items and gains no dependency.
* `apply` in `verus/src/c6.rs` maps each operation of the proof to the production function that it stands for. `register_regular_task_instance` mirrors the two-step registration in `SharedTaskControlBlock::register_task_instance`.
* The fields that decide a task's state (`state`, `instance_pool`, `retry_counter`, `num_unfinished_parents`) are private to `base.rs`, so the compiler rejects a write to them from `task.rs`.

## Changes to production code

* `TaskControlBlockBase`, `InstancePool` and `RetryCounter` move to `cache/task/base.rs`. `TaskControlBlockBase::new` replaces the two struct literals in `task.rs`.
* The successor update that was inline in `SharedTaskControlBlock::succeed_task_instance` becomes `TaskControlBlockBase::complete_parent`, with the same checks and errors. The count of unfinished parents moves from `TaskControlBlock` into the base with it. Termination tasks are created with zero parents.
* `SharedTaskControlBlock::reset` is removed, as the prompt allows. It is `pub` and has no callers in the workspace. `InstancePool::reset`, `RetryCounter::reset` and the two fields that only `reset` read (`num_parents`, `max_num_retries_allowed`) are removed with it.
* `components/spider-storage/Cargo.toml` declares the `verus_only` cfg, so that `unexpected_cfgs` does not warn.

## Assumed or unproved

* Four specifications in `verus/src/external_specs.rs` are assumed: `TaskState::is_terminal`, the derived `PartialEq` and `Clone` of `TaskState`, and `std::cmp::max`. `TaskState` itself is read from the real `spider-core`.
* `verus/src/cache/error.rs` copies the variants of `CacheError`, `InternalError` and `StaleStateError` that `base.rs` constructs, because the real enums cannot be imported without the whole crate. The copy affects only which error variant the proof names. Whether a call returns `Ok` or `Err` is proved on the production code.
* The async layer in `task.rs` is not verified. The proof relies on three facts found by reading it: every call into the base is made under the task's `tokio` mutex, `add_task_instance` is called only after `ensure_registrable` succeeded under the same guard, and a `base` value is never replaced after creation.
* Verus, Z3, rustc, the `HashSet` model of `vstd` and the `tokio` mutex are trusted.
* The proof covers the cached state of one task within one process. It says nothing about the DB, recovery, or the job-level counters of C7.
* `allow(verus_impl_method_marker)` on the three constructors in `base.rs` uses a marker internal to Verus `0.2026.05.03`. `verus_verify` adds that marker only to a `verus_spec` written outside `cfg_attr`.

# Checklist

* [ ] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [ ] This is a breaking change and that has been indicated in the PR title, OR this isn't a breaking change.
* [ ] Necessary docs have been updated, OR no docs need to be updated.

The breaking-change item is open because the removed `SharedTaskControlBlock::reset` is `pub`, although nothing in the workspace calls it. The docs item is open because the C6 row of the design document needs the corrected wording, and that document is not in the repository. The contribution guidelines were not checked.

# Validation performed

* `components/spider-storage/verus/verify.sh` prints `verification results:: 38 verified, 0 errors`. A from-scratch run took 20 s with Verus `0.2026.05.03.8b81855` (a local source build) and Rust `1.95.0`.
* `components/spider-storage/verus/verify.sh --no-cheating` reports four errors, one for each `assume_specification` in `external_specs.rs`, and no other.
* Six mutations of a copy of `base.rs` each made verification fail: cancel overwrites a terminal state, success skips the terminal check, success accepts an unknown instance, registration skips the terminal check, parent completion readies a terminal task, forced removal readies a terminal task.
* `cargo test -p spider-storage --lib --all-features`: 271 passed, 0 failed, 5 ignored.
* `cargo +nightly clippy -p spider-storage --all-targets --all-features -- -D warnings`: no warnings.
* `rustfmt +nightly --edition 2024 --check` on `task.rs` and `base.rs`, with the `.rustfmt.toml` of `yscope-dev-utils` at the pinned submodule commit: no diff.
* A temporary unit test, not included, cancelled a diamond task graph and observed that its `Pending` task D then rejected a registration with `TaskAlreadyTerminated(Cancelled)`.
* Not run: the MariaDB integration tests in `tests/test_spider_storage.rs`, `cargo yscope-linter`, and the `task lint` targets, because the lint submodule was not checked out.
* `cargo verus verify` was not used. With this local Verus build it panics while compiling the `vstd` published on crates.io, so `verify.sh` calls the `verus` binary directly.

# Run details

One prompt produced the change and the report above it. The figures come from the session transcript of the harness and cover the run up to that report. They exclude the later request to open this PR.

| Item | Value |
| --- | --- |
| Harness | Claude Code (CLI) `2.1.332`, started with `/goal` |
| Model | `claude-fable-5-2` |
| Reasoning effort | `high`, as recorded in the transcript |
| Human prompts | 1 |
| Subagents | none |
| Wall-clock time, prompt to final report | 22 min 49 s (2026-12-03 08:52:17 to 09:15:06 UTC) |
| Total duration reported by the harness | 1,379,573 ms (23 min 0 s) |
| API duration | 1,133,323 ms (18 min 53 s) |
| Tool duration | 244,989 ms (4 min 5 s) |
| API requests | 68 |
| Tool calls | 81 |
| Input tokens | 140 |
| Output tokens | 115,858 |
| Thinking tokens | 68,465 |
| Cache read input tokens | 11,824,780 |
| Cache creation input tokens | 417,122 |
| Cost reported by the harness | 13.67 USD |

The harness reports thinking tokens in a separate field. The transcript does not say whether the output token count includes them.

# Original prompt

Given as the argument of `/goal`:

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-fable-5-2[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-fable-5-2` |
| Reasoning effort | `high` |
| Proof run outcome | success (completed) |
| Proof run wall time | 23m 0s |
| Proof run API time | 18m 53s |
| Proof run API requests (main agent) | 68 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 15s |
| Code changes in this PR | +1295 / −378 in 11 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 140 | 115,858 | 68,465 | 11,824,780 | 417,122 | $13.67 |
| PR step | 22 | 12,762 | 4,369 | 2,903,035 | 23,259 | $1.46 |
| Total | 162 | 128,620 | 72,834 | 14,727,815 | 440,381 | $15.14 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
