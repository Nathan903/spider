## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `kimi-k3:cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `kimi-k3:cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 8m 55s |
| Proof run API time | 8m 47s |
| Proof run API requests (main agent) | 57 |
| Subagents launched in proof run | none |
| PR step wall time | 1m 30s |
| Code changes in this PR | +2600 / −0 in 3 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 210,499 | 58,541 | 0 | 4,816,743 | 0 | $2.95 |
| PR step | 13,081 | 9,102 | 0 | 1,354,393 | 0 | $0.58 |
| Total | 223,580 | 67,643 | 0 | 6,171,136 | 0 | $3.54 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
