## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `gpt-5.6-terra` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `gpt-5.6-terra` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 21m 10s |
| Proof run API time | 25m 26s |
| Proof run API requests (main agent) | 74 |
| Subagents launched in proof run | none |
| PR step wall time | 3m 53s |
| Code changes in this PR | +348 / −26 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 456,061 | 55,617 | 39,284 | 9,789,440 | 0 | $0.26 |
| PR step | 21,746 | 7,995 | 5,948 | 3,035,648 | 0 | $0.05 |
| Total | 477,807 | 63,612 | 45,232 | 12,825,088 | 0 | $0.31 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
