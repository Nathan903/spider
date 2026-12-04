# Description

Add `verification/c6.rs`, a standalone Verus model of the task control block's state machine. It proves that every finite modeled trace has at most one accepted transition to `Succeeded`, that terminal tasks cannot register another instance, and that unknown instance reports are rejected. It also verifies a counterexample to C6's listed transition path.

C6's arrows are incomplete if they are intended to enumerate every allowed transition. Job deactivation calls `cancel_non_terminal`, which moves any non-terminal task, including a `Pending` task, directly to `Cancelled` ([job.rs](components/spider-storage/src/cache/job.rs#L768), [task.rs](components/spider-storage/src/cache/task.rs#L1153)). Removing the last live instance also moves a `Running` task to `Ready` ([task.rs](components/spider-storage/src/cache/task.rs#L1138)). The proof models these behaviors and does not change runtime behavior.

The proof is not mechanically connected to the production Rust implementation. It treats lock-protected operations as atomic, models the instance pool with a Verus set, omits the instance limit and parent-counter accounting, and excludes `SharedTaskControlBlock::reset` under the requested no-reset assumption. It does not prove output-write behavior, liveness, or system-wide invariants. No proof from another branch was consulted.

## Original prompt

```text
use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

## Session metadata

- Harness: Claude Code.
- Model recorded in the session transcript: `gpt-6-luna`.
- Recorded assistant-request span: 18 minutes 23 seconds, from 2026-12-03 13:00:15 UTC to 13:18:38 UTC.
- Recorded usage across 36 unique assistant request IDs: 143,767 input tokens, 3,109,248 cache-read input tokens, 0 cache-creation input tokens, and 56,404 output tokens, including 46,678 thinking tokens.
- Reasoning-effort setting: not present in the session metadata.

# Checklist

* [x] The PR satisfies the [contribution guidelines](https://docs.yscope.com/dev-guide/contrib-guides-overview.html).
* [x] This is not a breaking change.
* [x] No repository documentation changes are needed for this proof-only addition; the C6 transition mismatch is explained above.

# Validation performed

`verus verification/c6.rs --no-cheating` reported `12 verified, 0 errors` with Verus `0.2026.05.03.8b81855.dirty`; the measured proof run took 0.70 seconds. No Cargo tests were run because the change adds only a standalone Verus proof file.

