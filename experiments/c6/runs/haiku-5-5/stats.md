## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-haiku-5-5[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-haiku-5-5` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 39m 1s |
| Proof run API time | 14m 42s |
| Proof run API requests (main agent) | 49 |
| Subagents launched in proof run | none |
| PR step wall time | 8m 50s |
| Code changes in this PR | +554 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 102 | 204,210 | 175,749 | 10,263,116 | 471,639 | $0.04 |
| PR step | 44 | 113,111 | 96,297 | 8,763,410 | 126,715 | $0.02 |
| Total | 146 | 317,321 | 272,046 | 19,026,526 | 598,354 | $0.06 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
