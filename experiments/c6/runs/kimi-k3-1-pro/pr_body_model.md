# Description

Adds a standalone Verus transition model for invariant C6 and proves it for every finite sequence of task operations. The model covers regular and termination tasks, including registration, success, failure and retry, instance-pool removal, cancellation, and parent completion.

Removes `SharedTaskControlBlock::reset` under the requested no-reset assumption. Reset would violate C6 by moving a terminal task back to `Pending` or `Ready` and permitting another success. Its unused private reset helpers and bookkeeping fields are removed too.

**Breaking change:** removing the public `SharedTaskControlBlock::reset` method changes the crate API, although it has no callers in this repository. The PR title marks this with `!`.

## Proof scope

The proof establishes that:

- Task states follow only the C6 edges or remain unchanged, including `Running → Ready` after a retry or removal of the last live instance.
- Terminal tasks reject new instances and retain their terminal state.
- Success and failure reports from unknown instances are rejected.
- Success requires a known instance of a `Running` task.
- A ghost success counter remains at most one throughout every trace.

Reproduce with Verus `0.2026.05.03.8b81855.dirty`:

```bash
verus verus/c6_task_state.rs --no-cheating
```

Expected result:

```text
verification results:: 5 verified, 0 errors
```

The proof contains no local `assume`, `admit`, external bodies, or uninterpreted specifications. It uses the standard `vstd` finite-set axioms.

## Assumptions and unproved properties

This is a standalone transition-model proof, not direct verification of the async production Rust. The correspondence with `TaskControlBlockBase` and the successor update was checked manually. The proof assumes that the production mutex serializes operations and that `HashSet` matches the modeled finite set. Tokio locking, input/output serialization, output writes, fatal-error handling, and other subsystems remain outside the proof.

## Execution statistics

These measurements cover the original proof request through its final report, excluding the later PR-creation request. Token counts come from the Claude Code transcript after deduplicating streamed chunks by message ID.

| Measurement | Recorded value |
| --- | ---: |
| Harness | Claude Code |
| Model | `kimi-k3.1-pro:cloud` |
| Reasoning effort | `max` |
| Wall-clock duration | 11 minutes 11.366 seconds |
| Start and end (UTC) | 2026-12-03 12:33:09.210 to 12:44:20.576 |
| Model messages with usage records | 85 |
| Uncached input | 201,139 tokens |
| Cache-read input | 11,819,396 tokens |
| Cache-creation input | 0 tokens |
| Output | 39,380 tokens |
| Total, including cache reads | 12,059,915 tokens |
| Thinking tokens reported separately by the gateway | 0 tokens |
| Web searches and fetches | 0 |
| Final timed Verus invocation | 789 ms total; 239 ms SMT run |
| Final SMT resource count | 562,023 rlimit |

The gateway reported no separate thinking tokens; this does not imply that no reasoning occurred.

## Original prompt

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

# Checklist

* [x] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is a breaking change and has been indicated in the PR title.
* [x] No separate documentation update is needed; the proof and this description record its scope and reproduction command.

# Validation performed

- `verus verus/c6_task_state.rs --no-cheating`: 5 verified, 0 errors.
- `cargo test -p spider-storage --lib cache::task::tests`: 18 passed, 0 failed; compilation finished in 50.12 seconds and the tests finished in 0.01 seconds.
- `cargo +nightly clippy -p spider-storage --lib --tests -- -D warnings`: passed in 36.02 seconds.
- `rustfmt +nightly --edition 2024 --check verus/c6_task_state.rs`: passed.
- `git diff --check`: passed.
- KVerus local postprocessing: 0 errors; only warnings for untracked files. No dynamic rule repository was configured.
- `task lint:fix-rust` could not start because `tools/yscope-dev-utils/exports/taskfiles/utils/utils.yaml` is absent. A direct workspace-wide `cargo +nightly fmt --all -- --check` reports unrelated pre-existing formatting differences; the new Verus file passes its direct format check.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html

