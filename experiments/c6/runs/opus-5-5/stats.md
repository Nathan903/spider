## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-opus-5-5[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-opus-5-5` |
| Reasoning effort | `xhigh` |
| Proof run outcome | success (completed) |
| Proof run wall time | 15m 44s |
| Proof run API time | 14m 12s |
| Proof run API requests (main agent) | 63 |
| Subagents launched in proof run | none |
| PR step wall time | 3m 6s |
| Code changes in this PR | +1120 / −29 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 130 | 94,030 | 52,301 | 8,385,560 | 366,136 | $0.78 |
| PR step | 30 | 18,541 | 9,470 | 3,551,902 | 30,987 | $0.18 |
| Total | 160 | 112,571 | 61,771 | 11,937,462 | 397,123 | $0.96 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
