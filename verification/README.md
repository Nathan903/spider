# C6 verification

A Verus model of the task state machine in spider-storage's task control blocks, proving invariant C6 of `notionsdoc.md` §7.2. For anyone auditing the job cache contract or changing `components/spider-storage/src/cache/task.rs`.

## Requirements

- `verus` on the `PATH`. Developed against verus 0.2026.05.03 (toolchain 1.95.0); earlier releases lack the `final(self)` mutable-reference syntax used in the contracts.

## Verify

```
verus verification/c6_task_state_machine.rs
```

Prints `verification results:: 15 verified, 0 errors` when every contract holds.

```
verus --no-cheating verification/c6_task_state_machine.rs
```

Prints the same result while additionally rejecting any `assume`, `admit`, `verifier::external_body`, or `assume_specification` in the file.

The header comment of `c6_task_state_machine.rs` lists which contract clause proves each clause of C6, and what the model assumes instead of proving.
