## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | codex-cli 0.169.1, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `gpt-6.1-terra` |
| Model names in thread logs | `gpt-6.1-terra` |
| Reasoning effort | `max` (thread logs: max) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `complete` |
| Proof run wall time | 21m 1s |
| Goal time reported by Codex | 20m 42s |
| Proof run turns (main thread) | 1 |
| Subagent threads | none |
| PR step wall time | 3m 57s (1 turn) |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +801 / −0 in 4 files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
| Proof run | 12,015,652 | 11,868,672 | 56,178 | 26,918 |
| PR step | 3,861,937 | 3,843,840 | 9,806 | 4,949 |
| Total | 15,877,589 | 15,712,512 | 65,984 | 31,867 |

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in.
