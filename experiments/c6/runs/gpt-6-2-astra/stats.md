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
