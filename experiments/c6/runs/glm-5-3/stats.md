## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `glm-5.3:cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `glm-5.3:cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 22m 28s |
| Proof run API time | 20m 52s |
| Proof run API requests (main agent) | 266 |
| Subagents launched in proof run | none |
| PR step wall time | 2m 19s |
| Code changes in this PR | +1286 / −0 in 2 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 491,548 | 171,174 | 0 | 52,031,488 | 0 | $74.29 |
| PR step | 35,551 | 19,537 | 0 | 6,220,800 | 0 | $8.84 |
| Total | 527,099 | 190,711 | 0 | 58,252,288 | 0 | $83.13 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
