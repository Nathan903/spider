# Description

Verus proves that one in-memory task control block accepts at most one success, assuming that `SharedTaskControlBlock::reset` never runs. The [history proof](https://github.com/Nathan903/spider/blob/4019821/verification/c6/c6.rs) counts successful transitions over an arbitrary finite sequence of operations: the count is one if the final state is `Succeeded` and zero otherwise. A terminal task rejects new registrations, and a report from an unknown instance cannot complete or fail the task. No production code changes.

The proof checks two qualifications to the arrows in C6: force-removing the last live instance takes `Running` to `Ready` even with zero retries, and cancellation can take `Pending` or `Ready` directly to `Cancelled`. The guarantee also ends when the control block is discarded. If storage restarts while a sibling task is unfinished, recovery can rebuild the graph and let the same logical task succeed again. The [proof notes](https://github.com/Nathan903/spider/blob/4019821/verification/c6/README.md) distinguish this source-level recovery argument from the verified transitions and document the extraction, constructor, and mutex assumptions.

## Proof-run statistics

Harness: `claudecode` (Claude Code 2.1.332). The main agent and both subagents recorded model `gpt-6.2-astra` and reasoning effort `high`. The original proof task took 11 min 9.1 s from `/goal` submission to the final answer. The subagents ran concurrently; their durations are included in that wall time. PR preparation is excluded.

| Agent | Wall time | Model responses | Uncached input tokens | Cache-read input tokens | Output tokens | Reasoning tokens within output |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Main | 11 min 9.1 s | 51 | 88,259 | 3,336,448 | 14,364 | 3,666 |
| Caller and recovery analysis | 4 min 8.3 s | 26 | 59,691 | 904,576 | 4,590 | 381 |
| Production method verification | 9 min 7.3 s | 45 | 63,347 | 2,271,232 | 10,280 | 1,797 |
| Total | | 122 | 211,297 | 6,512,256 | 29,234 | 5,844 |

Token counts come from the harness transcripts, counted once per model response ID. Total input plus output was 6,752,787 tokens including repeated cache reads. The harness recorded zero cache-write tokens. Reasoning tokens are already included in output.

## Original prompt

```text
/goal use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)

Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
do not see or use the existing proofs in other branches in this repo.
```

# Checklist

* [ ] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is not a breaking change.
* [x] The proof notes document reproduction, scope, and assumptions.

# Validation performed

* `python3 verification/c6/check.py` passed with `--no-cheating`: **24 verified, 0 errors** for the extracted methods and successor update; **6 verified, 0 errors** for the history proof and witnesses. The pre-push rerun took **1.50 s** wall time using Verus `0.2026.05.03.8b81855.dirty`, Rust `1.95.0`, and Z3 `4.12.5`.
* Removing the `Running` guard from force-removal in a temporary copy made Verus reject that method's postcondition. The committed source retains the guard.
* `rustfmt --edition 2024 --check verification/c6/c6.rs` and `git diff --cached --check` passed before commit. Repository lint (`task lint:fix-rust`) could not start because the `yscope-dev-utils` Taskfile was missing from the checkout.

[yscope-contrib-guidelines]: https://docs.yscope.com/dev-guide/contrib-guides-overview.html



## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `gpt-6.2-astra` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `gpt-6.2-astra` |
| Reasoning effort | `high` |
| Proof run outcome | success (completed) |
| Proof run wall time | 11m 19s |
| Proof run API time | 24m 20s |
| Proof run API requests (main agent) | 51 |
| Subagents launched in proof run | general-purpose × 1 |
| PR step wall time | 2m 29s |
| Code changes in this PR | +604 / −0 in 6 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 290,053 | 29,441 | 5,844 | 6,512,256 | 0 | $5.44 |
| PR step | 14,171 | 3,287 | 345 | 993,792 | 0 | $0.65 |
| Total | 304,224 | 32,728 | 6,189 | 7,506,048 | 0 | $6.09 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
