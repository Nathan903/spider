# Description

C6's task state machine is now machine-checked with Verus against the production code in `components/spider-storage/src/cache/task.rs`. The verifier reports **23 verified, 0 errors**; a plain `cargo build`, workspace clippy with `-D warnings`, and the crate's 271 unit tests pass. The proof targets the real `TaskControlBlockBase`, `InstancePool`, and `RetryCounter` method bodies, not a copy or model of them, and three deliberate mutations each make verification fail.

## Original prompt

```text
/goal use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
The proof must verify the production code itself, not a copy or model of it.
```

## What changed

* `components/spider-storage/src/cache/task_spec.rs` (new): the `allowed_step` transition relation, the terminal-absorption and no-second-success lemmas, and the external specifications for `TaskState`.
* `components/spider-storage/src/cache/task.rs`: `verus!` blocks with contracts on the production control-block operations; a `TaskOpError` result type that separates the state-machine decision from `CacheError` construction; verified `complete_parent` and initial-state helpers; removal of the unused `SharedTaskControlBlock::reset` and the fields its removal made dead.
* `Cargo.toml`, `components/spider-storage/Cargo.toml`, `Cargo.lock`: the pinned `vstd` dependency (`=0.0.0-2026-04-20-1748`) and the Verus package metadata.

Executable behavior is unchanged. The same errors are produced through a plain-Rust `From<TaskOpError> for CacheError` mapping, and all 271 unit tests pass, including the straggler and duplicate-report tests that assert these error variants.

## What is proved

For every operation of the control block, the contracts prove that its state change is one of:

* `Pending → Ready` when the last parent succeeds;
* `Ready → Running` and `Running → Running` when an instance registers;
* `Running → Succeeded` on a success;
* `Running → Failed` when retries are exhausted;
* `Running → Ready` on a retry with no other live instance, or when the instance pool removes the last instance;
* any non-terminal state `→ Cancelled`;
* no state change otherwise.

The contracts also prove that:

* a terminal task rejects instance registration and success/failure reports as `AlreadyTerminated`;
* an unknown instance is rejected as `UnknownInstance` before any state change;
* a success happens only from `Running`, lands in `Succeeded`, and removes the instance from the pool;
* the same instance cannot succeed twice, and no second success can occur at all because terminality is absorbing (the lemmas are checked over arbitrary sequences of allowed steps);
* a failure with retries left returns `Ready` or `Running`; exhaustion lands in `Failed`;
* instance-pool removal returns `Running → Ready` only when the last instance leaves;
* cancellation moves any non-terminal task to `Cancelled` and leaves terminal tasks unchanged;
* task creation states come from verified helpers: `Ready` without parents, `Pending` with parents, `Ready` for commit and cleanup tasks.

All writes to task state, the instance pool, and the retry counter in the crate are inside these verified methods or their verified initializers.

## How to reproduce

On a machine whose released Verus matches the pinned vstd, `cargo verus verify -p spider-storage` is enough. On this machine, Verus is built from source at `/home/nathan/verus/source` (2026-05-03), which does not match the crates.io vstd, so the local vstd source is patched in:

```bash
cp Cargo.lock /tmp/Cargo.lock.registry
PATH=/home/nathan/verus/source/target-verus/release:$PATH \
  cargo verus verify -p spider-storage \
  --config 'patch.crates-io.vstd.path="/home/nathan/verus/source/vstd"'
mv /tmp/Cargo.lock.registry Cargo.lock
```

Expected output: `verification results:: 23 verified, 0 errors` for the lib target and `0 verified, 0 errors` for the bin target. The patch makes Cargo rewrite `Cargo.lock` to the local vstd; the `cp`/`mv` restores the registry lock. Add `-- --no-cheating` to list the assumed specifications; it reports exactly the three `TaskState` assumptions described below.

Plain checks:

