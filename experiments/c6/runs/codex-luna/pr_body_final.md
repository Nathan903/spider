## Summary

- Add `proofs/c6.rs`, a standalone Verus sequential transition model for the per-task control block operations relevant to C6.
- Prove the initial-state invariant and preservation across registration, success admission/reporting, failure, timeout removal, cancellation, and parent completion.
- Prove terminal tasks reject new work, unknown-instance reports are rejected, and a succeeded task cannot succeed again.
- Include a Verus counterexample showing the literal transition chain in C6 omits cancellation from `Pending` and `Ready`; no production behavior is changed.

## Verification

Run from the repository root:

```sh
verus proofs/c6.rs --rlimit 30
```

Result with Verus 0.2026.05.03:

```text
verification results:: 10 verified, 0 errors
```

## Scope and caveats

This proves the Verus model, not the async Rust implementation directly. The correspondence to `TaskControlBlockBase` and `SharedTaskControlBlock` was reviewed manually; lock serialization and that correspondence remain assumptions. The model omits outputs, error payloads, job counters, and broader task-graph properties.

The model excludes `SharedTaskControlBlock::reset`, as allowed by the prompt. That method remains public in the Rust source and has no in-repository call sites; invoking it could reset a terminal task and violate the invariant.

C6's arrow chain is false if read as an exhaustive list of state-changing edges: task creation can start a parented task in `Pending`, and job deactivation cancels every nonterminal task, yielding `Pending → Cancelled` (or `Ready → Cancelled`). If C6 intends cancellation as an edge from every nonterminal state, the model includes and verifies that interpretation.

## Run metadata

- Harness: Codex
- Goal token usage: 124,575 tokens
- Goal elapsed time: 550 seconds (9 minutes 10 seconds)
- Verus run time: approximately 0.7 seconds
- Reasoning effort: not recorded in the run metadata

## Original prompt

> use Verus to prove C6 in  `## 7.2 Invariants C1-C15` in notionsdoc.md.
> note: you may assume the reset function never run (i.e. you can remove the SharedTaskControlBlock::reset)
>
> Run the proofs and report how to reproduce them, what they prove, and what remains assumed or unproved. If an invariant is false as written, explain why rather than changing behavior to make it true.
> do not see or use the existing proofs in other branches in this repo.



## Run stats (measured by the harness)

Recorded by the supervising session from the Codex thread logs (`~/.codex/sessions`) and the Codex goal store. Where other figures in this description differ, these are the measured ones.

| Field | Value |
|---|---|
| Harness | codex-cli 0.169.1, interactive TUI driven through tmux, `--dangerously-bypass-approvals-and-sandbox`, signed in with ChatGPT |
| Model | `gpt-6-luna` |
| Model names in thread logs | `gpt-6-luna` |
| Reasoning effort | `max` (thread logs: max) |
| Prompt delivery | pasted into the TUI, so `/goal` ran as Codex's goal command |
| Goal status at end of proof run | `complete` |
| Proof run wall time | 9m 42s |
| Goal time reported by Codex | 9m 10s |
| Proof run turns (main thread) | 1 |
| Subagent threads | none |
| PR step wall time | 1m 53s (1 turn) |
| Supervisor follow-up prompts | none |
| Code changes in this PR | +299 / −0 in 1 files |

| Step | Input (incl. cached) | Cached input | Output | Reasoning |
|---|---|---|---|---|
| Proof run | 2,102,596 | 2,004,608 | 30,225 | 22,262 |
| PR step | 1,185,834 | 1,172,096 | 5,350 | 3,352 |
| Total | 3,288,430 | 3,176,704 | 35,575 | 25,614 |

Reasoning tokens are part of the output count. Codex does not report a cost for ChatGPT sign-in.
