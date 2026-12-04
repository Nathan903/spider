## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | codex-cli 0.169.1, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `gpt-6.2-sol` |
| Model names in thread logs | `gpt-6.2-sol` |
| Reasoning effort | `max` (thread logs: max) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `complete` |
| Proof run wall time | 13m 13s |
| Goal time reported by Codex | 12m 53s |
| Proof run turns (main thread) | 1 |
| Subagent threads | none |
| PR step wall time | 2m 31s (1 turn) |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +777 / −0 in 3 files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
| Proof run | 3,301,810 | 3,169,664 | 34,442 | 17,121 |
| PR step | 1,870,528 | 1,860,096 | 6,272 | 2,715 |
| Total | 5,172,338 | 5,029,760 | 40,714 | 19,836 |

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in.
