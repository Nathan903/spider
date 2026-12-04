## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | codex-cli 0.169.1, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `gpt-6.2-astra` |
| Model names in thread logs | `gpt-6.2-astra` |
| Reasoning effort | `high` (thread logs: high) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `complete` |
| Proof run wall time | 8m 36s |
| Goal time reported by Codex | 8m 22s |
| Proof run turns (main thread) | 1 |
| Subagent threads | none |
| PR step wall time | 1m 4s (1 turn) |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +756 / −0 in 3 files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
| Proof run | 1,463,260 | 1,394,560 | 19,060 | 5,643 |
| PR step | 818,464 | 812,416 | 2,091 | 157 |
| Total | 2,281,724 | 2,206,976 | 21,151 | 5,800 |

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in.
