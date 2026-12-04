## Run stats (measured by the harness)

Recorded by the supervising session from Claude Code's headless JSON output and the session transcript. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | Claude Code 2.1.332, headless (`claude -p`), permission prompts bypassed |
| Model | `glm-5.3-flash:cloud` (main agent, subagents, and background calls all routed to it) |
| Model names in usage | `glm-5.3-flash:cloud` |
| Reasoning effort | `max` |
| Proof run outcome | success (completed) |
| Proof run wall time | 8m 8s |
| Proof run API time | 7m 54s |
| Proof run API requests (main agent) | 78 |
| Subagents launched in proof run | none |
| PR step wall time | 1m 38s |
| Code changes in this PR | +1166 / −0 in 1 files |

| Step | Input | Output | Thinking | Cache read | Cache write | Est. cost |
|---|---|---|---|---|---|---|
| Proof run | 280,819 | 96,256 | 0 | 9,822,208 | 0 | $0.38 |
| PR step | 25,507 | 16,465 | 0 | 3,357,696 | 0 | $0.11 |
| Total | 306,326 | 112,721 | 0 | 13,179,904 | 0 | $0.50 |

Claude Code reports thinking tokens in a separate field; the output count may already include them. Cost is Claude Code's own estimate, not the gateway's bill. Claude Code prices model names it does not recognize at fallback rates.
