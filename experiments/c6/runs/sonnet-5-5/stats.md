## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `claude-sonnet-5-5[1m]` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `claude-sonnet-5-5` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 31m 21s |
| Proof run API time | 29m 46s |
| Proof run API requests (main agent) | 94 |
| Subagents launched in proof run | none |
| PR step wall time | 6m 58s |
| Code changes in this PR | +1527 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 192 | 263,077 | 185,350 | 25,343,353 | 671,867 | $0.99 |
| PR step | 26 | 57,401 | 43,428 | 6,314,170 | 77,516 | $0.20 |
| Total | 218 | 320,478 | 228,778 | 31,657,523 | 749,383 | $1.20 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
