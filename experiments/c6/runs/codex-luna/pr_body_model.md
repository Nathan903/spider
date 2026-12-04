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

