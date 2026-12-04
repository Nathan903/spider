## Summary

Adds a machine-checked Verus proof of invariant C6 from `notionsdoc.md` §7.2 over the task state machine in `components/spider-storage/src/cache/task.rs`. The PR adds `verification/c6_task_state_machine.rs` and `verification/README.md`; it changes no product code or behavior. `notionsdoc.md` itself is not included in this PR.

Reproduce with Verus 0.2026.05.03:

```sh
verus verification/c6_task_state_machine.rs --out-dir /tmp/c6-verus
verus --no-cheating verification/c6_task_state_machine.rs --out-dir /tmp/c6-verus
```

Both report `38 verified, 0 errors`. `--no-cheating` confirms the file contains no `assume`, `admit`, or `external_body`. A verification run takes about 1.2 s.

## What it proves

The proof transcribes the pure state machine: `TaskState` from `spider-core`, and `InstancePool`, `RetryCounter`, `TaskControlBlockBase`, `TaskControlBlock::create`, and the child-ready update inside `SharedTaskControlBlock::succeed_task_instance`. Every executable operation is proved to implement one spec transition relation, `step`, including its error kind and its effects on the instance pool and retry counter. The lemmas then prove over that relation, including over arbitrary operation sequences:

| C6 claim | Lemma |
| --- | --- |
| Every state change follows a planned edge | `lemma_step_allowed_edge`, `lemma_run_follows_edges` |
| Terminal states are final | `lemma_step_terminal_state` |
| A terminal task accepts no new instance | `lemma_terminal_rejects_registration` |
| A terminal task rejects reports from live instances | `lemma_terminal_rejects_report` |
| An unknown instance is rejected without a state change | `lemma_unknown_instance_rejected` |
| At most one succeed report is accepted per task | `lemma_succeed_outcome`, `lemma_no_success_from_terminal`, `lemma_at_most_one_success`, `lemma_run_c6` |
| A duplicate report from the succeeding instance is rejected | `lemma_duplicate_report_rejected` |
| A fresh task is well formed and every step preserves that | `lemma_initial_wf`, `lemma_step_preserves_wf`, `lemma_run_wf` |

## What remains assumed or unproved

- The proof is over a transcription, not the compiled crate. Verus cannot verify the tokio/async shell, so the model copies the pure functions check-for-check and assumes each TCB mutex serializes them. The wrapper's input fetch at registration, the output-count check, and output writes are not modeled; they either reject before a state change or run after the success transition.
- `SharedTaskControlBlock::reset` and the pool and retry-counter resets are excluded by assumption, as the task allowed.
- Payloads that do not affect the state machine are dropped: `TaskState::Failed(String)`, `InternalError::TaskGraphCorrupted(String)`, and `TaskControlBlockBase`'s `tdl_context` and `timeout_policy`.
- Lock fairness, the async wrapper, the job and tree state machines, and database behavior are outside C6. That no other code writes a task's state was checked by grep in `components/spider-storage/src`, not proved.

## C6 as written

The safety property holds. The edge list in C6's sentence is incomplete: the implementation also moves `Running -> Ready` when the instance pool removes the last instance of a dead execution manager, which is not a retry and does not consume the retry counter. C6 also does not name `Pending -> Cancelled` or `Ready -> Cancelled`, which a job cancel performs. Section 8.5 documents both, so C6 as written is abbreviated rather than the design being wrong. I did not change behavior to make the text true; `allowed_edge` includes the real edges and the README states the mismatch.

## Session stats

- Harness: Claude Code 2.1.332.
- Model: `deepseek-v4.1-flash:1017-cloud`.
- Reasoning effort: `max` (`output_config.effort = "max"` on every API request); adaptive thinking with display omitted, 32,000 max output tokens.
- Wall clock: about 11m 25s at PR creation, 2026-12-03T11:34:52Z to 11:46:16Z.
- Claude Code cost report: total duration 9m 39s (579 s), API 9m 3s (543 s), tools 37 s; estimated cost $10.18, flagged `hasUnknownModelCost`.
- Tokens from the same report: 348,727 input, 107,874 output, 11,477,376 cache read, 0 cache creation, 0 thinking, 0 web search.
- API calls: 98. Tool calls: 122 (Bash 99, Read 11, Edit 8, Write 2, Skill 2).
- Session lines changed: +1,048 / -11. This PR diff: +1,318 / -0 across the two new files.
- Verus verification: 38 verified, 0 errors in 1.24 s.

## Original prompt

```text
/goal use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `deepseek-v4.1-flash:1017-cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `deepseek-v4.1-flash:1017-cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 9m 39s |
| Proof run API time | 9m 3s |
| Proof run API requests (main agent) | 82 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 17s |
| Code changes in this PR | +1318 / −0 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 348,727 | 107,874 | 0 | 11,477,376 | 0 | $10.18 |
| PR step | 14,349 | 26,294 | 0 | 5,171,840 | 0 | $3.32 |
| Total | 363,076 | 134,168 | 0 | 16,649,216 | 0 | $13.49 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
