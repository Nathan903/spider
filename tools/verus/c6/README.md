# C6 task control block proof

The Verus proof checks the task state machine, instance registration, and report rejection for one task control block in one storage session. It lets storage maintainers check C6 against the current source without building or changing the service.

## Result

The C6 row in `notionsdoc.md` (§7.2) does not list every transition. §8.5 of the same design document describes the additional paths that the implementation takes:

- `Pending → Cancelled` and `Ready → Cancelled`: [job deactivation](../../../components/spider-storage/src/cache/job.rs#L760-L770) cancels nonterminal tasks even when the job was only `Ready`. [Task cancellation](../../../components/spider-storage/src/cache/task.rs#L1152-L1157) does not require `Running`.
- `Running → Ready` without a retry: [the instance pool](../../../components/spider-storage/src/task_instance_pool.rs#L471-L483) can remove the last instance of a dead execution manager. [Forced removal](../../../components/spider-storage/src/cache/task.rs#L1138-L1150) leaves the retry counter unchanged, even when it is zero.

The proof checks concrete traces for both cases. It also checks the following guarantees for the machine described in §8.5:

- A regular task starts `Pending` if it has parents, otherwise `Ready`. A commit or cleanup task starts `Ready`. Only the last unfinished-parent decrement can take a task from `Pending` to `Ready`.
- Registration requires `Ready` or `Running`, space in the instance pool, and, for a regular task, a successful input fetch. No registration succeeds in a terminal state.
- Success, failure, and success admission reject an ID that is not in the task's live set. The base report check returns `InvalidTaskInstanceId` for an absent ID. A regular success report can fail the output-count check first. A known ID in a terminal task is also rejected, but rejection can remove the ID from the live set.
- The terminal states are final, and at most one operation writes `Succeeded` in any finite history of the control block. A successful admission does not reserve success. A checked trace admits one instance, succeeds another, then rejects both a replay of the winner and the still-live straggler.

## Reproduce

Use Python 3 and put `verus` on `PATH`, with its matching Rust toolchain installed. The commands below were run with Verus `0.2026.05.03.8b81855.dirty` and Rust `1.95.0-aarch64-unknown-linux-gnu`. From the repository root:

```sh
python3 tools/verus/c6/verify.py
python3 tools/verus/c6/verify.py --no-cheating
```

Both commands report `35 verified, 0 errors`. The second command also rejects unchecked proof assumptions in this crate.

## Proof boundary

[The runner](verify.py) builds a temporary Verus crate from [the proof template](c6.rs) and the current working tree. It copies the synchronous state methods and selects the relevant constructor and async method fragments from [the task cache](../../../components/spider-storage/src/cache/task.rs). It supplies the input fetch result and output lengths as model inputs and checks one successor update at a time. The projection uses equivalents for the derived enum operations, error conversions, and integer `max`. The proof trusts that these substitutions represent the production code and uses the standard Verus contracts for Rust library operations such as `HashSet` and `String`.

The proof excludes `SharedTaskControlBlock::reset` and relies on the existing task locks to serialize the projected mutations of each control block. It does not verify Tokio, the async wrappers and their call sites end to end, or that the local unfinished-parent counter equals the number of unfinished predecessors in the graph. It checks the transition to `Succeeded`, not the completion of the RPC, output writes, downstream publication, or any guarantee across storage restarts. It does not prove that a task will succeed.
