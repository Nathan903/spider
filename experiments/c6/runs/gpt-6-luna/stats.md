## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `gpt-6-luna` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `gpt-6-luna` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 15m 25s |
| Proof run API time | 15m 21s |
| Proof run API requests (main agent) | 30 |
| Subagents launched in proof run | none |
| PR step wall time | 9m 11s |
| Code changes in this PR | +342 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 248,283 | 47,396 | 39,290 | 2,327,296 | 0 | $3.59 |
| PR step | 40,400 | 27,024 | 22,467 | 3,527,168 | 0 | $2.64 |
| Total | 288,683 | 74,420 | 61,757 | 5,854,464 | 0 | $6.23 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
