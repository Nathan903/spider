## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `deepseek-v4.1-flash:1017-cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `deepseek-v4.1-flash:1017-cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 25m 41s |
| Proof run API time | 13m 50s |
| Proof run API requests (main agent) | 201 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 7s |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +642 / −105 in 6 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 287,723 | 159,323 | 0 | 36,821,248 | 0 | $23.83 |
| PR step | 8,832 | 22,689 | 0 | 9,354,496 | 0 | $5.29 |
| Total | 296,555 | 182,012 | 0 | 46,175,744 | 0 | $29.12 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
