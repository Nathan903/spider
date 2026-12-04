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
