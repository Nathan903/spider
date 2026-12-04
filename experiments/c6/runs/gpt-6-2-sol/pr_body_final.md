# Description

Add a standalone Verus check that extracts the task state methods from the current storage source. With reset excluded, the proof shows that one control block can transition to `Succeeded` at most once, terminal tasks cannot register another instance, and the task control block rejects reports for unknown instance IDs.

C6's transition list is incomplete. [Task cancellation](https://github.com/Nathan903/spider/blob/38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1/components/spider-storage/src/cache/task.rs#L1152-L1157) can take `Pending` or `Ready` directly to `Cancelled`. [Forced removal](https://github.com/Nathan903/spider/blob/38a6fd81d50e87e227c26e516d23b4ce0ce3b5b1/components/spider-storage/src/cache/task.rs#L1138-L1150) can take `Running` back to `Ready` by removing the last live instance with no retries left. Verus checks both cases. Production code is unchanged.

The [proof notes](https://github.com/Nathan903/spider/blob/d7949da993c07554436a0c3d59daf29d7a5d6ec4/tools/verus/c6/README.md) document the source projection, the task mutex and standard-library assumptions, and what remains unproved. The check covers one control block, not the async service end to end or behavior across restarts.

# Checklist

* [ ] The PR satisfies the [contribution guidelines][yscope-contrib-guidelines].
* [x] This is a breaking change and that has been indicated in the PR title, OR this isn't a breaking change.
* [x] Necessary docs have been updated, OR no docs need to be updated.

# Validation performed

- `python3 tools/verus/c6/verify.py`: 35 verified, 0 errors.
- `python3 tools/verus/c6/verify.py --no-cheating`: 35 verified, 0 errors.
- `task lint:fix-rust`: could not start because the checkout lacks the `yscope-dev-utils` Taskfile.

# Proof run statistics

The statistics cover the original proof turn, including its read-only caller-trace subagent, and exclude the work to open this PR.

| Metric | Recorded value |
| --- | --- |
| Harness | Claude Code 2.1.332 (VS Code) |
| Model reported by the harness | `gpt-6.2-sol` |
| Reasoning effort | `max` (adaptive thinking) |
| Wall time | 19 min 7.588 s |
| Cumulative API time | 32 min 51.541 s (32 min 51.473 s excluding retries) |
| Cumulative tool time | 6 min 3.469 s |
| Caller-trace subagent wall time | 13 min 55.278 s, overlapping the primary run |

| Scope | Uncached input tokens | Cache-read input tokens | Cache creation tokens | Output tokens | Reasoning tokens included in output |
| --- | ---: | ---: | ---: | ---: | ---: |
| Claude Code aggregate | 376,388 | 6,946,560 | 0 | 68,832 | 37,488 |
| Primary responses (68 unique response IDs) | 128,518 | 6,207,488 | 0 | 38,391 | 19,845 |
| Caller-trace responses (9 unique response IDs) | 75,769 | 281,600 | 0 | 16,682 | 12,255 |

The response rows count distinct IDs in the transcripts. They do not sum to the harness aggregate.

# Original prompt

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
| Model | `gpt-6.2-sol` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `gpt-6.2-sol` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 19m 7s |
| Proof run API time | 32m 52s |
| Proof run API requests (main agent) | 68 |
| Subagents launched in proof run | claude × 1 |
| PR step wall time | 4m 52s |
| Code changes in this PR | +778 / −0 in 3 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 376,388 | 68,832 | 37,488 | 6,946,560 | 0 | $7.08 |
| PR step | 16,314 | 10,537 | 6,203 | 1,794,816 | 0 | $1.24 |
| Total | 392,702 | 79,369 | 43,691 | 8,741,376 | 0 | $8.32 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
