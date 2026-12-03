# C6 task-state verification

The C6 row in §7.2 of `notionsdoc.md` lists `Pending → Ready → Running`, followed
by `Succeeded`, `Failed`, or `Cancelled`, and allows `Running → Ready` on a retry.
That list is incomplete if read as exhaustive. A job can be cancelled before
it starts. Applying that cancellation visits every regular task and cancels
each non-terminal task. A task with a parent can go straight from `Pending` to
`Cancelled`, and a task with no parents can go straight from `Ready` to
`Cancelled`. Verus checks both constructor-to-cancellation counterexamples.
See [job cancellation apply](../../src/cache/job.rs) and the
[task cancellation methods](../../src/cache/task.rs).

Verus also checks that removing the last live instance of a running task
returns it to `Ready` even with zero failure retries left. Section 8.5 covers
both early cancellation and requeue after losing an instance.

## Reproduce

Run both commands from the repository root with Python 3.9 or later and Verus
on `PATH`.

```sh
python3 components/spider-storage/verification/c6/verify.py
cargo test --locked -p spider-storage --lib --features test-hooks
```

The first command generates a standalone proof input from this checkout and runs
Verus with `--no-cheating`. Use `--emit /tmp/spider-c6.rs` to keep a copy of the
generated input, or `--verus /path/to/verus` to select the executable. The proof
run reported **34 verified, 0 errors** with Verus
`0.2026.05.03.8b81855.dirty` and its Rust 1.95.0 toolchain. The storage unit test
run reported **271 passed, 0 failed, 5 ignored**. The ignored tests require
MariaDB.

## What the proof checks

The generator uses the actual synchronous method bodies for the common
`TaskControlBlockBase`, its instance pool and retry counter, and
`TaskState::is_terminal`. It also takes the initialization and state-changing
parts of the regular-task and termination-task paths from the production source.

- Regular tasks start `Pending` with unfinished parents or `Ready` with none.
  Commit and cleanup tasks start `Ready`. The last parent-completion
  notification changes a non-terminal successor from `Pending` to `Ready`.
- Registration moves `Ready` to `Running` or keeps it `Running`. A terminal
  task rejects registration, with its state and live-instance set intact.
- Success and failure require a running task and an instance ID in its live
  set. An unknown ID is rejected. The regular success paths check the output
  count first, so an output-count error can precede the unknown-ID error.
- The success commit moves `Running` to `Succeeded`. Admission to prepare a
  regular report is only a check. It can succeed without a state change, and
  the state-changing call checks the instance again. A late report can remove
  a still-live ID from a terminal task while returning an error.
- A failure with a retry available decrements the retry counter and moves the
  task to `Ready` only if the live set is empty after removal. Otherwise it stays
  `Running`. A failure without a retry moves the task to `Failed`. Forced
  removal of the last live instance can also lead to `Ready`, leaving the retry
  counter intact.
- Cancellation can move any non-terminal state to `Cancelled`. The transition
  contracts and the trace proof make all three terminal states final. Every
  history of those operations therefore has at most one `Running → Succeeded`
  transition per TCB.

## Assumptions and scope

- `SharedTaskControlBlock::reset` is assumed never to run. It can reopen a
  succeeded task. The proof covers one in-memory TCB lifetime.
- The proof uses the production task mutex as the serialization boundary.
  Regular registration is checked with an arbitrary result for the read-only
  input fetch, and parent completion is checked for one successor under that
  successor's lock. The projection relies on the reviewed async call sites
  and on all writes to the verified fields going through the covered paths.
  Tokio, lock acquisition, and the graph traversal are outside Verus.
- The harness uses Verus's standard specifications for Rust library operations
  such as `HashSet` and `String`. The projected error conversions, derived
  state comparison and clone, and numeric `max` use equivalent local
  implementations.
- The count proof concerns the local unfinished-parent counter and this
  operation's notification. Agreement with the whole dependency graph is
  outside C6. Output writes, fatal shutdown, RPC replies, scheduling,
  ID allocation, persistence, and crash recovery are also outside this proof.
  A task can reach `Succeeded` before output writing or later RPC work returns
  an error. The proof counts the TCB's state transition.
