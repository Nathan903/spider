# Regular-task counter invariants

Start with the four public theorem statements at the top of
[spider-accounting/src/lib.rs](../components/spider-accounting/src/lib.rs).

| Theorem | Guarantee for one initialized regular-task graph |
| --- | --- |
| `counters_match_in_flight` | Each stored count includes its tasks still awaiting success and its successful tasks whose decrement is outstanding. For a child, only its direct parents contribute. |
| `counters_match_when_drained` | Once all accepted reports finish their updates, the job count equals the number of regular tasks that have yet to succeed. Each parent count equals the number of predecessors that have yet to succeed. |
| `unique_zero_reporter` | Every finite prefix has at most one zero observer. A nonempty graph whose regular tasks all succeed and finish their updates has exactly one. An empty graph starts at zero. |
| `unique_parent_zero_reporter` | For each child with at least one parent, exactly one parent notification brings its unfinished-parent count from one to zero once every parent notification arrives. A child with no parents starts at zero and has no such reporter. |

## Run it

From the repository root, using Verus `0.2026.05.03.8b81855`:

```sh
verus components/spider-accounting/src/lib.rs --crate-type lib --no-cheating --out-dir /tmp
cargo test --locked -p spider-accounting -p spider-storage --lib --all-features
```

Cargo compiles the same Rust counter methods for storage with the proof fields erased.
Verus checks those methods with their specifications and the trace theorems in one invocation.

## From a success report to its counter updates

1. Graph construction assigns one non-cloneable completion token to the TCB with the matching task index. Each child initializes its pending set from its declared parent IDs. Its numeric count is the length of that set. [Cache task graph](../components/spider-storage/src/cache/task.rs)
2. The cache holds the task lock and accepts success only from a valid running instance. After recording success, it passes that task's token and ordered child slice to `SuccessReport`. Peeking at the next child can precede an await. The cursor advances only when `notify` removes the reporting parent's identity under that child's lock. An unknown or repeated parent consumes no credit. [Report traversal](../components/spider-accounting/src/children.rs) · [Parent count](../components/spider-accounting/src/parents.rs)
3. Only an exhausted report can yield `PropagatedSuccess`. Its consuming `complete` method performs the job decrement. The atomic invariant equates the machine count with the size of a ghost map of task IDs. The same atomic step removes the token's ID and records it as the unique zero observer if the old value was one. The receipt's executable field is the new count. Its proof fields describe that particular atomic operation. [Storage call](../components/spider-storage/src/cache/job.rs) · [Atomic proof](../components/spider-accounting/src/completion_counter.rs)
4. Both executable decrements establish the shared `applied` contract. Given agreement before a debit, `debit_refines_protocol` proves agreement on the affected set and count afterwards. Induction over the allowed report events gives the four public theorems. [Protocol and induction](../components/spider-accounting/src/protocol.rs)

## Scope

The trace starts with a finite, well-formed graph. The correspondence at the async boundary rests on the caller accepting the correct instance under its task lock, supplying that task's children in order, and passing the parent counter from the child it just locked. The graph builder, Tokio, output handling, and database recovery run outside the Verus crate. The storage tests exercise the real handler while a child lock is held and when multiple reports race to finish a job.

A dropped report may leave updates outstanding. Draining is a condition, not a progress guarantee.
Uniqueness is per counter lifetime. A restart can build a new graph and counter for a still-running persisted job. The old individual TCB reset could reopen a succeeded task without restoring the job or its children. That unused API has been removed. Recovery builds a fresh graph.

The job implementation adapts the linear-token counter from [PR #5](https://github.com/Nathan903/spider/pull/5). It uses vstd's sequentially consistent atomic and adds a verified history of zero observations. Parent identities are retained in a B-tree, which uses space proportional to outstanding parents and logarithmic work per notification.
