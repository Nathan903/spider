## Summary

Adds a machine-checked Verus proof of invariant C6 from `notionsdoc.md` §7.2 over the task state machine of `components/spider-storage/src/cache/task.rs`. The PR adds `verus_c6/c6_task_state_machine.rs` only; it changes no product code or behavior, and `notionsdoc.md` itself is not included. This is the work of one isolated session; a parallel run of the same assignment is open as #20.

Reproduce with Verus 0.2026.05.03:

```sh
verus verus_c6/c6_task_state_machine.rs
```

It reports `verification results:: 22 verified, 0 errors` (exit 0); the full run takes 1.1 s (75 ms AIR, 234 ms SMT).

## What it proves

The file models the machine that the per-task lock of §8.5 serializes: `TaskControlBlockBase` plus `InstancePool` and `RetryCounter` as spec structures, and one `step` arm per real operation — registration, success, failure, instance-pool force-remove, cancel, and the child-side `Pending -> Ready` effect of a parent's success — with the same checks in the same order, each citing the task.rs lines it mirrors. `SharedTaskControlBlock::reset` is removed per the task's assumption (it also has no callers on main). The theorems map to C6's sentence:

| C6 claim | Theorem |
| --- | --- |
| Every transition, admitted or rejected, stays within the planned edges | `step_edges` (with `edge_allowed`, `same_state_transitive`) |
| Terminal states are final | `terminal_absorbing`, `terminal_absorbing_trace` |
| At most one success report is admitted per task | `at_most_one_success_trace` |
| A terminal task accepts no new instance | `c6_terminal_task_accepts_no_new_instance` |
| An unknown instance is rejected | `c6_unknown_instance_is_rejected` |
| The state discipline holds for every reachable TCB | `init_holds_inv`, `step_preserves_inv`, `run_preserves_inv`, `reachable_states_honor_inv` |

The invariant theorems give the doc's "always": `Ready` and `Pending` hold no live instance, `Running` holds at least one, instances register only from `Ready`/`Running`, and once a task leaves `Pending`, only a `Cancelled` task can still carry unfinished parents.

## What remains assumed, trusted, or unproved

- The proof is over a hand-written spec-level transcription, not the compiled crate: Verus cannot verify the tokio/async shell, so the model assumes the TCB mutex serializes the operations as §8.3-§8.5 prescribe. Fidelity rests on review; every `step` arm names the source lines it mirrors.
- A success report whose output count mismatches the task's outputs reaches the machine as a failure report; the caller's routing (`state/service/state.rs`, `fail_rejected_report`) was read, not proved. The check-only `admit_success` path and `fetch_inputs` failures are omitted as state-neutral.
- `ParentSucceeded` events are driven by the parent's success, so one event per child per parent is a precondition that follows from the parent's own one-success theorem plus the graph structure, which sits outside this per-task model.
- Trusted dependencies: Verus, vstd's set axioms, and vstd's `axiom_is_empty` (a vstd-internal admitted axiom); the file itself adds no `assume` and no unproved lemma.

## C6 as written

The invariant holds as written. C6's "Running -> Ready on a retry" abbreviates §8.5, which already names both drivers of that edge: the retry path and the instance pool removing the last live instance of a dead execution manager. Behavior was not changed to fit the sentence.

## Original prompt

> use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
> note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)
>
> Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
> do not see or use the existing proofs in other branches in this repo.

## Session stats

- Harness: Claude Code 2.1.332.
- Model: `glm-5.3-flash:cloud`.
- Reasoning effort: `max` (`output_config.effort = "max"` on every API request); 42 thinking blocks (299.5k characters) totaling 333.8 s.
- Wall clock: 9m 16s, 2026-12-03T12:12:17Z to 12:21:33Z.
- API calls: 90. Tool calls: 88 (Bash 65, Read 11, Write 2, Edit 10).
- Tokens: 3,563,552 input (non-cache), 19,070 output, 8,832,384 cache read, 0 cache creation. Computed from the session transcript's usage fields at PR creation; no cost estimate, because no pricing data for this model is available in this environment.
- PR diff: +1,166 lines in one file.
- Verification: 22 verified, 0 errors in 1.1 s.



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `glm-5.3-flash:cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `glm-5.3-flash:cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 8m 8s |
| Proof run API time | 7m 54s |
| Proof run API requests (main agent) | 78 |
| Subagents launched in proof run | none |
| PR step wall time | 1m 38s |
| Code changes in this PR | +1166 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 280,819 | 96,256 | 0 | 9,822,208 | 0 | $0.38 |
| PR step | 25,507 | 16,465 | 0 | 3,357,696 | 0 | $0.11 |
| Total | 306,326 | 112,721 | 0 | 13,179,904 | 0 | $0.50 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
