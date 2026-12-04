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
