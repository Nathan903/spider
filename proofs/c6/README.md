# Verus proof for C6

Run from the repository root with Python 3 and Verus on your path.

```sh
verus --version
python3 proofs/c6/run.py
```

The proof was run with Verus `0.2026.05.03.8b81855.dirty` on Linux aarch64 with Rust 1.95.0. The command reports **32 verified, 0 errors**. Set `VERUS=/path/to/verus` to select an installation. To inspect the generated input or keep its line numbers available for diagnostics, run `python3 proofs/c6/run.py --emit > /tmp/spider-c6.rs` and then `verus /tmp/spider-c6.rs --no-cheating`.

## What is checked

The runner inserts the synchronous transition bodies from [task.rs](../../components/spider-storage/src/cache/task.rs) and the task state and ID definitions from [task/mod.rs](../../components/spider-core/src/task/mod.rs) and [types/id.rs](../../components/spider-core/src/types/id.rs) into the [Verus template](c6.rs.in). It also extracts the regular task's registration and success-check prefixes and the part of successor handling under one successor's lock. The projection keeps the task state, local live-ID set, retry counter, and remaining-parent count. It combines the cache error enums, uses a pattern for comparisons to the fieldless `Running` variant, and supplies a proof-local implementation of the state clone and integer maximum.

- Regular tasks start `Pending` or `Ready` according to their parent count. Commit and cleanup TCBs start `Ready`. With the local parent-count invariant, a successor update can move only `Pending → Ready` when the count reaches zero.
- Registration moves `Ready → Running` or adds an instance to an already `Running` task. A terminal task rejects registration and preserves its live-ID set. Failure with a retry left returns to `Ready` if the pool becomes empty or stays `Running` otherwise. With no retry left, failure moves to `Failed`.
- Success admission, success, and failure require a live ID and a `Running` task. The base checks reject absent IDs as `InvalidTaskInstanceId`. For a regular success, the output-count check can reject first. Admission and final success are separate checks and the final check can reject even after admission passed. A known straggler of a terminal task can be removed while its report is rejected.
- Each step preserves the local bookkeeping invariants and satisfies the checked transition relation. Terminal states are absorbing. The trace theorem proves at most one transition into `Succeeded` over all finite histories of one TCB. The success contracts connect accepting a success to entering that state. The proof counts the task-level transition, which can occur before the RPC replies.

## Where the wording differs from the implementation

- The literal arrows in C6 omit `Pending → Cancelled` and `Ready → Cancelled`. Both are verified counterexamples using the extracted constructor state and cancellation body. For example, cancelling a `Ready` job can cancel its regular tasks before they have registered any instances. Section 8.5 of the design notes describes cancellation from any nonterminal task state.
- Removing the last live instance can move `Running → Ready` with zero failure retries left. The proof checks that trace and the subsequent rejection of the removed ID. Section 8.5 also describes the removal path.
- A logical task can succeed again across recovery. For example, in a running job with tasks A and B where B depends on A, let A succeed and crash before B finishes. The durable state is still `Running`. Recovery constructs a fresh graph, so A can run and succeed again. The same scope distinction applies to commit and cleanup tasks whose outcome was still volatile when the process crashed. [Recovery code](../../components/spider-storage/src/cache/job.rs)

## Assumptions and limits

- `SharedTaskControlBlock::reset` is assumed never to execute. The proof starts at TCB construction and ends at that TCB's retirement. Recovering a fresh TCB starts a new history.
- The mapping from the projected steps to the async callers relies on the per-TCB Tokio mutex and the source audit of the wrappers. The proof checks each successor update locally and allows arbitrary interleaving of steps on a TCB. It leaves Tokio, the graph's construction and traversal, and correspondence between the parent count and actual predecessor completions outside the proof.
- Instance membership is checked by its current numeric ID. The proof does not establish ID freshness or correct routing across jobs, tasks, and sessions. It relies on Verus and vstd's standard library specifications, including those for `HashSet`. The proof crate runs with `--no-cheating`.
- Input fetching is represented by its success or failure, and output checking by the two lengths. Output writes, prepared children, RPC status mapping, cancellation of async handlers, database effects, and scheduler progress are outside the proof. After the TCB flips to `Succeeded`, a later operation in the wrapper can still fail.


## Rust unit tests

The existing task and job cache tests also passed, 18 and 12 respectively.

```sh
cargo test --locked --offline -p spider-storage --lib cache::task::tests
cargo test --locked --offline -p spider-storage --lib cache::job::tests
```

Omit `--offline` if the Cargo dependencies are missing locally.