```bash
cargo build -p spider-storage --locked
cargo test -p spider-storage --lib --all-features --locked
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

## Assumed or unproved

1. **The async wrappers and `tokio::sync::Mutex` are outside Verus.** The proof assumes the mutex provides mutual exclusion and that every wrapper holds it for the whole operation. All 13 call sites of the base methods were audited; each is immediately under `self.inner.lock().await` in the wrapper.
2. **Three `TaskState` items from `spider-core` are specified by assumption**: `is_terminal`, `PartialEq`, and `Clone`. They mirror a one-line `matches!` and derived implementations. They are the only `assume_specification`s in the crate.
3. **The `From<TaskOpError> for CacheError` mapping is unverified plumbing.** It reproduces the previous error variants and messages exactly; existing tests assert several of those variants.
4. **Construction plumbing in `TaskControlBlock::create` is unverified.** The state values it stores come from the verified initial-state functions.
5. **vstd's standard-library specifications are trusted**, including the `HashSet` model, the `String` view, and `Clone`/`PartialEq` specs.
6. **The step from per-call contracts to "always" is a refinement argument, not a whole-program model.** Each call's pre/post pair satisfies `allowed_step`, calls to one task serialize on its mutex, and the sticky-terminal lemma covers the resulting sequence. The sequence lemma is verified; the serialization premise is assumption 1.

## C6 as written

C6 is not false, but its arrow chain is incomplete. Production also cancels `Pending` and `Ready` tasks (`cancel_non_terminal`; §8.5 says "A non-terminal task becomes `Cancelled`"), and it moves `Running → Ready` when the instance pool removes the last instance of a dead EM, not only on a retry (§8.5). `allowed_step` includes these documented edges; behavior was not restricted to match the shorter arrow list. The remaining claims — one success per task, a terminal task accepts no new instance, an unknown instance is rejected — hold as written and are verified.

# Checklist

* [x] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This isn't a breaking change. (The unused `SharedTaskControlBlock::reset` and the fields it made dead were removed, as allowed by the task; no caller exists.)
* [x] Necessary docs have been updated, OR no docs need to be updated. (The spec and its trusted boundary are documented in `task_spec.rs`; no user-facing docs change.)

# Validation performed

* Verus: `verification results:: 23 verified, 0 errors` (lib), `0 verified, 0 errors` (bin).
* `cargo build -p spider-storage --locked`: pass.
* `cargo test -p spider-storage --lib --all-features --locked`: 271 passed, 0 failed, 5 ignored.
* `cargo check --workspace --all-targets --all-features`: pass.
* `cargo clippy --workspace --all-targets --all-features -- -D warnings`: pass.
* `rustup run nightly rustfmt --edition 2024 --check components/spider-storage/src/cache/task.rs components/spider-storage/src/cache/task_spec.rs`: pass. A repo-wide `cargo +nightly fmt --all -- --check` reports a pre-existing diff in `components/spider-core/src/types/id.rs` under this machine's nightly, unrelated to this branch.
* Mutation checks: removing the terminal check from `ensure_registrable`, removing it from `succeed_task_instance`, and changing the success result state to `Ready` each make verification fail with the expected postcondition.
* `--no-cheating` reports exactly the three `TaskState` `assume_specification` declarations and no other cheating construct.

## Session stats

Stats summed from the Claude Code session transcript at 2026-12-04T19:49:56Z, while opening the PR, deduplicated per API response:

* **Harness**: Claude Code.
* **Model**: `deepseek-v4.1-flash:1017-cloud` (gateway).
* **Reasoning effort**: `max`; thinking `adaptive`; `max_tokens` 32,000.
* **Wall-clock**: 27m33s total at snapshot; the proof phase took 25m41s and ended when the PR request arrived.
* **Turns and calls**: 2 human turns, 227 API responses, 244 tool calls (194 Bash, 23 Read, 22 Edit, 4 Write, 1 Skill).
* **Tokens**: 45,392,258 input tokens processed (825,986 uncached + 44,566,272 cache reads; 0 cache writes) and 178,320 output tokens. The proof phase alone used 489,145 uncached input, 36,556,416 cache reads, and 158,228 output tokens.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `deepseek-v4.1-flash:1017-cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `deepseek-v4.1-flash:1017-cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 25m 41s |
| Proof run API time | 13m 50s |
| Proof run API requests (main agent) | 201 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 7s |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +642 / −105 in 6 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 287,723 | 159,323 | 0 | 36,821,248 | 0 | $23.83 |
| PR step | 8,832 | 22,689 | 0 | 9,354,496 | 0 | $5.29 |
| Total | 296,555 | 182,012 | 0 | 46,175,744 | 0 | $29.12 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.


### Ollama Cloud list-price estimate

At the recorded off-peak rates ($0.15 per million uncached input tokens, $0.003 cached input, $0.60 output), the proof phase is approximately $0.25; the full proof-and-PR session is approximately $0.29. These estimates use the final harness aggregates, not Claude Code's fallback pricing above. The transcript's per-message usage does not exactly match the aggregate; the archive preserves that discrepancy. Neither estimate is a provider invoice.
