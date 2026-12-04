## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `deepseek-v4-pro:cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `deepseek-v4-pro:cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 28m 21s |
| Proof run API time | 23m 40s |
| Proof run API requests (main agent) | 131 |
| Subagents launched in proof run | none |
| PR step wall time | 1m 40s |
| Code changes in this PR | +1787 / −0 in 6 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 332,289 | 176,723 | 0 | 21,426,811 | 0 | $2.08 |
| PR step | 73,102 | 9,221 | 0 | 3,750,331 | 0 | $0.30 |
| Total | 405,391 | 185,944 | 0 | 25,177,142 | 0 | $2.38 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
