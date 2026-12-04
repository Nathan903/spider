A Verus model of the task state machine in `components/spider-storage/src/cache/task.rs`, proving job-cache invariant C6 of `notionsdoc.md` §7.2 ("Task state machine, and one success per task"). C6 holds as written; no code or doc text changed to make it true.

The first commit adds `notionsdoc.md` so that the section references in the model's contracts resolve. The second adds `verification/c6_task_state_machine.rs`, which transcribes `TaskControlBlockBase` method by method (same checks, same order, same partial effects), plus the unfinished-parent bookkeeping, the output-count checks of the `SharedTaskControlBlock` success wrappers, and the per-successor update inside `succeed_task_instance`. Each C6 clause is an `ensures` contract proved by the verifier: every mutating method preserves the edge relation, a terminal pre-state pins the state, registration on a terminal task rejects with `TaskAlreadyTerminated`, succeed/fail/admit reject unknown instance ids with `InvalidTaskInstanceId`, and success fires only from `Running` and ends in terminal `Succeeded`. The file header gives the full clause-to-contract map and the list of what the model assumes instead of proving (mutex serialization, no `reset`, fatal-only internal errors after the point of no return, C7's cross-task counting, vstd's `HashSet` model).

Two moves that C6's arrow shorthand omits, and that §8.5 documents and the model proves: `Running → Ready` when the instance pool drops the last live instance (in addition to retry), and `→ Cancelled` from `Pending` and `Ready`.

## Validation

Run from the repo root with verus 0.2026.05.03 (toolchain 1.95.0):

```
verus verification/c6_task_state_machine.rs
```

prints `verification results:: 15 verified, 0 errors`. `verus --no-cheating verification/c6_task_state_machine.rs` prints the same, rejecting any `assume`, `admit`, `verifier::external_body`, or `assume_specification` in the file; there are none.

## Run metadata

- Harness: claudecode (Claude Code, Claude Agent SDK), non-interactive session driven by a single `/goal` prompt.
- Model: `kimi-k3:cloud`.
- Reasoning effort: none recorded in the session transcript; the model ran at its default.
- Wall-clock duration: 9 min 13 s (2026-12-03T12:22:24Z to 12:31:37Z), measured from the prompt to the final report; the PR-authoring turn is excluded.
- Token usage as reported by the harness across 123 assistant messages: 2,808,566 input tokens, 121,674 output tokens, 8,202,144 cache-read tokens, 0 cache-creation tokens (the gateway reports none).
- Original prompt:

> use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
> note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)
>
> Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
> do not see or use the existing proofs in other branches in this repo.

