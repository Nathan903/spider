## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-fable-5-2[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-fable-5-2` |
| Reasoning effort | `high` |
| Proof run outcome | success (completed) |
| Proof run wall time | 23m 0s |
| Proof run API time | 18m 53s |
| Proof run API requests (main agent) | 68 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 15s |
| Code changes in this PR | +1295 / −378 in 11 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 140 | 115,858 | 68,465 | 11,824,780 | 417,122 | $13.67 |
| PR step | 22 | 12,762 | 4,369 | 2,903,035 | 23,259 | $1.46 |
| Total | 162 | 128,620 | 72,834 | 14,727,815 | 440,381 | $15.14 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
