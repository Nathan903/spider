| Status | Proposed design |
| --- | --- |
| Component | `components/spider-storage` (the Huntsman storage service) |
| Companion documents | Migration and PR plan: how the single-job storage service reaches this design. Existing issues: the storage defects #513-#523 that this design fixes. Appendix: Benchmark evidence: every measurement cited here by its evidence ID. |

This document specifies the target system only, as a design: its concepts, behaviour, rules, invariants, data model and interfaces. It names concepts, not code; the module map, the code-level names, the implementation sketches and the lock sequences per operation are in Migration and PR plan, §6. Measured numbers cite an evidence ID (DR-, P- or O-) defined in Appendix: Benchmark evidence. Open questions Q1-Q13 and their current defaults are in §13.1.

---

# 1. Overview

## 1.1 Job trees

A running task can create child jobs through the TDL API `create_child_job`. The task hands the serialized child task graphs and inputs to storage with its success report. Jobs therefore form trees:

- **Every submission creates a tree.** A user submits a root. The root and every job created below it form one job tree. A job whose tasks create no children is a tree of one node, and it takes exactly the same path as any other tree.
- **Single root.** The root is the only job a user submits, and the only job that the external job RPCs accept (§2.8).
- **Single parent.** Every non-root job has exactly one parent and inherits the parent's resource group.
- **Deterministic child creation.** A task must create the same children when it re-executes, just as it must produce the same outputs. Recovery relies on this (§9.1).

Consistency, success, failure, cancellation, cleanup and recovery are all defined per tree. Chapter 2 defines what a tree does; chapters 3 to 9 define how storage does it.

## 1.2 The design in one paragraph

Every tree has **one writer**: a long-running **committer** task that lives from the tree's creation until the tree is quiescent. Every job-level event of the tree (a root start or cancel, a job's last regular task finishing, a commit or cleanup task finishing, a terminal task failure) is submitted to that committer through the tree's **tree control block**. The committer works in rounds called **tree state transactions**. Each round takes the events that have arrived, lets a **pure planner** turn them into ordered DB operations against an overlay of the tree, writes those operations as **one fenced DB transaction** with exact from-state guards, applies the result to the cached jobs deepest first and root last, replies to every event, and publishes the follow-up work into the unbounded **inbound queue**. Task-level work that does not end a job (task progress, retries, instance creation) stays on the job's control blocks and never becomes an event.

Properties that follow:

- **Every multi-job change is one DB transaction.** A registration, a success cascade of any depth, a failure with its tree abort and a root cancel each commit atomically. No half-propagated state is ever durable, so a restart only rebuilds the cache; a repair pass at startup is a safety net (§9.4).
- **"The last child has finished" is an in-memory decision.** The planner decrements the parent's counter of active children. It needs no DB read, no parent row lock, no probe of sibling states and no row lock order across jobs.
- **A superseded storage process cannot commit.** A one-row session fence rejects its writes (§9.2).
- **No caller is stranded.** Handler bodies run in spawned tasks, so a dropped RPC cannot interrupt a half-done change. A fatal error wakes every waiter and exits the process non-zero within a deadline (§9.6, §9.7).
- **The schema grows by one job state, two columns, one index and one table**, and the DB layer by one write method (chapter 10).

**Serialization makes the committer correct; grouping makes it fast.** One committer plans the events of its tree one after another, so every event is planned against a settled tree, and a race between two job-level changes of a tree is settled by planning order (§5.2). Writing one event per DB transaction would cap a tree at about 1,000 completions/s; planning the events that arrived during the previous round together lifts one tree to the rate of independent plain jobs with group commit (DR-A3, §11.4). Task-level races are settled by the job and task locks (chapter 8), and different trees never contend: each has its own committer.

## 1.3 Goals and non-goals

Goals, in priority order:

1. **Simplicity.** One mechanism for every multi-job change, testable as a pure function.
2. **Performance of parent-child transitions**, guided by measurement: no regression for plain jobs, per-tree throughput at the level of independent plain jobs with group commit, and propagation cost that is flat in tree depth.
3. **Surviving a storage session restart**: a process crash or restart, a session bump and a cache rebuild, including a crash at any point of a multi-job change and a superseded process that keeps running.

Non-goals:

- Priority policy, such as bounding a child's priority by its parent's.
- Eager child outputs. A parent's commit task sees only the parent's own outputs; a later lazy fetch stays possible (§13.2).
- Scheduler fairness between trees or resource groups.
- The TDL API shape, beyond the name `create_child_job`.
- Subtree or sibling cancellation (§13.2).

## 1.4 Architecture

```mermaid
flowchart TB
    C["Caller: a client (job RPCs) or an EM (instance registration, task reports)"]
    G["gRPC handler"]
    B["Handler body, a spawned task"]
    J["Job and task control blocks:<br>task-level work under the job's read lock"]
    T["Tree control block: cancels and failures on the fast-forward channel,<br>every other event on the regular channel"]
    CM["Committer of the tree"]
    P["Planner: pure"]
    D[("MariaDB:<br>one fenced DB transaction per round")]
    A["Apply step: one job write lock at a time"]
    L["Inbound queue: task, commit and cleanup lanes, unbounded"]
    SCH["Scheduler"]
    C --> G --> B --> J
    J -- "job-level transition: an event" --> T
    T --> CM
    CM --> P
    CM --> D
    CM --> A
    CM -- "reply through a oneshot" --> B
    CM -- "publish ready work: a send that never waits" --> L
    J -- "task-level ready work" --> L
    L -- "polled" --> SCH
    SCH -- "assignments" --> C
```

A request meets these pieces in order:

1. **The gRPC handler** unpacks the request and maps errors to a gRPC status.
2. **The handler body.** Every handler body that mutates the cache or the DB runs as a spawned task; the RPC only awaits its result (§6.3).
3. **The job and task control blocks.** Task-level work runs here, under the job's read lock and the task's lock (§6.2).
4. **The tree control block.** When the body detects a job-level transition, it submits an event to the job's tree through this block, with a send that never waits (§4.2).
5. **The committer.** One long-running task per tree, the tree's only writer (§4.3). Each round collects its inputs, plans, writes, applies, replies and publishes (§5.1).
6. **The planner.** A pure function from a round's events to ordered DB operations (§5.3).
7. **The DB write.** The plan is written in one fenced DB transaction (§5.6).
8. **The inbound queue.** Three unbounded lanes that the scheduler polls (§6.4).

Where to find the answers to the three questions this design must answer:

| Question | Short answer | Read |
| --- | --- | --- |
| **Cancellation:** how are many jobs' states updated, from the cache to the DB? | The root's `CancelRoot` is planned first in the tree's next round. The planner takes every abortable job from memory, one fenced DB transaction deactivates the tree, the cache is applied deepest first and root last, and the client is answered after the apply. | §2.5, §3.5, §5.2 |
| **Completion propagation:** how does a child's completion reach its ancestors? | The planner decrements the parent's in-memory counter. The event that takes it to 0 unblocks the parent in the same DB transaction, recursively. A failure fails the ancestor chain and aborts every other abortable job, also in one DB transaction. | §2.3, §2.4, §3.4, §3.5 |
| **Failure recovery:** what happens on a crash or restart? | Every durable state is consistent, because every multi-job change commits in one DB transaction. A restart fences the old process, reloads the rows, rebuilds each tree and runs a repair pass as a safety net. | chapter 9 |

## 1.5 Glossary

| Term | Meaning |
| --- | --- |
| Job tree, tree | A root job and every job whose `root_id` is that root. |
| Root | The user-submitted job of a tree. Its `parent_id` and `root_id` are both NULL. |
| Child set | Every child that one parent's tasks prepared. They are inserted together, in one DB transaction, by the parent's registration (§5.5). |
| Registration | The event that inserts one child set: a `RegularTasksDone` of a parent whose tasks prepared children. It moves the parent `Running → BlockingOnChildren`. |
| Prepared child | A validated child request with its prebuilt task graph, stored in the TCB of the task that created it until the parent registers its child set. |
| JCB | Job control block: the cached state of one job (its state, task graph and counters), behind a read-write lock. |
| TCB | Task control block: the cached state of one task (its state, live instances, retry counter and, for a regular task, its inputs, outputs and successors), behind a mutex. A commit or cleanup task has its own, smaller TCB. |
| Tree control block | The root id and the senders of the tree's two event channels. Every JCB of the tree holds a clone. |
| Fast-forward channel, regular channel | The tree's two unbounded event channels. `CancelRoot` and `TerminalFailure` travel on the fast-forward channel, every other event on the regular channel (§4.2). |
| Event | A job-level fact for a tree's committer: `Start`, `RegularTasksDone`, `CommitDone`, `CleanupDone`, `TerminalFailure` or `CancelRoot`. Every event comes from exactly one RPC, whose body waits for the reply. |
| Committer | The long-running per-tree task that receives the tree's events and runs its tree state transactions. Exactly one runs per live tree. |
| Tree structure | The states, parent links, depths, commit and cleanup flags and per-parent counters of a tree's non-terminal jobs. The committer owns it. |
| Tree state transaction, round | One round of the committer: the events taken together, planned into one plan, written as **exactly one DB transaction** (none when the plan is empty), then applied, replied to and published. "Round" is its informal synonym. |
| Planner, plan | The planner is the pure function that turns a round's events into a plan: ordered DB operations plus the counter changes, the apply order, the publications, the newly terminal jobs and one outcome per event. |
| Overlay | The tree as the planner reads it: the tree structure with the plan so far applied. Each event is planned against it; it is discarded after planning. |
| Apply step | The part of a round, after COMMIT, that sets each changed job's cached state under that job's write lock, deepest first and root last (§5.1). |
| Untracked | The answer to an event whose job the tree no longer tracks: its committer has exited, or the job became terminal earlier. The handler turns it into the stale error for the job's terminal state (§3.7). |
| Stale | The outcome of an event or a request that lost a race. Nothing is written for it, and the caller gets FAILED_PRECONDITION. |
| State check | The check of a job's cached state that a request runs under the job's lock before it proceeds, for example "the job is `Running`". A failed check is stale or internal (§8.4). |
| Task-level step | The part of a task report that runs under the job's read lock: the task's own state change, its successors' updates and the decrement of the job's counter of unfinished tasks (§6.2). |
| Instance pool | The task-instance pool: it tracks registered task instances for timeouts and dead EMs, and re-enqueues their tasks (§6.2). |
| Inbound queue, lane | The queue of ready work that the scheduler polls, with three unbounded lanes: task, commit and cleanup. An entry is a publication: a hint that may be duplicated or stale. |
| Session, fence | The storage session id is bumped by every storage process at startup. The fence is the single `storage_fence` row; every write to `jobs` checks under a shared lock that it holds this process's session id. |
| Poison guard | The guard that owns a committer's event receivers and makes every abnormal exit of the committer fatal for the service (§9.6). |
| Zombie | A superseded storage process that is still running. |
| Point of no return, point-of-no-return guard | The first cache or DB mutation of a handler body. The guard armed there makes any later failure of the body fatal (§6.3). |
| Skipped `CommitReady` job | A non-root `CommitReady` job that a cancel or a failure abort leaves alone so that its commit can finish (§2.6). |
| Quiescent tree | A tree with no non-terminal job (§2.7). |
| At rest | A tree is at rest while no tree state transaction of it is in flight. |
| EM | Execution manager. It registers task instances and reports their outcomes to storage. |
| Exact guard | A `WHERE state = <planned from-state>` condition on an UPDATE, with a matched-row check. |

---

# 2. Tree model

This chapter defines what a tree does, independently of how storage implements it.

## 2.1 Jobs and trees

- **A root** is inserted by `RegisterJob` in `Ready`. Its `parent_id` and `root_id` are NULL.
- **A child** is inserted by its parent's registration, directly in `Running`, with `parent_id` and `root_id` set. It needs no `StartJob`. Both columns are immutable.
- **Ids are topological.** A parent's id is smaller than each of its children's ids (AUTO_INCREMENT, and a child is inserted after its parent exists), so ascending id order is a topological order of the tree.
- **Depth.** A root has depth 0, a child its parent's depth plus 1, at most the maximum depth of 8 (§11.1).
- **A child set is frozen at registration.** A job gains children only when its last regular task finishes, all at once (§5.5). After that it is no longer `Running`, so it can never add another child.

## 2.2 Job states

| Class | States | Meaning |
| --- | --- | --- |
| Active | `Ready`, `Running`, `BlockingOnChildren`, `CommitReady` | The job can still succeed. A parent's counter counts its active children. |
| Abortable | `Ready`, `Running`, `BlockingOnChildren` | The states that a cancel or a failure abort interrupts. A non-root `CommitReady` job is deliberately not abortable (§2.6). |
| Inactive | `CleanupReady`, `Succeeded`, `Failed`, `Cancelled` | `CleanupReady` is non-terminal: the job waits for its cleanup task. |
| Terminal | `Succeeded`, `Failed`, `Cancelled` | Final. Never loaded at recovery. |

Only a root can be `Ready`. `BlockingOnChildren` means that the job's regular tasks are done, its outputs are stored, and it waits for its children.

```mermaid
stateDiagram-v2
    [*] --> Ready: RegisterJob (root only)
    [*] --> Running: inserted by the parent's registration (child only)
    Ready --> Running: StartJob
    Ready --> Cancelled: root cancel
    Running --> BlockingOnChildren: last regular task done, child set registered
    Running --> CommitReady: last regular task done, no children, commit task defined
    Running --> Succeeded: last regular task done, no children, no commit task
    Running --> Failed: terminal task failure
    Running --> CleanupReady: cancel or abort, cleanup task defined
    Running --> Cancelled: cancel or abort, no cleanup task
    BlockingOnChildren --> CommitReady: every child succeeded, commit task defined
    BlockingOnChildren --> Succeeded: every child succeeded, no commit task
    BlockingOnChildren --> Failed: a descendant failed
    BlockingOnChildren --> CleanupReady: cancel or abort, cleanup task defined
    BlockingOnChildren --> Cancelled: cancel or abort, no cleanup task
    CommitReady --> Succeeded: commit task succeeded
    CommitReady --> Failed: commit task failed
    CommitReady --> CleanupReady: root cancel, cleanup task defined
    CommitReady --> Cancelled: root cancel, no cleanup task
    CleanupReady --> Cancelled: cleanup task succeeded
    CleanupReady --> Failed: cleanup task failed
    Succeeded --> [*]
    Failed --> [*]
    Cancelled --> [*]
```

Notes on the diagram:

- "Abort" is the deactivation of the rest of a tree after a failure (§2.4).
- `CommitReady → CleanupReady` and `CommitReady → Cancelled` apply only to a root. A cancel or an abort skips a non-root `CommitReady` job (§2.6).
- The repair pass at startup uses the same edges (§9.4).

The diagram is the complete transition table: every edge it does not draw is invalid. `BlockingOnChildren` is the last value of the job-state enumeration, in the code and in the DB's ENUM.

- `Ready → CleanupReady` is invalid. Cancelling a `Ready` root always targets `Cancelled`, because no task has run, even when the root defines a cleanup task.
- `BlockingOnChildren` is non-terminal.

## 2.3 Success is earned bottom-up

- **A job with children succeeds only after every child has succeeded.** When the last active child of a `BlockingOnChildren` job succeeds, the job moves to `CommitReady` if it defines a commit task, else to `Succeeded`.
- **Success climbs.** A job that becomes `Succeeded` may in turn be the last active child of its parent, and so on. The whole climb is one atomic change, however many ancestors it completes.
- **Where a climb stops.** At the first ancestor that still has other active children, or at an ancestor with a commit task, which becomes `CommitReady`. When that commit task succeeds, the climb continues from there.
- **Exactly one completion is last.** Of several siblings that finish concurrently, exactly one completes the parent.
- **The parent's commit task sees only the parent's own outputs**, which were stored when it registered its children.

## 2.4 Failure aborts the tree

A task failure with no retry left fails its job: the job moves from its lane's state (`Running`, `CommitReady` or `CleanupReady`) to `Failed`. Then:

- **The ancestor chain fails.** If the failed job's parent is `BlockingOnChildren` and the failure is not a cleanup failure, every ancestor fails too, the root included. Each ancestor's error names the failing job (`descendant job j failed: …`), so `GetJobError` on the root names the failing leaf.
- **The rest of the tree is aborted.** Every other abortable job moves to `CleanupReady` if it defines a cleanup task, else to `Cancelled`. Its work is useless once the root has failed, and its cleanup still releases external resources.
- **Failed jobs run no cleanup; aborted jobs run theirs** (Q8).
- **Skipped jobs finish.** A non-root `CommitReady` job is not aborted (§2.6).
- **No propagation** from a cleanup failure (only that job fails), from a root (nothing is above it), or from a skipped job's commit failure (its parent is already inactive).

The failure, the failed chain and the abort are one atomic change.

## 2.5 Cancel deactivates the tree

- **Only the root can be cancelled.** `CancelJob` on a non-root is INVALID_ARGUMENT.
- **Every abortable job is deactivated**, the root included. Each job's target is: `Cancelled` for a `Ready` job; otherwise `CleanupReady` if it defines a cleanup task, else `Cancelled`.
- **A `CommitReady` root** moves to `CleanupReady`, or straight to `Cancelled` without a cleanup task. Its children have all succeeded already.
- **A root that is already `CleanupReady` or terminal** cannot be cancelled again: the cancel is stale (`JobCancellationAlreadyRequested`, `JobAlreadyCancelled` or `JobAlreadyTerminated`).
- **A cancel takes effect over a pending failure.** When a cancel and a failure of the same tree are pending at once, the tree is deactivated as by the cancel alone, and the failure report is answered stale (§5.2 gives the reasons).

The deactivation of the whole tree is one atomic change, and `CancelJob` returns the root's new state, `CleanupReady` or `Cancelled`.

## 2.6 Commit, cleanup and jobs mid-commit

- **Commit tasks.** A `CommitReady` job's commit task finishes it: success makes it `Succeeded` and continues the climb; a failure with no retry left makes it `Failed` and, under a `BlockingOnChildren` parent, fails the chain and aborts the tree (§2.4).
- **Cleanup tasks run per job, independently.** A `CleanupReady` job's cleanup success makes it `Cancelled`; its failure makes it `Failed`. Neither propagates.
- **Jobs mid-commit are not aborted** (Q2). A non-root `CommitReady` job has finished its regular work, and all of its children have succeeded. Its commit task may already be writing to an external system, such as the CLP metadata DB. Aborting it would start its cleanup concurrently with a commit that the executor is still running, because executors are not preempted. So a cancel and a failure abort both skip non-root `CommitReady` jobs. They finish to `Succeeded` or `Failed`, their parent is already inactive, so their outcome does not propagate, and the tree becomes quiescent after them.
- **Root cleanup is not ordered after its descendants' cleanups** (Q4). An aborted or cancelled root's cleanup task is published with the deactivation, alongside its descendants' cleanups.
- **The root does not wait for its descendants** (Q1). Its visible state is its own: `CleanupReady` while its own cleanup runs, then `Cancelled` or `Failed`.
- **Commit and cleanup tasks must be idempotent.** A crash before their outcome is written re-runs them (§9.1).

## 2.7 Quiescence

A tree is **quiescent** when its root row and every row with `root_id` equal to the root are terminal. Quiescence has no state of its own; it is derived.

- **A terminal root does not imply a quiescent tree** (Q1): descendants' cleanups and skipped commits may still run after the root became terminal.
- **A quiescent tree stays quiescent.** Only a `Running` parent can add jobs.
- **In the DB**, quiescence is `NOT EXISTS (SELECT 1 FROM jobs WHERE root_id = R AND state NOT IN ('Succeeded','Failed','Cancelled'))` together with a terminal root row, served by a state-free `job_root(root_id)` index that the first consumer of the predicate adds (§13.2).
- **In the cache**, a quiescent tree has no non-terminal job left, and storage releases the tree's runtime state (§4.3).

## 2.8 What a client sees

- **Root-only external RPCs.** `StartJob`, `CancelJob`, `GetJobState`, `GetJobOutputs` and `GetJobError` reject a non-root id with INVALID_ARGUMENT (Q7). Child ids are never returned to clients.
- **A root can be `BlockingOnChildren`** (`BLOCKING_ON_CHILDREN` in the proto) while its children run. A client that submits jobs whose tasks create children must understand that value.
- **An acknowledged change is durable for the whole tree and visible in the cache.** Every reply is sent after the change has committed and has been applied to the cache, never earlier.
- **Reads never see a half-applied change upward.** A change is applied to the cache deepest first and root last, so a reader that sees a job's new state also sees the new state of every deeper job that the same change touched (§8.2).
- **`GetJobOutputs`** on a cached root that has not succeeded is FAILED_PRECONDITION. **`GetJobError`** on a failed root names the failing descendant.
- **A terminal root that has left the cache** is answered from the DB.
- **During a shutdown**, every waiting request returns UNAVAILABLE, which the job client retries (§9.7).

## 2.9 Invariants

The DB satisfies I1-I4 at every committed instant, because every multi-job change commits in one DB transaction. The cache satisfies I1-I4 whenever the tree is at rest.

- **I1 (shape).**
    - A non-root row has `parent_id` set and `root_id` equal to its tree's root. A root has `parent_id = root_id = NULL`.
    - Only a root can be `Ready`.
    - A parent's id is smaller than each of its children's ids.
    - Children are inserted only by the DB transaction that moves their parent `Running → BlockingOnChildren`.
- **I2 (blocking).** If a job P is `BlockingOnChildren`:
    - every child of P is `Succeeded` or active;
    - at least one child of P is active;
    - P's counter of active children equals the number of its active children.
    - Consequence, **success is earned**: if a job that has children is `CommitReady` or `Succeeded`, every child is `Succeeded`.
- **I3 (active chain).**
    - If a job is `Running` or `BlockingOnChildren`, every proper ancestor is `BlockingOnChildren`.
    - A non-root `CommitReady` job has a parent that is `BlockingOnChildren`, or inactive because a cancel or a failure abort skipped the job.
- **I4 (closed tree).** If the root is `CleanupReady` or terminal, no job of the tree is abortable. Skipped `CommitReady` descendants may still finish their commit.
- **I5 (cache and DB).** The cache-side form is C4 (§7.3).
    - *At rest:* every non-terminal row of the tree is cached, and its cached state equals its DB state.
    - *During a tree state transaction:* the DB may be ahead of the cache, but only between COMMIT and the end of the apply. The cache is never ahead of the DB.
- **I6 (single writer).**
    - Within a process, each live tree has exactly one writer of its rows (chapter 4).
    - Across processes, the session fence makes a superseded process unable to commit (§9.2).
    - The only other writers of `jobs` are `RegisterJob`'s INSERT of a new root, which is fenced too, and a future retention DELETE of quiescent trees (§3.8).

---

# 3. Tree lifecycle

This chapter follows a tree through its stages: creation, start, child sets, the success cascade, abort by cancel or failure, cleanup and commit completion, quiescence and eviction. For each stage it gives the meaning, the events raised, the plan, the DB statements, the cache apply, the replies and publications, and the races. Rules that every stage shares have one home each: the event order and grouping in chapter 5, publication in §6.4, locking in chapter 8. §3.9 traces one tree through every stage.

## 3.0 Events and planners

| Event | Raised when | Stage |
| --- | --- | --- |
| `Start` | `StartJob` is called for a root | §3.2 |
| `RegularTasksDone` | a task success leaves its job no regular task to run. It is a **registration** when the job's tasks prepared children. | §3.3, §3.4 |
| `CommitDone` | a commit task's success is accepted by its TCB | §3.6 |
| `CleanupDone` | a cleanup task's success is accepted by its TCB | §3.6 |
| `TerminalFailure` | a task fails with no retry left, in the regular, commit or cleanup lane; the event carries the lane and the error message | §3.5 |
| `CancelRoot` | `CancelJob` is called for a root | §3.5 |

Each event kind has its own planning rule, described with its stage below. Every rule:

- **reads the tree through the overlay** (§5.3): a job's state as an earlier event of the round already changed it, or else as the tree structure holds it, and a parent's counter adjusted the same way;
- **checks the state its event needs first.** An event whose job is in another state is answered stale and writes nothing; an event whose job the tree no longer tracks is answered untracked (§3.7);
- **produces an event plan:** guarded row updates, counter changes, at most one child set, publications, and the event's outcome: applied, with the job's new state, or stale.

Two rules recur:

- **The abort target.** A job that a cancel, an abort or a repair deactivates moves to `Cancelled` if it is `Ready` (nothing ran, and `Ready → CleanupReady` is invalid), else to `CleanupReady` if it defines a cleanup task, else to `Cancelled`. A job moved to `CleanupReady` has its cleanup task published.
- **The lane check.** A report of the regular lane needs its job `Running`, of the commit lane `CommitReady`, of the cleanup lane `CleanupReady`. Otherwise the report is stale: `JobAlreadyTerminated` for a terminal job, else `JobNoLongerRunning`, `JobNoLongerCommitReady` or `JobNoLongerCleanupReady`.

## 3.1 Create

**Meaning.** `RegisterJob` creates a tree of one node: a `Ready` root.

**Steps.**

1. The handler body, a spawned task, decodes and validates the submission.
2. One autocommit INSERT writes the root, with the fence inside the statement (§10.3). This is the body's point of no return (§6.3).
3. The body builds the tree control block with its two channels, the root's JCB (`Ready`, depth 0) and a one-node tree structure, inserts the JCB into the job cache, and spawns the tree's committer.
4. The client gets the root's id.
- **No event.** The tree's committer starts parked on its two channels.
- **Races.** None inside the tree: nobody knows the root's id before the reply. A superseded process's INSERT fails at the fence (§9.2).

## 3.2 Start

**Meaning.** `StartJob` moves the root `Ready → Running` and publishes its ready tasks.

**Steps.**

1. A non-root id is INVALID_ARGUMENT. Otherwise the body submits `Start` and waits for the reply.
2. The round collects the root's initially ready tasks.
3. **Plan:** if the root is `Ready`, `Ready → Running` and a publication of its ready tasks; otherwise stale (`JobAlreadyStarted`).
4. **DB:** one fenced single-row UPDATE.
5. **Apply, reply, publish:** the root becomes `Running`; the caller gets `Running`; the ready tasks go into the task lane.

**Races.** A second `StartJob` is stale (`JobAlreadyStarted`). A cancel of a `Ready` root moves it to `Cancelled`; a `Start` planned after it is stale.

## 3.3 Child set (registration)

**Meaning.** A parent's last regular task finishes and its tasks prepared children. The parent moves `Running → BlockingOnChildren` with its outputs, and its whole child set is inserted, in `Running`, in the same DB transaction (§5.5).

**Step 1: the report is checked and its children are prepared**, in the handler body, before any mutation and outside every lock.

- The per-report checks of §5.5 run: depth, children per report, size of each child, the children's bytes per report, the report's outputs, a ready task in each child, and the parent's per-job totals so far.
- Each child request is decoded and validated, and its task graph is built. The prepared child keeps the compressed graph and inputs, which the INSERT stores verbatim. Building costs 21.3-26.4 µs per child with 10 tasks (DR-B2), paid on the report path, not in the tree's committer.
- Any violation, decode error or build error turns the report into a task failure. Child creation is deterministic, so the retries run out and the parent fails through the normal path (§3.5).

**Step 2: the task-level step** (§6.2).

- The TCB's success stores the prepared children in the same critical section that marks the task `Succeeded`. A duplicate or rejected report never stores any, because the instance and terminal checks run first.
- When the job's counter of unfinished tasks reaches 0, the job lock is released and a `RegularTasksDone` that registers children is submitted, with no await in between.

**Step 3: the plan.** The round collects the parent's outputs and takes the prepared children of all its tasks in task-index order, so the child insertion order, and with it the child-id order, is the same on every re-execution. Then:

1. **Stale** unless the parent is `Running`.
2. **No children:** the job succeeds (§3.4).
3. **More than 10,000 children or more than 16 MiB of them, over all of the parent's reports** (a backstop: the per-report reservation of §5.5 normally fails the report that would cross the limit): the parent fails with `child-job limit exceeded`, as a failure does (§3.5).
4. **Otherwise:** the parent moves `Running → BlockingOnChildren` with its outputs, its counter of active children is set to the child-set size, and the whole child set is registered.

**Step 4: DB.** One fenced DB transaction: the parent's guarded UPDATE with its outputs, then the child rows as multi-row INSERT chunks that return the new ids in VALUES order (§10.3). A deterministic payload error rolls the round back and fails the parent in the next round (§5.6).

**Step 5: apply, reply, publish.**

- The parent becomes `BlockingOnChildren`. Its regular tasks are released; its outputs and its commit and cleanup tasks stay.
- Each child gets a JCB bound to its new id: `Running`, in the parent's tree, at the parent's depth + 1, in the parent's resource group. The child joins the tree structure.
- After every job lock is released, the children are inserted into the job cache, the parent's reporter is answered `BlockingOnChildren`, and the children's ready tasks are published.

**The child-id window.** Between COMMIT and the cache insert, a child is durable but not cached. Nobody can address it, because its id has not been published, and the external RPCs reject child ids anyway (§2.8).

| Race | Outcome |
| --- | --- |
| Registration vs a root cancel | Serialized by the committer. Registration first: its children are in the tree structure, and the cancel covers them. Cancel first: the parent is inactive, the registration is stale, and its prepared children are dropped. No child is ever inserted into a closed tree (I4). |
| Registration vs a failure elsewhere in the tree | Whichever is planned first wins, and the other is planned against its result. In one round the failure is planned first (§5.2): it aborts the parent, and the registration is stale. No child is inserted. |
| Two sibling tasks of the parent report children concurrently | Each stores its prepared children in its own TCB. The last task's `RegularTasksDone` collects all of them, and the per-job totals are checked once, in the planner. The parent's whole child set is inserted in one round. |
| Two parents of the tree register in the same round | One child set per round (§5.2): the other waits, whole, for the next round. |
| Duplicate success report of the task that carries children | Rejected by the TCB before anything is stored. |
| Restart before the registration commits | The parent is `Running` in the DB; it re-executes and re-creates the same children (§9.1). |

## 3.4 Success cascade

**Meaning.** A job succeeds: its last regular task finishes with no children, or its commit task succeeds. Its success may complete its parent, and so on up the tree (§2.3).

**Plan.**

1. **The job itself.** After its last regular task, the job moves `Running → CommitReady` with its outputs if it defines a commit task, and its commit task is published; the plan ends there. Otherwise, and after a commit success, it moves to `Succeeded`.
2. **The climb.** When a job becomes `Succeeded` and its parent is `BlockingOnChildren`, the parent's counter of active children is decremented. A parent that is not `BlockingOnChildren`, or no longer in the tree, stops the climb: that is a skipped `CommitReady` job whose parent was aborted.
3. **Unblock.** When the counter reaches 0, the parent leaves `BlockingOnChildren`: to `CommitReady`, with its commit task published, if it defines one; otherwise to `Succeeded`, and the climb continues with its own parent. The parent's outputs were stored at its registration.
- **Exactly one completion is last.** The committer plans the events of a tree one after another against the overlay counter, so exactly one completion takes the counter to 0, with no DB read, no parent row lock and no probe (DR-A9a: 0 lost and 0 double parent transitions in 100 bursts of 64 siblings).
- **Depth.** The climb is bounded by the maximum depth.
- **DB.** One fenced single-row UPDATE when only the job changes. Otherwise one DB transaction: sibling completions in one round write their rows in one outputs UPDATE, and a cascade through any number of ancestors adds at most two grouped UPDATEs: `BlockingOnChildren → Succeeded` for the intermediate ancestors and `BlockingOnChildren → CommitReady` for the top one. The parent row is touched only by the round that holds the last sibling. The cost is flat in depth (§11.3).
- **Apply, reply, publish.** Deepest first: the completing job, then each ancestor that changed. Jobs that became `Succeeded` leave the tree structure and are enqueued for cache GC. The reporter gets the job's new state; the commit task of every job that became `CommitReady` is published.

| Race | Outcome |
| --- | --- |
| Siblings complete in the same round | Planned in arrival order against the overlay counter. Exactly one takes it to 0 and unblocks the parent. |
| Siblings complete in different rounds | The counter lives in the tree structure across rounds. The parent row changes only with the last sibling. |
| Completion vs a sibling's failure in the same round | The failure is planned first (§5.2), even if the completion arrived earlier: it aborts the completing job, whose event is stale. |
| Completion vs a root cancel | The cancel is planned first; the completion is stale (`JobNoLongerRunning` or `JobNoLongerCommitReady`). |
| A skipped `CommitReady` job finishes after its parent was aborted, and perhaps evicted | The parent reads as not `BlockingOnChildren`, or absent, so the climb stops. The job becomes terminal and is enqueued for cache GC. |
| Duplicate or late success report | Rejected by the TCB's instance or terminal check, or by the job's state check (§8.9). |

## 3.5 Abort by cancel or failure

### 3.5.1 Cancel

**Meaning.** The root and every abortable job of the tree are deactivated (§2.5).

**Root check.**

- A cached job that is not a root is INVALID_ARGUMENT.
- On a cache miss, the job's row is read. A non-root is INVALID_ARGUMENT. A terminal root returns its state. A non-terminal root is fatal, because a non-terminal root is always cached (C1).
- Otherwise the body submits `CancelRoot` and waits for the reply.

**Plan.**

1. **Stale** if the root is already `CleanupReady` (`JobCancellationAlreadyRequested`), `Cancelled` (`JobAlreadyCancelled`) or otherwise terminal (`JobAlreadyTerminated`).
2. **Otherwise** the root and every other abortable job of the tree move to their abort target. Non-root `CommitReady` jobs are skipped. The cancel's outcome is the root's new state.
- **The deactivation set comes from memory.** The tree structure holds exactly the tree's non-terminal jobs (I5): no DB enumeration and no descendant row locks.
- **DB.** One fenced DB transaction with one guarded UPDATE per (from, to) group, in chunks of at most 500 ids.
- **Apply.** For each changed job, deepest first and root last, under its write lock: set the state, cancel its unfinished tasks, drop any prepared children, release its regular tasks. The instance pool drops the cancelled tasks' live instances at its next pass, and later reports from those instances fail the job's state check (§8.8 (c)).
- **Reply and publication.** Every newly `Cancelled` job is enqueued for cache GC, the cancel is answered with the root's new state, and the cleanup tasks of the jobs that became `CleanupReady` are published. A cancel of 1,000 jobs with cleanup tasks puts 1,000 entries into the cleanup lane at once and delays neither the reply nor the tree's next round (§6.4).

### 3.5.2 Failure

**Meaning.** A job fails; under a `BlockingOnChildren` parent its ancestor chain fails and the rest of the tree is aborted (§2.4).

**Plan.**

1. **The lane check.** A failure whose job is no longer in its lane's state is stale, not fatal: it lost a race with an abort or a cancel.
2. **The job fails:** from its lane's state to `Failed`, with the error message.
3. **Propagation.** If the failure is not a cleanup failure and the job's parent is `BlockingOnChildren`, every ancestor moves `BlockingOnChildren → Failed`, the root included, each with the error `descendant job j failed: …`. Every ancestor is `BlockingOnChildren` by I3.
4. **The abort.** Every other abortable job of the tree moves to its abort target. `CommitReady` jobs are left to finish (§2.6).
5. **No propagation** for a cleanup failure, a root, or a skipped `CommitReady` job: only the job fails. The repair pass at startup (§9.4) uses the same rule on a `BlockingOnChildren` job with no lane check, and then also aborts the rest of the tree, so that no descendant stays active (I3).
- **DB.** One fenced DB transaction: the failing job, its ancestor chain, one UPDATE per abort group and chunk.
- **Apply.** For every job that leaves the active set: set the state, cancel its unfinished tasks, drop its prepared children, release its regular tasks. The failed job's own tasks are cancelled too, so no instance of a failed job stays registered.
- **Reply and publication.** The reporter gets `Failed`; the cleanup tasks of the aborted jobs are published.
- **In-flight instances** of aborted jobs are not preempted. Their tasks are cancelled, the instance pool drops their entries, and their late reports are stale.

### 3.5.3 Races

| Race | Outcome |
| --- | --- |
| Cancel or failure vs a registration | Serialized by the committer (§3.3). No child is ever inserted into a closed tree (I4). |
| Cancel or failure vs completions in the same round | The cancel and the failures are planned first; the completions they deactivate are stale (`JobNoLongerRunning`, `JobNoLongerCommitReady`, `JobAlreadyTerminated`). §5.2 gives what each side sees when a cancel and a failure meet. |
| Cancel vs a completion committed in an earlier round | The cancel sees the post-state. A parent that became `CommitReady` is a skipped non-root, or a root that is cancelled as in §2.5. |
| Two siblings fail in the same round | The first is planned. The second finds itself aborted and is stale. Exactly one failure message reaches the root. |
| A terminal failure that races an abort committed in an earlier round | The lane check answers stale. |
| The commit of a skipped `CommitReady` job fails | Only that job becomes `Failed`; its parent is inactive, so nothing propagates. |
| A retry re-enqueue sent for a job that is aborted meanwhile | The hint is rejected at instance creation (`JobNoLongerRunning`). |
| Cancel vs in-flight task instances | Their tasks are cancelled, their reports become stale, and the instance pool drops the entries. Running executors are not preempted. |
| Cancel vs a scheduler that stopped draining the lanes | No send waits (§6.4). The entries wait in the lane; the apply and the reply proceed. |
| Two cancels, or a client retry | The second is planned against `CleanupReady` or a terminal state and is stale (FAILED_PRECONDITION). |
| The client disconnects mid-cancel | The handler body and the committer are spawned tasks: COMMIT, apply, publication and GC all finish. |
| Cancel of a cached root whose tree is already quiescent | The committer has exited, so the submit fails at once and the cancel is answered with the stale error for the root's terminal state (§3.7). |
| Cancel vs cache eviction | Active jobs are never evicted, so the deactivation set is always cached. An evicted root is terminal, and the DB answers its state. |
| Cancel vs a storage restart | Either the whole-tree DB transaction committed, and recovery loads only the `CleanupReady` and skipped jobs; or it did not, the tree is recovered intact, and the client's retry cancels it (the job client retries UNAVAILABLE). |
| Cancel vs a zombie process | The zombie's writes fail at the fence (§9.2). |

## 3.6 Cleanup and commit completion

**Meaning.** A `CommitReady` job's commit task, or a `CleanupReady` job's cleanup task, reports its outcome. The success or final failure is decided by the task's TCB under the job's read lock; the event follows.

**Plan.**

- **`CommitDone`:** stale unless the job is `CommitReady`; otherwise it succeeds as in §3.4: `CommitReady → Succeeded`, then the climb, which stops at once for a skipped job.
- **`CleanupDone`:** stale unless the job is `CleanupReady`; otherwise `CleanupReady → Cancelled`.
- **Commit failure** (`TerminalFailure` in the commit lane): `CommitReady → Failed`. It propagates when the parent is `BlockingOnChildren` (§3.5), and stops at the job for a root or a skipped job.
- **Cleanup failure** (`TerminalFailure` in the cleanup lane): `CleanupReady → Failed`, with no propagation; I4 already holds.
- **DB.** One fenced single-row UPDATE, or one DB transaction when a commit completes a cascade or a failure propagates.
- **Reply and publication.** The reporter gets the job's new state; the commit tasks of ancestors that became `CommitReady`, or the cleanup tasks of aborted jobs, are published.
- **Idempotency.** A crash before the outcome commits re-runs the commit or cleanup task (§9.1).

## 3.7 Quiescence

When the last non-terminal job of a tree becomes terminal, the round's apply leaves the tree structure empty, and the committer exits after that round (§4.3):

- it closes both channels, so every later submit fails at once and is answered untracked;
- it answers every event still buffered or queued untracked.

A handler that gets an untracked answer returns UNAVAILABLE while the service is shutting down, and otherwise the stale error that its event would get for its job's cached state, which is terminal: for example `JobAlreadyTerminated`, or `JobAlreadyCancelled` for a cancel. Those events can only come from terminal jobs that are still cached, because a quiescent tree stays quiescent (§2.7). The planner gives the same answer to an event whose job became terminal in an earlier round of a live tree.

## 3.8 Eviction

- **Every job that becomes terminal is enqueued for cache GC** by the round that terminates it: the event's own job, cascaded ancestors, aborted or cancelled descendants, and skipped commits that finish.
- **Active jobs are never enqueued** (C1). A terminal job leaves the job cache after `terminated_job_retention_sec` (300 s by default).
- **After eviction**, an external read of a root is answered from the DB, a report for an evicted job is `JobNotFound` (FAILED_PRECONDITION), and the planner reads an evicted job as absent. That matters on one path: a skipped `CommitReady` job whose aborted parent was evicted still reads its parent when its commit finishes, sees "not `BlockingOnChildren`", and stops.
- **The resend of ready work iterates a snapshot** of the cached jobs: it holds the job map's lock only to copy the references, never while it visits a job.
- **DB retention is tree-granular.** No retention job deletes rows yet. When retention is wired, its candidates are terminal roots whose `ended_at` is older than the retention period and whose tree is quiescent, found through the `job_root(root_id)` index. Each group of roots is deleted in one fenced READ COMMITTED DB transaction, by `root_id IN (…)` and then the roots by primary key. READ COMMITTED takes no gap locks: a range-locking DB transaction at REPEATABLE READ caused 1-3 lock waits per trial for neighbours registering children (DR-A7c). Child rows live as long as their tree, which a lazy child-output fetch needs.

## 3.9 End-to-end trace: a three-job chain

The CLP shape is a chain: root R creates one child C1, which creates one child C2. R defines a commit task; C1 and C2 define none. Every round below holds one event.

| # | Stage | Event | Plan | DB | Apply, reply, publication | `GetJobState(R)` after it |
| --- | --- | --- | --- | --- | --- | --- |
| — | Create | none | — | one fenced INSERT of R | R's JCB, tree control block and committer; reply R's id | `Ready` |
| 1 | Start | `Start(R)` | R `Ready → Running` | one fenced single-row UPDATE | R `Running`; reply; R's ready tasks | `Running` |
| 2 | Child set | `RegularTasksDone(R)`, one prepared child | R `Running → BlockingOnChildren` with outputs, insert C1, R's counter = 1 | BEGIN, fence, UPDATE R, INSERT C1 returning its id, COMMIT | R `BlockingOnChildren`; C1 bound at depth 1 and cached; reply; C1's ready tasks | `BlockingOnChildren` |
| 3 | Child set | `RegularTasksDone(C1)`, one prepared child | C1 `Running → BlockingOnChildren`, insert C2, C1's counter = 1 | BEGIN, fence, UPDATE C1, INSERT C2, COMMIT | C1 `BlockingOnChildren`; C2 at depth 2; reply; C2's ready tasks | `BlockingOnChildren` |
| 4 | Success cascade | `RegularTasksDone(C2)`, no children | C2 `Running → Succeeded` with outputs; C1's counter 1 → 0, unblock C1: `→ Succeeded`; R's counter 1 → 0, unblock R: `→ CommitReady` | BEGIN, fence, UPDATE C2 (outputs group), UPDATE C1, UPDATE R, COMMIT | apply C2, C1, then R; C2 and C1 leave the tree structure and are enqueued for GC; reply `Succeeded`; R's commit task | `CommitReady` |
| 5 | Commit completion | `CommitDone(R)` | R `CommitReady → Succeeded`; no parent, the climb ends | one fenced single-row UPDATE | R `Succeeded`, enqueued for GC; reply; the tree is quiescent and the committer exits | `Succeeded` |
| — | Eviction | none | — | — | after the GC retention, R, C1 and C2 leave the job cache | `Succeeded`, from the DB |

```mermaid
sequenceDiagram
    autonumber
    participant Cl as Client
    participant EM as Execution managers
    participant B as Handler bodies (spawned)
    participant C as Committer of tree R
    participant DB as MariaDB
    participant L as Inbound queue
    Cl->>B: RegisterJob(R)
    B->>DB: fenced INSERT of R (one statement)
    B->>B: JCB of R, tree control block, one-node tree structure, spawn the committer
    B-->>Cl: R (Ready)
    Cl->>B: StartJob(R)
    B->>C: submit Start(R)
    Note over C: round 1
    C->>DB: fenced UPDATE R Ready → Running (one statement)
    C-->>B: Running
    C->>L: R's ready tasks
    EM->>B: ReportTaskSuccess(R's last task, outputs, child C1)
    B->>B: validate and prebuild C1, TCB → Succeeded with C1 prepared
    B->>C: submit RegularTasksDone(R)
    Note over C: round 2: registration
    C->>DB: BEGIN, fence, UPDATE R Running → BlockingOnChildren with outputs, INSERT C1 returning its id, COMMIT
    C->>C: apply R, bind C1 (Running, depth 1), cache C1
    C-->>B: BlockingOnChildren
    C->>L: C1's ready tasks
    EM->>B: ReportTaskSuccess(C1's last task, outputs, child C2)
    B->>C: submit RegularTasksDone(C1)
    Note over C: round 3: registration
    C->>DB: BEGIN, fence, UPDATE C1 Running → BlockingOnChildren, INSERT C2 returning its id, COMMIT
    C-->>B: BlockingOnChildren
    C->>L: C2's ready tasks
    EM->>B: ReportTaskSuccess(C2's last task, outputs, no child)
    B->>C: submit RegularTasksDone(C2)
    Note over C: round 4: success cascade
    C->>DB: BEGIN, fence, UPDATE C2 → Succeeded, UPDATE C1 → Succeeded, UPDATE R → CommitReady, COMMIT
    C->>C: apply C2, then C1, then R, GC-enqueue C2 and C1
    C-->>B: Succeeded
    C->>L: R's commit task
    EM->>B: ReportTaskSuccess(R's commit task)
    B->>C: submit CommitDone(R)
    Note over C: round 5
    C->>DB: fenced UPDATE R CommitReady → Succeeded (one statement)
    C->>C: apply R, GC-enqueue R, tree quiescent: close both channels, exit
    C-->>B: Succeeded
    Note over B,DB: after the GC retention, R, C1 and C2 leave the job cache, and reads of R go to the DB
```

What the trace shows:

- **Every hop from parent to child costs one registration round**, a DB transaction of a few statements: 1.8-2.0 ms per hop in a single-child chain (P-B2); the child-insert DB transaction alone takes about 0.9 ms p50 (O-S10).
- **The cascade is one round however deep the chain is.** Round 4 completes C2, C1 and R's regular part in one DB transaction.
- **A reader of R never sees a half-applied cascade.** Until round 4 applies R, which it does last, `GetJobState(R)` returns `BlockingOnChildren`. Once it returns `CommitReady`, C2 and C1 are already applied.
- **A cancel during the trace** is planned in the next round (§5.2). During round 2 or 3 it deactivates every job that exists after that round; during round 4's DB transaction it finds R `CommitReady` and moves it to `CleanupReady` or `Cancelled`.
- **A failure of C2's task with no retry left** (instead of round 4) fails C2, then C1 and R in one DB transaction; `GetJobError(R)` names C2.

---

# 4. Tree runtime

This chapter describes the machinery that every tree carries at run time: the tree control block with its two channels, the committer task and the state it owns.

## 4.1 Structure

```mermaid
classDiagram
    direction TB
    class HandlerBody["Handler body"] {
        <<actor>>
        a spawned RPC handler body
    }
    class Recovery["Recovery"] {
        <<actor>>
        startup, before serving
    }
    class JobCache["Job cache"] {
        map from job id to JCB
        behind a read-write lock
    }
    class JobControlBlock["Job control block (JCB)"] {
        parent, depth
        a clone of the tree control block
        read-write lock over the job's state
        state, unfinished-task counter, task graph
    }
    class TaskControlBlock["Task control block (TCB)"] {
        mutex
        state, live instances, retry counter
        prepared children, stored with the success
    }
    class TreeControlBlock["Tree control block"] {
        root id
        fast-forward channel sender
        regular channel sender
        submit, wait for the reply
    }
    class EventReceivers["Event receivers"] {
        fast-forward channel receiver
        regular channel receiver
    }
    class PendingEvent["Pending event"] {
        the event
        its reply channel
    }
    class Committer["Committer"] {
        <<task>>
        one per live tree
        poison guard, owns the receivers
        buffers: fast-forward and regular, deferred first
    }
    class CommitterState["Committer state"] {
        the tree structure
        the non-terminal jobs' JCBs
    }
    class TreeStructure["Tree structure"] {
        root id
        one node per non-terminal job
    }
    class TreeNode["Tree node"] {
        parent, depth, resource group
        has commit task, has cleanup task
        counter of active children
    }
    JobCache "1" o-- "*" JobControlBlock : shared reference per cached job
    JobControlBlock "1" *-- "*" TaskControlBlock : task graph
    JobControlBlock "*" *-- "1" TreeControlBlock : tree
    TreeControlBlock ..> PendingEvent : sends
    EventReceivers "1" *-- "*" PendingEvent : queued events
    Committer *-- EventReceivers : owns
    Committer *-- CommitterState : owns
    CommitterState *-- TreeStructure
    CommitterState --> JobControlBlock : strong references
    TreeStructure "1" *-- "*" TreeNode : non-terminal jobs only
    HandlerBody ..> JobCache : look up
    HandlerBody ..> JobControlBlock : task-level work, read lock and TCB locks
    HandlerBody ..> TreeControlBlock : submit, a send that never waits
    Committer ..> JobControlBlock : collect under read locks, apply under write locks
    Committer ..> JobCache : insert children
    Recovery ..> Committer : builds the state, spawns the task
```

How to read it:

- A filled diamond is ownership: the owner holds the part by value or behind its lock. The hollow diamond is the job cache's shared reference per cached job. A plain arrow is a reference.
- **The tree side has no lock.** The committer task owns its state and both receivers, so no other task can reach them.
- **Every JCB holds a clone of the tree control block**, that is, the senders of the tree's two channels. The committer state holds strong references to the non-terminal JCBs only. Nothing refers back to the committer state, so there is no reference cycle.
- **Dashed arrows go from an actor to the parts it touches.** Handler bodies touch the tree only through a submit. The committer reads JCBs and takes the prepared children out of the TCBs when it collects, and writes JCBs when it applies. Recovery and `RegisterJob` build a tree's state and spawn its committer. The cache GC, not drawn, only removes terminal JCBs from the job cache.

## 4.2 The tree control block and its two channels

The tree control block holds the tree's root id and the senders of two unbounded channels. Each queued item is a pending event: the event and a one-shot channel for its reply.

- The **fast-forward channel** carries `CancelRoot` and `TerminalFailure`, the two events that can deactivate the tree.
- The **regular channel** carries every other event.

The committer owns the receivers of both channels. Every JCB of the tree holds a clone of the block.

**Submitting an event:**

1. The submitter creates the event's reply channel and sends the pending event on the channel for the event's kind. The send is synchronous: no await lies between the decision that a job reached an event and the send.
2. If the send fails, because the committer has exited, the event is answered untracked at once (§3.7).
3. The submitter waits for the reply, raced against the service token. A reply channel that closes without a reply means that the committer was poisoned; the wait then returns an internal error (§9.6). A cancelled token returns UNAVAILABLE.
4. The reply maps to the handler's answer: an applied outcome to the job's new state, a stale outcome to that stale error, and an untracked one as §3.7 describes.
- **A submit never waits and takes no lock.** The channels are unbounded, so a handler body can submit right after it releases its job lock, and no lock holder ever waits on the tree.
- **Memory stays bounded by the RPCs in flight.** Every queued event was sent by exactly one RPC, whose body waits for the reply. So the channels never hold more events than there are waiting callers, and a reply, a poison (§9.6) and a shutdown (§9.7) each reach exactly that caller.
- **The point-of-no-return guard is disarmed at the submit.** Once the event is handed to the committer, the change belongs to the committer (§6.3).
- **Repair is not an event.** The repair pass at startup runs the planner directly, before the tree's committer exists (§9.4).

## 4.3 The committer task

**One committer per tree, for the tree's whole life.** `RegisterJob` (for a new root) and recovery (for every recovered tree that is not quiescent) build the tree control block, the JCBs and the committer state, and spawn the committer into the runtime's task tracker. The task owns the committer state and both receivers from then on. A tree therefore never has a second committer, and never waits for one to start.

```mermaid
stateDiagram-v2
    state "Running a round" as Running
    [*] --> Waiting: spawned with the tree, by RegisterJob or by recovery
    Waiting --> Running: an event arrives on either channel
    Running --> Running: events left in the buffers, next round at once
    Running --> Waiting: buffers empty, tree not quiescent
    Running --> Exited: no non-terminal job left
    Running --> Poisoned: error return or panic
    Waiting --> Stopping: service token cancelled
    Running --> Stopping: token seen before the next round
    Exited --> [*]
    Stopping --> [*]
    Poisoned --> [*]
    note right of Exited
        Closes both receivers and answers every buffered or queued event untracked. A later submit fails to send and is answered untracked at once.
    end note
    note left of Stopping
        Closes both receivers and answers every buffered or queued event UNAVAILABLE.
    end note
    note right of Poisoned
        The poison guard sets the fatal flag and cancels the service token, then drops both receivers with every queued reply channel. Each waiter's reply channel closes, and the waiter returns an internal error.
    end note
```

- **Waiting** costs nothing: the task is parked on its two channels.
- **Exited** means quiescent: the tree structure has no node left. That can be later than the root becoming terminal (§2.7). §3.7 gives how the events that still arrive are answered.
- **Stopping** is a normal exit. The round in flight finishes its DB transaction or fails it first; no new round starts after the token (§9.7).
- **Poisoned** is every other exit: an error return or a panic of a round. The poison guard, which owns the receivers, makes it fatal for the service (§9.6).

## 4.4 Committer state

The committer owns, without a lock:

- **the tree structure:** the root id and one node per non-terminal job of the tree (I5), each with its state, parent, depth, resource group, commit and cleanup flags, and counter of active children, which matters while the job is `BlockingOnChildren`;
- **the JCBs of the non-terminal jobs**, as strong references, each dropped when its job becomes terminal;
- **its two event buffers**, fast-forward and regular, each holding its deferred events first, then new arrivals.

Rules:

- **The structure holds the job states.** A node's state is a copy of its JCB's state, and the planner reads it there instead of taking the JCB's read lock: 29.5 ns per job (DR-B3), or 0.3 ms for a 10,000-job cancel. The copy cannot drift unnoticed: the committer is the only writer of cached job states (C3) and sets both in the same round's apply step, and the apply checks each JCB's state against the plan's from-state, which the planner read from the structure. A mismatch is a fatal divergence.
- **Counters are not stored in the DB.** A parent's counter equals its number of active children (I2). A registration sets it to the child-set size, the planner decrements it, and a restart recomputes it from the loaded rows.
- **Changed only after COMMIT.** The committer changes its state only in a round's apply step, after the DB transaction has committed: states set, counters updated, children added, and newly terminal jobs dropped (§5.1).
- **No reference cycle.** The committer state holds strong references to non-terminal JCBs only, and a JCB holds only the channel senders. When the tree becomes quiescent, the committer exits and drops its state and both receivers. Terminal JCBs that are still cached keep senders whose sends fail.

## 4.5 The committer loop

The committer runs this loop until the tree is quiescent or the service stops:

1. **Wait.** If both buffers are empty, wait for the first event on either channel, the fast-forward channel polled first, or for the service token. Grouping never adds a wait: the committer wakes as soon as one event arrives.
2. **Receive, without waiting.** Move every queued fast-forward event into its buffer, then regular events until the regular buffer holds 256 (§5.2 gives the bound this yields).
3. **Stop if the token is cancelled.** Close both receivers, answer every buffered and queued event UNAVAILABLE, and exit.
4. **Take the round's events** out of the buffers in planning order, at most 256 (§5.2).
5. **Run the round** (§5.1). The events that it defers come back with their per-event inputs and go to the front of their buffers in their original order (§5.4). An error ends the task, and the poison guard makes it fatal (§9.6).
6. **Exit if the tree is quiescent.** Close both receivers, so that every later submit fails, answer every buffered and queued event untracked, and exit.
7. **Loop.** While a buffer is non-empty, the next round starts at once.

Every exit answers every caller: a quiescent exit and a shutdown answer every buffered and queued event; a poisoned exit drops every reply channel, which wakes every waiter.

## 4.6 Cost

- **Memory.** One parked task, two channels and the committer state per live tree, including every running plain job: about 3.6 KB more per live plain job than a cache without trees (P-B6).
- **Creation.** Building the tree control block, the committer state and the task costs 0.011-0.036 ms per `RegisterJob` (O-P1), so a tree of one node gets its committer eagerly.
- **Waking.** A parked committer costs nothing until an event arrives; a channel send plus the one-shot reply is a 257 ns round trip (DR-B3).

The modules and names that implement this chapter are in Migration and PR plan, §6.1 and §6.2.

---

# 5. The round

A **tree state transaction**, or round, is the unit of work of a tree's committer: the events taken together, planned into one plan, written as **one DB transaction**, then applied, replied to and published. This chapter is the home of the rules that every round follows: the event order and caps, the planner, deferral, child sets, and the DB transaction.

## 5.1 One round, one DB transaction

```mermaid
flowchart TB
    IN["Inputs: the round's events with their collected inputs,<br>the tree structure with its job states"]
    ORD["Planning order, §5.2"]
    subgraph PL["For each event, in planning order: its planning rule, reading the overlay"]
        direction LR
        PS["Start:<br>Ready → Running"]
        PC["CancelRoot:<br>deactivate the tree"]
        PCL["CleanupDone:<br>CleanupReady → Cancelled"]
        PRD["RegularTasksDone"]
        PCD["CommitDone"]
        PSU["success →<br>climb →<br>unblock"]
        REG["registration:<br>the parent's whole child set"]
        PF["TerminalFailure:<br>fail the job →<br>fail the chain →<br>abort the rest"]
        PRD -- "no children" --> PSU
        PRD -- "children" --> REG
        PRD -- "per-job limit exceeded" --> PF
        PCD --> PSU
    end
    TWICE{"Changes a job that the<br>plan already changes?"}
    CAP{"Over the 16 MiB payload budget,<br>with payload already in the plan?"}
    MERGE["Merge the event's plan into the round's plan.<br>A stale event adds only its outcome."]
    DEF["Defer the event, with its per-event inputs,<br>to the front of its buffer"]
    OPS["Ordered DB operations:<br>1. the fence<br>2. the guarded UPDATE groups<br>3. the INSERT chunks<br>Empty when every event is stale."]
    DER["Derived from the same plan:<br>apply order, deepest first and root last,<br>counter changes, replies, publications,<br>newly terminal jobs"]
    OV["Overlay: the tree structure<br>with the plan applied so far.<br>Discarded after planning."]
    IN --> ORD --> PL
    PL -- "event plan" --> TWICE
    TWICE -- "yes" --> DEF
    TWICE -- "no" --> CAP
    CAP -- "yes" --> DEF
    CAP -- "no" --> MERGE
    MERGE -- "after the last event" --> OPS
    OPS --> DER
    MERGE -. "applied incrementally" .-> OV
    OV -. "state(j), active children(p)" .-> PL
```

A round runs these steps:

| Step | What happens | Locks held | On failure |
| --- | --- | --- | --- |
| (1) collect | Collect the per-event inputs. For a `RegularTasksDone`, read the job's outputs and take the prepared children of its tasks in task-index order; for a `Start`, read the root's initially ready tasks. An event keeps these per-event inputs if it is deferred (§5.4). Job states are not collected: the planner reads them from the tree structure (§4.4). | One job read lock at a time; task locks to take the prepared children. The committer state needs none. | Internal error: fatal |
| (2) plan | The planner turns the events into the plan's ordered DB operations against the overlay (§5.3). Stale events get stale outcomes; events that break a deferral rule are deferred. | None | Cannot fail; a broken invariant panics and poisons |
| (3) write | One fenced DB transaction writes the plan (§5.6). The committer takes its pool connection only here, so a tree uses at most one connection and its waiters hold none. Skipped for an empty plan. | DB row locks until COMMIT; no job lock | A deterministic payload error of a registration: §5.6. Any other DB error: fatal (§9.5). |
| (4) apply | For each changed job, in the plan's apply order (deepest first, root last), under that job's write lock: check that the cached state is the plan's from-state, and set the new state. A deactivated or failed job also gets its unfinished tasks cancelled and its prepared children dropped; a job that leaves `Running` or is deactivated releases its regular tasks. | One job write lock at a time, never across I/O | A cached state that is not the plan's from-state means divergence: fatal |
| (5) children, structure | Bind each new child's JCB to its new id, add it to the committer state, then insert the children into the job cache. Set the changed jobs' states and the counters in the tree structure, and drop the newly terminal jobs from the committer state. | The job map's write lock; no job lock | A duplicate job id: fatal |
| (6) GC | Enqueue every job that became terminal in the round (§3.8). | — | Unbounded channel: never blocks |
| (7) reply | Each planned event gets its outcome through its reply channel. The deferred events go back to the loop. | — | A waiter that dropped its future is ignored |
| (8) publish | Send the publications into the inbound-queue lanes (§6.4). | — | Never waits |
- **Replies come after COMMIT and the apply.** An acknowledged transition is therefore durable and visible in the cache, and it never waits for the scheduler.
- **The apply step is the only place where a cached job state changes** (C3). A future per-job state notification, such as a WaitJob long-poll, is published there, under the same job write lock.
- **The tree structure changes only after COMMIT.** The overlay of step (2) is discarded; a rolled-back round leaves the committer state and every JCB unchanged.
- **Debug and test builds check the invariants** I1-I4 on the post-state after every round.

## 5.2 Event order and caps

**Receiving.** Every round first moves every queued fast-forward event (`CancelRoot`, `TerminalFailure`) into its buffer, then regular events until 256 are buffered (§4.5).

**Planning order.** A round's events are taken out of the buffers, and planned, in this order:

1. **every `CancelRoot`;**
2. **then the `TerminalFailure`s, in arrival order;**
3. **then at most one child set:** the oldest queued registration. Another parent's child set waits, whole and in place, in the regular buffer for a later round;
4. **then the other transitions, in arrival order.**

Each event is planned against the overlay, so it sees the effects of every event planned before it in the round.

**Caps.**

- **At most 256 events per round**, cancels and failures first.
- **At most 16 MiB of payload per round:** the child blobs plus the outputs that the round writes. Cancels and failures carry no payload, so the child set is the first event of a round that writes any, and it is always admitted, even when its own payload reaches the cap. A later event that would exceed the budget is deferred (§5.4).

**Bound.** A cancel or a failure waits for at most the round in flight, however many regular events are queued: the next round receives it and plans it first (gate H13).

**Why cancels and failures come first.** Either one can end the tree's active part, and neither should wait behind a queue. A cancel deactivates the tree; a failure fails its job and the ancestor chain and aborts the rest. Every regular event behind them that they make obsolete is answered stale, instead of being committed first and undone afterwards.

**Why a cancel comes before a failure.**

- **(a) Cancellation makes cleanup tasks run.** A cancel deactivates every abortable job of the tree, the root included, to `CleanupReady` where the job defines a cleanup task. A failure planned first would make the failing job and its ancestor chain, root included, `Failed`, and `Failed` jobs run no cleanup (§2.4).
- **(b) The failure may be caused by the user's cancellation**, for example a task that fails because the user stopped its external work. Planning the cancel first reflects the real cause.

**Why the child set comes before the other transitions.**

- **It is never starved.** It is the round's first payload, so the budget always admits it. Planned last, it could be deferred round after round while completions filled the budget.
- **A doomed child set is never inserted.** The cancels and failures are already planned, so a child set whose parent they deactivate is stale, and no child is written.
- **Nothing else depends on its position.** The registering parent has no other pending event, because all its tasks are done, and its children do not exist yet, so no other transition of the round reads or changes the rows it writes.

**Consequence: a failure beats an earlier completion in the same round.** A failure planned in the same round as an earlier sibling completion wins: the failure aborts the completing job, and the completion is answered stale.

**Every such order is a valid serialization.** No queued event has been acknowledged, and each was submitted against a state that was already applied. Planning the cancels, the failures and the child set first is therefore indistinguishable from their having arrived first.

**What each side sees when a cancel and a failure share a round:**

| Who | Outcome |
| --- | --- |
| The tree | Deactivated as by the cancel alone. The root ends `Cancelled`: through `CleanupReady` while its cleanup runs, or directly without a cleanup task. Every other abortable job is deactivated the same way, the failing job included, so their cleanups run too. |
| The failure report | Stale, for example `JobNoLongerRunning`, mapped to FAILED_PRECONDITION. Its error message is logged and stored as no job's error. |
| The client's `CancelJob` | Succeeds, and returns the root's new state, `CleanupReady` or `Cancelled`. |

## 5.3 The planner and its overlay

The planner is a pure, synchronous function: no DB, no job cache, no await, no lock. It takes the tree structure, with its job states, and the round's events with their inputs, and returns the plan:

- **the DB operations, in order:** the guarded row updates (job, from-state, to-state, and the outputs or error message to write), at most one per job, and at most one child set. §5.6 gives the order in which they are written;
- **derived from the same plan:** the counter changes, the apply order (deepest first, root last), the publications, the newly terminal jobs, one outcome per planned event, and the deferred events.

A plan whose events are all stale has no DB operations, and its round skips the DB transaction.

**Overlay.** The planner reads the tree through an overlay: the tree structure, with the plan of the round's earlier events applied. After each event is planned, its event plan is merged into the round's plan and into the overlay, and the next event reads the result. So a cancel's deactivations make a later completion stale, and sibling completions decrement the same counter one after another. A job's overlay state is the planned target if the round already changes the job, else its state in the tree structure. A parent's overlay counter is the structure's counter adjusted by the planned counter changes. The overlay never writes the tree structure or a JCB, and it is discarded after planning.

**Absent jobs.** A job that is not in the tree structure is terminal: dropped by an earlier round, evicted by the GC, or never loaded because it was terminal at the restart. It reads as absent. Every "is it `BlockingOnChildren`?" and "is it abortable?" test rejects it, and an event of an absent job is answered untracked (§3.7). The planner never errors on a missing job.

**Shared building blocks.** The success cascade's unblock step and the failure abort are reused by the repair pass at startup (§9.4), which plans without events.

**Invariant check.** A pure check of I1-I4 on what the tree structure can see backs the planner property tests (§12.1), and debug builds assert it after every round. No event triggers it.

## 5.4 Deferral and the atomicity of events

**Deferral rules.** An event is deferred to the next round, whole, if:

- **it is a second child set:** only one registration is planned per round (§5.2);
- **it would change a job that the round already changes.** Every UPDATE is therefore a single from → to edge, which an exact guard can check (§5.6);
- **it would raise the round's payload above 16 MiB** while the round already carries payload;
- **it is beyond the round's 256 events.**

**Deferred events keep only per-event inputs.** A deferred event goes back to the front of its buffer, in its original order, with the inputs that belong to it alone: the outputs, the prepared children it took (they cannot be taken twice) and a `Start`'s ready tasks. Job and ancestor states are not carried: every round reads them from the tree structure, which the previous round's apply step updated.

**An event is the atomic unit; a round is not.**

- **An event's whole effect is planned at once and written in one DB transaction:** a registration with all its children, a cascade through all its ancestors, the deactivation of a whole tree. The planner never splits an event across rounds. An event that would exceed a limit fails its job; it is never split (§5.5).
- **Deferral moves whole events** and plans each in full in a later round, against the post-state of the previous one. If an earlier event invalidated it, for example a cancel, it is answered stale at that point.
- **Grouping is a carrier, not a promise.** Independent events that share a round commit in its one DB transaction, but no caller is promised that. The outcome is the same as planning every event in its own round, in planning order.
- **Nothing is acknowledged early.** A caller is answered only after the DB transaction that carries its event has committed and been applied, or, for a stale event, at the end of its round. A crash between two rounds leaves a deferred event unwritten and unacknowledged, which is the same as a crash before it was processed (§9.1).
- **No merging across trees.** Events of different trees never share a DB transaction. N independent plain jobs commit as N DB transactions, as N trees of one node.

## 5.5 Child sets

**One child set per round, inserted whole.**

- A round carries at most one child set: every child that one parent's tasks prepared, up to 10,000 jobs and 16 MiB.
- The child set is inserted together with the parent's `Running → BlockingOnChildren` update in the round's one DB transaction, and is never split across rounds. A failure, a cancel or a crash cannot leave the DB with part of a child set: either every child and the parent's update commit, or nothing does.
- The per-round limit counts child sets, not child jobs.

**A child set over a limit fails; no violation writes a child.** The limits (§11.1) are checked at two points:

- **Per report**, in the handler body before the task is marked `Succeeded` (§3.3):
    - the reporting job's depth + 1 is at most the maximum depth of 8, using the depth stored in the JCB;
    - at most 10,000 children per report;
    - each child's compressed graph plus inputs fits one INSERT statement: at most min(4 MiB, `max_allowed_packet` / 2);
    - the report's children total at most 16 MiB, and its outputs at most 4 MiB;
    - each child's task graph has at least one ready task, that is, a task that takes no input from another task. A child without one could never start;
    - the parent's children so far, plus this report's, stay within the per-job limits: at most 10,000 children and 16 MiB. A report reserves its children against these totals before the task is marked `Succeeded`, and a report that fails releases its reservation, so the report that would cross a per-job limit fails at once instead of the parent failing only after all of its tasks are done.
    
    A violation makes the report a task failure. Child creation is deterministic, so the retries run out and the parent fails.
    
- **Per job, again at registration**, in the planner once the parent's last regular task is done: at most 10,000 children and 16 MiB over all of the parent's reports. The per-report reservation makes this check a backstop. If it fires, the parent fails at once (`child-job limit exceeded`).
- A deterministic DB error on the child INSERT, which the limits make unreachable, also fails the parent (§5.6).

**Hard constraints and measured ranges.** Only two limits come from hard constraints: the size of one child (a child row must fit in one INSERT statement under `max_allowed_packet`) and the gRPC decode limit (a report must fit in one message). The others are the measured range (§11.4); each can be raised after gate H16 is rerun at the new value (Q6).

**Why the per-job caps matter.** A registration in flight holds the tree's committer, and nothing pre-empts it, not even a cancel. The per-job caps bound that hold.

**Memory.** A prepared child holds its prebuilt graph from the report until registration, after which the same graph becomes the child's JCB: 8.5 KiB with 10 tasks and 79 KiB with 100 tasks (DR-B2). At the default caps the 16 MiB byte cap binds before the child count does, so one parent holds on the order of 80 MB of prebuilt graphs at most, an estimate from those per-child sizes.

## 5.6 The one fenced DB transaction

**A round is exactly one DB transaction, or none when its plan is empty.** No round ever runs a second DB transaction. A plan is written in one of two forms:

- **Single-row form.** A plan that changes exactly one row and inserts no child is one autocommit guarded UPDATE that carries the fence check inside the statement. This covers `Start`, a plain job's success, failure and cancel, a commit or cleanup completion that cascades nowhere, and a one-row repair.
- **Transaction form.** Every other plan runs BEGIN; the fence read; the guarded UPDATE groups, the groups that write outputs first; the child INSERT chunks; COMMIT. All chunks of a round run between the same BEGIN and COMMIT, so they commit together or not at all.

§10.3 gives the SQL of both forms, and §9.2 the fence.

**Exact from-state guards.** Every UPDATE carries `WHERE id IN (…) AND state = <planned from-state>`, and its matched-row count must equal its id count.

- A set guard, which accepts any valid from-state, would let a lagging plan overwrite a durable `CleanupReady` with `Failed`. An exact guard detects the divergence instead.
- A miss means that the cache diverged from the DB. It is fatal, and the restart rebuilds the cache from the DB.
- A round never changes a row twice (§5.4), so every guard is a single edge.

**Addressing and chunking.**

- **Every guarded statement uses `FORCE INDEX (PRIMARY)`.** Without the hint, MariaDB 10.11 can plan `WHERE id IN (…) AND state = ?` as a range scan on the `job_state` index and take next-key locks on it, which deadlocked in the benchmark (DR-A10).
- **IN lists hold at most 500 ids**, below MariaDB's `in_predicate_conversion_threshold` of 1,000.
- **Each statement's bound payload** (outputs, or child blobs) is at most min(4 MiB, `max_allowed_packet` / 2), but every statement carries at least one row. `max_allowed_packet` is read once at startup.
- **The child INSERT returns the new ids** in VALUES order (DR-A0, DR-A6), so no id arithmetic is needed.

**Deterministic payload errors.** If a round that holds a registration gets a deterministic payload error (MySQL errno 1153, packet too large, or 1406, data too long) from a statement before COMMIT:

- the DB transaction rolls back, so the round wrote nothing. Nothing was applied and nobody was answered;
- the committer replaces the registration with a regular-lane `TerminalFailure` of the same parent, with the message `child payload rejected by the database`, which keeps the registration's reply channel, and drops the prepared children;
- it puts every event of the round back at the front of its buffer, in the original order. The next round plans them in its own DB transaction.

A round carries at most one child set, so the culprit is unambiguous. Only errors that the server reports before COMMIT qualify; a failed or ambiguous COMMIT stays fatal. This turns a crash loop (a deterministic re-execution after every fatal restart) into a job failure.

**Outputs too large for one statement.** A job's outputs are written by one UPDATE, so they must fit in one statement: at most `max_allowed_packet` − 64 KiB. Each report's outputs are bounded at 4 MiB, but a job with many output tasks can exceed that size in total. The round's DB write checks the size before it sends any statement. When a job's outputs are too large, the committer handles it as a rejected child payload: it replaces that job's `RegularTasksDone` with a regular-lane `TerminalFailure` of the same job, keeps the event's reply channel, and puts every event of the round back at the front of its buffer. The job fails instead of storage shutting down and failing again after every restart.

## 5.7 Adaptive size

- **At low load a round holds one event.** The committer wakes as soon as one event arrives, so the latency of an event is one DB transaction.
- **Under a burst, rounds grow by themselves.** The events that arrive during one DB transaction form the next round: with 64 concurrent reporters in one tree, a round held 62.7 events on average (DR-A3), and with 1,000 reporters 200 events (P-B4).
- **Different trees proceed in parallel.** Each tree has its own committer and uses at most one pool connection, so T busy trees use at most min(T, pool size) connections.

---

# 6. Task-level work and publication

## 6.1 Two kinds of work

Every RPC does one of two kinds of work, or both:

- **Task-level work** changes a task, not a job: an instance is registered; a task succeeds but is not its job's last regular task; a task fails and has a retry left. It runs under the job's **read** lock and the task's lock, writes no DB row, and produces no event.
- **A job-level transition becomes an event** for the job's tree (§3.0). The RPC then waits until the tree's committer has written the transition to the DB and applied it to the cache.

| RPC (gRPC service) | Event | When |
| --- | --- | --- |
| `RegisterJob` (JobOrchestration) | never | Creates a tree (§3.1). |
| `StartJob` | always: `Start` | A non-root id is rejected first. |
| `CancelJob` | for a cached root: `CancelRoot` | A non-root id is INVALID_ARGUMENT. An evicted terminal root is answered from the DB. |
| `GetJobState`, `GetJobOutputs`, `GetJobError` | never | Read the JCB under its read lock, or the DB on a cache miss. |
| `RegisterTaskInstance` (TaskInstanceManagement) | never | Task-level: registers the instance in the TCB and in the instance pool. |
| `ReportTaskSuccess`, regular task | sometimes: `RegularTasksDone` | Only for the job's last regular task. If the job's tasks prepared children, the event is a registration. |
| `ReportTaskSuccess`, commit task | always: `CommitDone` |  |
| `ReportTaskSuccess`, cleanup task | always: `CleanupDone` |  |
| `ReportTaskFailure`, any lane | sometimes: `TerminalFailure` | Only when the task has no retry left. Otherwise the retry is re-enqueued: task-level. |
| `PollReadyTasks`, `PollReadyCommitTasks`, `PollReadyCleanupTasks` (InboundQueue) | never | Drain the lanes without touching the job cache. |
| Resource-group, EM-liveness, scheduler-registration and session RPCs | never |  |

A success report goes to the regular, commit or cleanup path according to its task id.

## 6.2 Task-level work

**A task success: the task-level step**, under the job's read lock, after the state check for `Running`:

1. **The task's own change**, under its lock: the instance and terminal checks (§8.5), the move to `Succeeded`, the output writes, and the prepared children, if any. Then each successor's count of unfinished parents is decremented under the successor's lock; the successors that reach 0 become `Ready`.
2. **The job's counter of unfinished tasks is decremented**, with acquire-release ordering. Exactly one reporter sees it reach 0 (§8.8 (e)).
3. **Not the last task:** the job lock is released, then the ready successors are sent into the task lane.
4. **The last task:** the job lock is released and `RegularTasksDone` is submitted, with no await in between.

**A task failure**, under the job's read lock, after the state check for the lane's state (`Running`, `CommitReady` or `CleanupReady`):

- **A retry left:** the task goes back to `Ready`, or stays `Running` while another instance lives. The job lock is released, then the task is re-enqueued into its lane.
- **No retry left:** the task is `Failed`, the job lock is released and `TerminalFailure` is submitted. The job's fate is decided by the planner's lane check (§3.5).

**A commit or cleanup success** is decided under the job's read lock, after the state check for `CommitReady` or `CleanupReady`, by the task's own checks; then `CommitDone` or `CleanupDone` is submitted.

**Instance creation**, under the job's read lock, after the state check for the lane's state:

- allocate an instance id; register the instance in the task, which reads the task's inputs; for a commit task, read the job's outputs before registering;
- send the instance to the instance pool, still under the read lock. This bounded send is the one remaining channel wait under a job lock (§6.5).

**The instance pool** is an actor fed by a bounded channel (128 messages by default). It tracks registered instances for timeouts and dead EMs. For an EM it has not seen, it reads the EM's liveness from the DB; for a dead EM or an expired instance it removes the instance from its task and re-enqueues the task into a lane. It takes task locks one at a time and never a job lock.

## 6.3 Spawned handler bodies and the point of no return

**Why.** A gRPC handler runs inline in the RPC future, and the HTTP/2 server drops that future on a stream reset, a closed connection or a `grpc-timeout`. A body that is dropped half-way strands its job: for example, a task success that marked its task `Succeeded` but never decremented the job's counter of unfinished tasks leaves the job `Running` forever, with cache and DB in agreement, so nothing detects it. In a tree, the job's `BlockingOnChildren` ancestors would never unblock either, while every invariant still holds.

Four mechanisms make drops and partial failures harmless:

1. **Every handler body that mutates the cache or the DB runs in a spawned task:** `RegisterJob`, `StartJob`, `CancelJob`, task-instance creation, and the regular, commit and cleanup task successes and failures. The task runs in the runtime's task tracker, and the RPC awaits only its result, raced against the service token. A dropped RPC future drops only that wait; the body runs to completion. One spawn and join costs 268 ns (DR-B3), about 0.03 % of a 1 ms DB transaction.
2. **The transition runs in the committer**, a long-running spawned task. Dropping a reply wait does not cancel it.
3. **Abnormal committer exits are fatal and wake every waiter** (§9.6).
4. **The point of no return.** A body's first cache or DB mutation is its point of no return. From there until the change is complete, or its event is handed to the committer, the point-of-no-return guard is armed. An error or a panic while it is armed shuts the service down fatally; the restart recovers from the DB, which never saw the partial change. During an orderly shutdown, an error is answered UNAVAILABLE instead; a panic is always fatal.

**The armed windows.**

| Body | Armed at | Disarmed after |
| --- | --- | --- |
| `RegisterJob` | the root INSERT | the committer's spawn |
| Task success | the task's move to `Succeeded` | the successors' publication, or the submit |
| Commit or cleanup success | the termination task's success | the submit |
| Task failure | the task's failure | the retry re-enqueue, or the submit |
| Instance creation | the task's registration of the instance | the instance pool send |

**The rule: whatever a client, an EM or a task's output can cause is checked before the first mutation.** Only internal invariants may fail inside an armed window; otherwise a deterministic bad input would crash the service again on every re-execution. Examples:

- before a regular task is marked `Succeeded`, the report's output count is checked, and a mismatch becomes a task failure, like a child-limit violation (§5.5);
- stale reports (an unknown instance, a terminal task), a missing job, validation and limit errors are returned before any mutation;
- instance creation reads the task's inputs, and for a commit task the job's outputs, before it registers the instance.

The submit stays synchronous: no await lies between deciding that a job reached a tree event and enqueuing it.

## 6.4 Publication through the unbounded inbound queue

**Publications are hints, so they never hold up a tree, a lock holder or an RPC.**

- **The inbound queue's three lanes are unbounded:** task, commit and cleanup. There is no lane-capacity setting.
- **No send ever waits.** Every producer sends directly into its lane, with no task in between:
    - the committer, after the reply (step (8) of §5.1);
    - a task success's ready successors, after the job lock is released;
    - the retry re-enqueue of a task failure, after the job lock is released;
    - the resend of ready work, per job after the job lock is released;
    - the instance pool's re-enqueue of timed-out and orphaned instances.
    
    A scheduler that stops draining a lane delays only the delivery of hints: never a reply, an apply, a job lock holder, the instance pool, or another tree.
    
- **Memory stays bounded by the work that storage holds.** An entry is one ready task: resource group, job id and task index, about 32 bytes.
    - A task gets an entry when it becomes `Ready`: at job start or child registration, when its last input arrives, or when a failed or lost instance is re-enqueued. The last two need an instance, which means that the scheduler took the previous entry first. So each task has at most one entry queued.
    - The only duplicates come from the resend of ready work after a scheduler re-registers, which adds one entry per ready task each time.
    - A lane therefore holds at most (the ready tasks of the cached jobs) × (1 + the scheduler re-registrations before it drains the lane) entries, each far smaller than the TCB it refers to.
    - Nothing bounds the cached jobs themselves. A hard limit belongs in admission control on `RegisterJob`, not in the queue (Q13).
- **A hint follows the state it refers to** (C11). The committer publishes after the apply, and a task success after the task's state change, so a hint never reaches the scheduler before the cache shows the state it announces.
- **Stale hints are harmless** (C13). A hint for work that has moved on is rejected when an instance is created for it, and the EM drops the assignment.
- **At shutdown** the queued entries are dropped. The resend of ready work at the next start regenerates them.

## 6.5 The stall chain and why unbounded lanes remove it

Instance creation holds a job read lock across its send to the instance pool, a bounded channel of 128 messages. tokio's `RwLock` is write-preferring, so a committer apply queued behind such a reader stalls the tree's committer until the reader's send completes. With bounded lanes, that wait would have no finite bound:

1. The scheduler stops draining a lane, for example a small cleanup lane after a large cancel.
2. The instance pool re-enqueues an expired instance into that full lane, and waits.
3. The pool's 128-message channel fills with registrations.
4. An instance creation for job j waits for channel space while it holds j's read lock.
5. The committer's apply of j waits for that reader, and so does every later reader of j.
6. The committer serializes its tree, so every job of the tree stops, a cancel included, until the scheduler drains the lane.

**Unbounded lanes cut the chain at step 2.** The instance pool never waits on a lane, so it keeps processing its channel, and a reader's pool send waits only for the pool's own work ahead of it: in-memory bookkeeping and, for an EM it has not seen, one DB read. There is no wait-for cycle either: the pool takes task locks but no job lock and nothing the committer holds. The wait is bounded by the pool's queue, not by the scheduler. Gate H13 checks it with a stalled scheduler and expiring instances.

---

# 7. The job cache contract

I1-I6 (§2.9) describe the tree. This chapter states what the job cache itself guarantees to the code that reads or changes it: the RPC handler bodies, the scheduler path and the committer.

## 7.1 When each guarantee holds

Each invariant below says when it holds:

- **always**;
- **at rest**, that is, while no round of the tree is in flight;
- **eventually**, for liveness properties.

Each row names what enforces it and what checks it. A change to an enforcement point must update its row.

## 7.2 Invariants C1-C15

| # | Invariant | Holds | Enforced by | Checked by |
| --- | --- | --- | --- | --- |
| C1 | **Membership.** Every non-terminal job of the session is in the job cache, from its registration or recovery until it becomes terminal. A terminal job stays for at least the GC retention (`terminated_job_retention_sec`, 300 s by default), then is evicted. | always | `RegisterJob` and a registration's apply step insert before the reply; recovery loads every non-terminal row before serving; the GC accepts only jobs that a round made terminal (§3.8) | Cache audit (§7.5) |
| C2 | **Identity.** At most one JCB per job id for the session. A JCB is never replaced, and never brought back after eviction; a miss is answered from the DB. | always | The job cache treats an insert of an existing id as fatal; job ids are never reused | Unit tests |
| C3 | **Single writer.** A cached job state changes only in the committer's apply step, under that JCB's write lock. | always | The one state-changing operation is private to the cache and used only by the apply step (§5.1) | Unit tests; a type-level restriction is possible |
| C4 | **The cache is never ahead of the DB.** §7.3 gives the current version, and §7.4 a future one. | always | §7.3 | Cache audit; divergence tests |
| C5 | **Job states move forward only,** along planned edges, and terminal states are final. Each operation checks the state it needs and answers stale otherwise. | always | The state checks (§8.4); the planner's lane checks | Planner property tests |
| C6 | **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new instance, and an unknown instance is rejected. | always | The task checks under the task's lock: unknown instance, terminal task (§8.5) | Straggler and duplicate-report tests |
| C7 | **Counters match the tasks.** The job's counter of unfinished tasks equals its regular tasks that have not succeeded, and each task's count of unfinished parents equals its predecessors that have not succeeded. Exactly one reporter sees the job's count reach 0. | always | The task locks; the acquire-release decrement of the job's counter (§8.8 (e)) | Sibling-completion concurrency tests; cache audit |
| C8 | **Outputs are written once,** then never change, and are read only after every regular task succeeded. | always | Write-once output slots; the output count is checked before the task is marked `Succeeded` (§6.3) | Unit tests |
| C9 | **Bounds.** Live instances per task ≤ the task's instance limit; retries ≤ the task's retry limit; a round ≤ 256 events and 16 MiB of payload, with one child set at most. | always | The instance pool, the retry counter, the planner's caps (§5.2) | Unit and property tests |
| C10 | **The committer state matches the cache.** The tree structure holds exactly the tree's non-terminal jobs, and every counter of active children equals the parent's active children (I2, I5). | at rest | The committer owns its state and changes it only in the apply step | The invariant check after every round in debug and test builds; cache audit |
| C11 | **A hint follows the state it refers to.** Ready work is published only after the cache shows that state. | always | Publication after the apply (step (8) of §5.1), or after the task's state change for task-level work (§6.2) | Ordering tests |
| C12 | **No ready work is lost.** Every ready task of a `Running` job, and every `CommitReady` or `CleanupReady` job, has a lane entry or a live instance, or is regenerated by the resend of ready work. | eventually | Publication on every move to `Ready`; the pool's re-enqueue of timed-out and orphaned instances; the resend at startup and after a scheduler re-registers; unbounded lanes, which never refuse an entry (§6.4) | Stalled-scheduler and restart tests |
| C13 | **Stale hints are harmless.** A hint for work that has moved on is rejected when an instance is created for it. | always | The state checks and the task checks | Race tests (§8.8) |
| C14 | **All or nothing per handler.** A handler body either completes its cache change, and submits its event if it has one, or the service shuts down fatally. A dropped RPC cannot interrupt it. | always | Spawned handler bodies; the point-of-no-return guard; the committer's poison on abnormal exit (§6.3, §9.6) | Fault-injection hooks |
| C15 | **One session.** The cache belongs to one storage session. RPCs from a stale session are rejected, and a superseded process cannot write the DB. | always | The session check on every task-instance RPC; the session fence (§9.2) | Fence tests |

## 7.3 C4: the cache is never ahead of the DB

This is the current design.

- **At rest,** every cached job state equals its row (I5).
- **During a round,** the DB may be ahead of the cache between COMMIT and the end of the apply step. The cache is never ahead of the DB.
- **Enforced by:**
    - the apply step runs only after COMMIT, and replies and publications come after the apply step (§5.1);
    - the exact from-state guards make any divergence fatal (§5.6);
    - a failed round poisons the service, and the restart rebuilds the cache from the DB (§9.6).
- **What the rest of the design relies on:**
    - a client never reads a state that the DB does not have;
    - a crash never leaves anything in the cache that the restart would have to forget;
    - a hint never refers to a job whose row does not exist.

## 7.4 C4, future version: provisional state ahead of the DB

This relaxation is future work (§13.2) and not part of the current design. It would let a round publish part of its plan before COMMIT, so that a new child's tasks can be scheduled while the registration commits. That removes one DB transaction from the parent-to-child latency: 1.8-2.0 ms per hop with small payloads (P-B2), where the child-insert DB transaction alone takes about 0.9 ms p50 (O-S10), and more with large child payloads. C4 would split in two:

- **C4a: the committed view is never ahead of the DB.** This covers client reads (state, outputs, errors), replies, cache GC, and commit and cleanup tasks. Every caller is still answered only after COMMIT.
- **C4b: provisional state may be ahead of the DB, for the round in flight only.** Only the new children's JCBs and their ready regular tasks may be provisional; the root's ready tasks on `Start` could follow the same rules. Conditions:
    1. **Hidden.** A provisional JCB is marked as such, hidden from client reads and never enqueued for GC.
    2. **Nothing durable depends on it.** Events raised from provisional state, for example a provisional child's task finishing, go to the same tree's committer and queue behind the round in flight, so they are planned only after it commits.
    3. **Committed by the normal apply.** The apply step after COMMIT turns provisional state into committed state.
    4. **A failed or ambiguous COMMIT is fatal,** so provisional state never outlives a failed round. The restart rebuilds the cache from the DB, where it never existed. The parent is still `Running`, re-executes and re-creates its children; the tasks that ran early become re-executions, the same class as after a storage crash.
    5. **Only rounds that cannot fail on their payload.** Early publication applies only to rounds whose writes cannot hit a deterministic payload error (limits checked, statements within `max_allowed_packet`). The rollback path of §5.6 cannot coexist with it.
    6. **Ids before BEGIN.** Child ids must be known before the DB transaction starts. That needs an id allocator shared by roots and children that keeps I1 (parent id < child id).
- **Never provisional:**
    - the parent's own state change, which clients can read and which would move backwards after a restart;
    - terminal states, outputs and GC;
    - commit and cleanup tasks, whose side effects depend on the final outcome;
    - the effects of a cancel or a failure.
- **Other invariants that the change touches:**
    - C1 counts committed jobs, plus provisional entries for the round in flight.
    - C10: the tree structure stays committed-only, and provisional children are tracked separately until the apply step.
    - C11: a hint may follow provisional state. A hint whose COMMIT failed dies with the process; if the scheduler already took it, instance creation rejects it after the restart.
    - I5 (§2.9), the visibility phases (§8.2) and the crash points (§9.1) each gain a provisional case.

## 7.5 Keeping the contract

- **Structure first.** Ownership (the committer owns its state and both receivers), private write paths, and the state checks as the only way to obtain a job's lock for a request turn violations into compile errors rather than test failures.
- **Fail loudly where structure cannot help.** The exact DB guards, the fatal duplicate insert, the point-of-no-return guard and the poison guard turn a violation into a restart from the DB, never into a silently wrong cache.
- **An executable audit.** Debug and test builds check I1-I4 on the tree structure after every round. A cache audit that runs at quiescent points in every MariaDB test and in the end-to-end harness checks C1, C4, C7 and C10 against the DB and the TCBs, so that any test that leaves the cache inconsistent fails, whatever it asserts itself (§12.5).

---

# 8. Consistency and locking

This chapter is the home of the consistency model and the locking scheme: what is durable and what is cached, what a reader can see, every lock and its order, and how concrete races are decided.

## 8.1 Sources of truth

| Tree state | Durable truth | Cache representation | After a restart |
| --- | --- | --- | --- |
| Job state | `jobs.state` | The JCB's state, the only cached copy, written only in the committer's apply step under that JCB's write lock | reloaded |
| Parent link, tree membership | `jobs.parent_id`, `jobs.root_id`: immutable after INSERT, both NULL for a root | The tree node's parent; the JCB's parent and its clone of the tree control block | reloaded |
| Depth | Derived: parent's depth + 1 | The tree node's depth; also stored immutably in the JCB, so that a report's depth limit can be checked before any mutation | recomputed in ascending id order |
| Has a commit or cleanup task | The task graph | The tree node's flags and the JCB's, copied from the graph when the JCB is built | recomputed from the decoded graph |
| Pending children of a `BlockingOnChildren` parent | **Not stored.** It equals the number of the parent's active children (I2). | The tree node's counter of active children | recomputed from the loaded rows |
| Cancellation or failure intent | **Not a flag.** The cancel or abort deactivates every abortable job in the same DB transaction (I4). | — | reloaded |
| Child requests before registration | **None. Volatile by design.** | Prepared children in the TCB of the task that created them | discarded: the parent is still `Running`, re-executes and re-creates them |
| A parent's outputs while it is `BlockingOnChildren` | `jobs.serialized_job_outputs`, written by the registration's DB transaction | The job's output readers, which outlive its regular tasks | reloaded |
| Error message | `jobs.error_message` | — | DB only |
| Storage session | `sessions` (the bump) and the `storage_fence` row | The process's session id | the new process bumps and fences (§9.2) |
| Task progress, retries, instance pools, publications | None | TCBs, instance pool, inbound queue | rebuilt; ready tasks resent |

## 8.2 Atomicity and visibility

**The atomicity unit is the round's one DB transaction.** Every event's plan is part of it, so each of these is atomic:

- a registration: the parent moves to `BlockingOnChildren` with its outputs, and its child set is inserted;
- a success cascade through any number of ancestors;
- a failure: the failing job and its ancestor chain become `Failed`, and every other abortable job of the tree is aborted;
- a root cancel: every abortable job of the tree is deactivated.

Applying the result to the JCBs and publishing are not part of the unit. The apply is derived work: the committer always finishes it, or the process dies and the restart rebuilds the cache from the DB (I5). A publication is a hint; a lost one is regenerated by the resend of ready work at the next start.

**Visibility during a round.** At the DB level nothing is ever half done. Inside the process, a round T passes through the phases below. Definitions:

- **Pre-state of T:** the tree's committed state that the planner reads when it plans T. For every job that T changes, it is the update's from-state, which the exact guard requires to equal the DB row at COMMIT. A tree's rounds run one after another in its single committer, so T's pre-state is the post-state of the tree's previous round.
- **Post-state of T:** the pre-state with T's plan applied: every changed job in its update's to-state with the outputs or error that the update writes, every inserted child in `Running`, the counters adjusted.
- **"The cache"** here means a job's JCB state and the task-level side effects of its apply. The committer state is private to the committer, and readers never observe it.
- **An event's pre-state is relative to the round that eventually plans it.** While the event waits in a channel or a buffer, earlier rounds of the same tree may still commit, so the state a reader sees can advance before the event's own round starts.

| Phase | DB | Cache | A concurrent reader sees |
| --- | --- | --- | --- |
| Queued | pre-state | pre-state | The pre-state. Task RPCs still validate against it. A report that T will invalidate is answered stale later, by the planner (§8.9). |
| Planned, DB transaction open | pre-state; T's rows are locked by primary key | pre-state | The pre-state. |
| Committed, applying (deepest first, root last) | post-state | Some jobs already in the post-state | For each job that T changes, its pre-state or its post-state. The apply runs deepest first, so a reader that sees a changed job's post-state also sees the post-state of every changed job deeper than it. The root is applied last when T changes it, so seeing the root's post-state means that the whole of T is applied. |
| Applied and replied, publications sent | post-state | post-state | The post-state. A publication waits in its lane until the scheduler polls it, and storage rejects a stale one when an instance is created for it. |

## 8.3 Locks and synchronization primitives

| Primitive | Kind | Guards | Users and mode |
| --- | --- | --- | --- |
| Job map | read-write lock | Which jobs are cached | Read: a lookup holds it only to find and copy the JCB reference; the resend of ready work only to copy the references. Write: inserts, a registration's child inserts, and the GC's removals. |
| Job lock | read-write lock, one per JCB | The job state, the task graph and the counter of unfinished tasks | Read, through a state check (§8.4): instance creation, task success and failure, output reads. Read without a check: state reads, the resend of ready work, the committer's collect. Write: only the committer's apply. |
| Counter of unfinished tasks | atomic counter, one per job | The job's regular tasks that have not succeeded | Decremented with acquire-release ordering by a task success, under the job's read lock (§8.8 (e)) |
| Instance-id allocator | atomic counter | The next task-instance id | Incremented in instance creation; only uniqueness matters |
| Task lock | mutex, one per TCB | The task's state, live instances and retry counter; its count of unfinished parents, successors, input readers, output writers and prepared children | Under the job lock: instance registration, success, failure (§8.5), the committer's collect of prepared children and its apply. A success also locks the task's successors. Without a job lock: the instance pool. |
| Termination-task lock | mutex, one per commit or cleanup task | The task's state, live instances and retry counter | Under the job lock: registration, success, failure, and the cancel of the commit task. Without a job lock: the instance pool. |
| Value slots | read-write lock, one per dataflow dependency | One value: a task output, which is also its consumers' input and possibly a job output | Write: the producer's output write, under the producer's task lock. Read: a consumer's input fetch at instance registration, under the consumer's task lock; the job's output reads, under the job lock. |
| Instance-pool channel | bounded channel (128 by default) to an actor that owns its entries without a lock | Registered instances, for timeouts and dead EMs | Senders: instance creation, which awaits the send under the job's read lock (§6.5). The pool reads EM liveness from the DB, takes task locks one at a time, and sends into the lanes. |
| Inbound-queue lanes | three unbounded channels | Ready work for the scheduler | Every producer sends without waiting (§6.4). Receivers: the poll RPCs, which hold no storage lock. |
| Cache-GC channel | unbounded channel to an actor that owns its expiry queue | Terminated jobs waiting for eviction | The committer enqueues; an enqueue never blocks. On expiry the actor takes the job map's write lock. |
| Scheduler-registration lock | mutex | Whether a scheduler was registered before | Held across the scheduler's DB registration; the resend it triggers runs in a detached task. |
| Service token | cancellation token, with a fatal flag | Shutdown | Cancelled on the fatal path and on a signal; every wait races it (§9.7). |
| Event channels | two unbounded channels per tree (§4.2) | The tree's events that the committer has not received yet | Every JCB sends through its tree control block; a send never waits and takes no lock. Only the tree's committer receives. |
| Committer state | owned by the committer task; no lock | The tree structure and the non-terminal JCB references | Only the tree's committer, for the tree's whole life. |
| Committer buffers | two queues local to the committer | Deferred events with their per-event inputs, and new arrivals | Only the committer. |
| Reply channel | one-shot channel per event | The event's outcome | The committer sends; the handler body awaits it, raced against the token. |
| Task tracker | the runtime's tracker of spawned tasks | Spawned handler bodies and committers | The runtime's stop waits for it (§9.7). |

**Fairness.** tokio's `RwLock` and `Mutex` are fair: waiters are served in the order they asked, and a read lock is not granted while an earlier write request waits. Three consequences matter below:

1. **A queued writer blocks every later reader.** A reader that waits while it holds a job read lock stalls the job's next writer and every request of that job that arrives after the writer.
2. **A writer cannot starve.** The committer's apply gets the job write lock once the readers that arrived before it are done.
3. **A request that arrives after a writer sees the writer's result.** Its state check runs after the writer released the lock. §8.8 relies on this repeatedly.

## 8.4 State checks

Every request that needs a job in a particular state checks it under the job's lock, after the lock is granted, and keeps the lock while it proceeds. So the check sees the state after every write granted earlier, and the state cannot change while the request holds the lock.

A failed check is one of two error classes:

- **Stale:** the request lost a race. The handlers map it to FAILED_PRECONDITION and do not stop the service.
- **Internal:** the cache is inconsistent. The handlers shut the service down fatally.

| Check | Lock | Accepts | Stale otherwise | Internal otherwise | Used by |
| --- | --- | --- | --- | --- | --- |
| Running | read | `Running` | any state but `Ready`, `BlockingOnChildren` included: `JobNoLongerRunning` | `Ready` | regular-instance creation, task success, regular-task failure |
| Commit-ready | read | `CommitReady` | terminal, `CleanupReady` or `BlockingOnChildren`: `JobNoLongerCommitReady` | `Ready`, `Running` | commit-instance creation, commit success and failure |
| Cleanup-ready | read | `CleanupReady` | terminal or `BlockingOnChildren`: `JobNoLongerCleanupReady` | `Ready`, `Running`, `CommitReady` | cleanup-instance creation, cleanup success and failure |
| Succeeded | read | `Succeeded` | any other state | — | `GetJobOutputs` |
| None | read | any state | — | — | `GetJobState`, the resend of ready work, the committer's collect |
| From-state | write | the plan's from-state | — | any other state: the cache diverged from the DB | only the committer's apply |

The read-side checks see the latest *applied* state, which may lag the DB between COMMIT and the apply (I5), but never leads it.

## 8.5 TCB states and checks

**Task states.** A task is `Pending`, `Ready`, `Running`, `Succeeded`, `Failed` (with a message) or `Cancelled`; the last three are terminal. A regular task starts `Pending` if it has parents, else `Ready`; a commit or cleanup task always starts `Ready`. `Running → Ready` happens on a retry with no other live instance, or when the instance pool removes the last instance of a dead EM.

**Per-task bookkeeping**, all under the task's lock:

- **Live instances:** the ids of the task's live instances, at most the task's instance limit (at least 1, 1 by default). An instance leaves when it succeeds or fails, or when the instance pool removes it. A report from an instance that has left is rejected.
- **Retry counter:** starts at the task's retry limit (0 by default); each failure consumes one retry if any is left.
- **Unfinished parents** (regular tasks): starts at the number of parents; each parent's success decrements it, and the task becomes `Ready` at 0.

**Operations, their checks and their awaits.** Checks run in the order listed.

| Operation | Checks, in order | Effect | Awaits while holding the task lock |
| --- | --- | --- | --- |
| Register an instance | 1. Task terminal: stale. 2. Task `Pending`: internal. 3. Instance limit reached: stale. | The instance is live; the task is `Running`. | A regular task: each input slot's read lock. |
| Succeed (regular task) | 1. Output count differs from the task's outputs: becomes a task failure. 2. Unknown instance: stale; the check removes the instance when it is live, even if a later check fails. 3. Task terminal: stale. 4. Task not `Running`: internal. After the move to `Succeeded` (the point of no return): 5. Output slot already written: internal. 6. A successor's count already 0, or the successor terminal: internal. | The task is `Succeeded`; outputs written; prepared children stored; each successor's count decremented, and the successors that reach 0 become `Ready` and are returned. | Each output slot's write lock, then each successor's task lock |
| Succeed (termination task) | Checks 2 to 4 | The task is `Succeeded` | None |
| Fail, a retry left | Checks 2 to 4, then a retry is left | The task is `Ready` if no other instance is live, else `Running`. The caller re-enqueues it. | None |
| Fail, no retry left | Checks 2 to 4, then no retry is left | The task is `Failed`, and the caller submits `TerminalFailure` | None |
| Remove an instance (instance pool) | None | Removes the instance. If the task is `Running` and has no live instance left, it goes back to `Ready`. | None |
| Cancel | None | A non-terminal task becomes `Cancelled`. A job's cancel locks each regular task in turn, then the commit task, never the cleanup task, which a `CleanupReady` job still needs. Live instances are left as they are. | None |
| Ready-task scan | None | The `Ready` regular tasks | None; one task lock at a time |
| Release the regular tasks | None; takes no task lock | Drops the job's regular tasks. The outputs and the commit and cleanup tasks stay. Tasks that instance-pool entries still reference stay alive until the pool drops those entries. | — |

Two consequences of releasing a job's regular tasks:

- **A job without regular tasks has none to look up.** That is never reached: they are released only when a job leaves `Running`, and every request that looks up a regular task first passes the `Running` check, which then fails as stale.
- **The only awaits under a task lock** are a success's output-slot write locks and successor task locks, and a registration's input-slot read locks. §8.6 shows that they cannot cycle.

## 8.6 Lock order and deadlock freedom

**Lock order.** A task may take a lock only while it holds locks that come earlier in this list:

1. **One job lock.** No code path holds two.
2. **One task or termination-task lock**, taken under the job lock, except in the instance pool, which takes it alone.
3. **Successor task locks**, taken by a success while it holds its own task lock, in successor order.
4. **Value-slot locks:** output writes under the producer's task lock, input reads under the consumer's task lock, output reads under the job lock with no task lock.
5. **The job map**, a leaf: no code path holds it together with any other lock. A lookup copies the JCB reference and releases the map before the caller takes the job lock; the resend of ready work copies the references and releases it; the committer inserts child JCBs after it has released every job lock.

The committer state and the event channels are not locks: the committer owns its state, and a channel send never waits.

**Rules.**

- Never two job locks at once.
- Never a job lock across DB I/O, a job-map wait, a lane send or a reply wait. A body submits only after it has released its job lock, so its reply wait holds no job lock.
- The only channel wait under a job lock is the instance-pool send in instance creation, which is bounded by the pool's own work (§6.5).

**Why successor nesting cannot cycle.** A task graph is built from the highest task index down, and a task requires every successor to exist already. So every successor has a larger index than its parent, and a success, which locks its own task and then its successors, always takes task locks in increasing index order. Two successes that share a successor serialize on its lock; the successor's own operations lock only larger indices.

| Lock | Held across | Never held across |
| --- | --- | --- |
| Job map, read | One lookup and the reference copy, or the copy of all references | Any job lock, any channel send |
| Job map, write | One insert, a registration's child inserts, or one GC removal batch | Any job lock |
| Job, read | The state check, task operations, value-slot reads, the counter decrement, and, in instance creation, the instance-pool send | The job map lock, a lane send, DB I/O, another job lock, a reply wait |
| Job, write | One job's apply: the state, the task cancels, dropping prepared children, releasing the regular tasks. Only the committer takes it. | DB I/O, another job lock, the job map lock, any channel send |
| Task | One task operation, with its value-slot locks and successor task locks | A job lock, the job map lock, any channel send |
| Termination task | One operation, with no inner await | Everything |
| Value slot | One read or write | Everything |
| DB row locks | Until COMMIT, taken with no job lock | — |
| Fence row S lock | Until COMMIT, or for the one fenced statement | — |
| Scheduler-registration lock | The scheduler's DB registration | Any job or job map lock |

**In-process deadlock freedom.**

- **Every lock is taken in the order above.** No task requests a lock while it holds a later one, and successor locks follow increasing task indices, so no cycle of lock waits exists.
- **No job lock is held across a DB call, a job-map wait or a channel send,** except the instance-pool send. The instance pool takes no job lock and nothing the committer holds, and it never waits on a lane.
- **The committer's job write waits only for job readers.** No reader waits for anything the committer holds: readers never reach the committer state, their sends never wait, and they await the reply only after releasing their job lock.
- **The committer waits only for the next event, holding no lock,** or, during a round, for one job lock, a pool connection or the job map's write lock, never for two at once.

## 8.7 Lock sequences per operation

Every operation follows the lock order and rules of §8.6: a request takes its job's lock, then the task locks it needs, releases the job lock before any send or reply wait, and a round takes one job lock at a time. The step-by-step lock sequence of each RPC, of the resend, of `RegisterJob`, of the instance pool and of a round is in Migration and PR plan, §6.6.

## 8.8 Race resolution, worked examples

Each example lists the interleaving and names the lock or the check that decides it. "Stale" means that the caller gets FAILED_PRECONDITION. The EM drops a report or an assignment that storage rejects that way.

**(a) A straggler fails the last task's instance after the task succeeded.** Job J is a plain job, `Running`. Its last regular task T succeeded through instance i1. A failure report for T arrives, from i1 itself (a duplicate or late report) or from a second instance i2 (possible when T's instance limit is at least 2).

1. **Before the success is applied.** This covers the task-level step, the channel, and the success's round until its apply is granted J's write lock. J's cached state is still `Running`.
    1. The failure report takes J's read lock; the `Running` check passes.
    2. It takes T's lock. For i1, the instance check fails, because the success removed i1: stale. For i2, the instance check removes i2, then the terminal check fails because T is `Succeeded`: stale.
    3. The retry logic never runs, because these checks come first. The instance pool drops i2's entry at its next pass, because T is terminal.
    4. T stays `Succeeded`, J is unaffected, the success's round proceeds, and the failure report gets FAILED_PRECONDITION.
2. **Once the apply has requested J's write lock.** The failure report's read request queues behind the apply (fairness), so it is decided as in the next case.
3. **After the apply.** J is `CommitReady` or `Succeeded`. The `Running` check fails with `JobNoLongerRunning`, stale, before any task is touched. This matters because J's regular tasks are already released.

**(b) A `CancelJob` concurrent with a plain job's last task.** J is a plain job, `Running`, with a commit task. Its last task T is finishing, and a client cancels J.

1. **The cancel is applied before the task-level step.** The apply sets J to `CleanupReady` or `Cancelled`, cancels T (its live instance is left as it is) and releases J's regular tasks. The success report's `Running` check fails with `JobNoLongerRunning`, stale. The instance pool drops the instance's entry at its next pass.
2. **The cancel has committed but is not yet applied when the task-level step runs.**
    1. If the task-level step holds J's read lock first, the cancel's apply waits for it.
    2. The task-level step completes: T is `Succeeded`, J's counter reaches 0, the lock is released, and `RegularTasksDone(J)` is submitted. It queues behind the cancel's round, which is still running in the tree's one committer.
    3. The apply sets J to `CleanupReady` or `Cancelled`; T, already `Succeeded`, stays so; the commit task is cancelled. The cancel is answered.
    4. The next round plans `RegularTasksDone(J)` against J's cancelled state. It needs `Running`, so the event is stale and nothing is written ((f) below).
    5. If the task-level step asked for the read lock after the apply asked for the write lock, it waits and then fails the `Running` check, as in case 1.
3. **Both events in the same round.** `CancelRoot` is planned first (§5.2); `RegularTasksDone(J)` is stale. The DB transaction holds only the cancel.
4. **The cancel arrives while the success's round runs.**
    1. The cancel waits in the fast-forward channel.
    2. The success's round commits J as `CommitReady`, applies it, answers the report and publishes J's commit task.
    3. The next round plans `CancelRoot` against a `CommitReady` root: `CleanupReady` if J has a cleanup task, otherwise `Cancelled`. The apply cancels the commit task and releases J's regular tasks.
    4. The fate of J's commit task depends on how far it got:
        - **Queued in the lane, not yet dispatched:** its instance registration fails the commit-ready check with `JobNoLongerCommitReady`, stale, and the EM drops the assignment.
        - **Already running:** it is not preempted. Its success report fails the commit-ready check, stale, and its result is discarded. If J has a cleanup task, that task may run while the late commit still runs: the cancel semantics of a `CommitReady` root (§2.5); skipping mid-commit jobs applies to non-roots only.
        - **Already finished**, with `CommitDone(J)` applied: J is `Succeeded`, and the cancel is stale (`JobAlreadyTerminated`).
        - **`CommitDone(J)` queued in the same round as the cancel:** the cancel is planned first, and `CommitDone` is stale.

**(c) Instance registration versus a cancel.**

1. **Registration first.** The registration holds J's read lock from its state check to the end of its instance-pool send. The cancel's apply waits for it, then cancels the task.
2. **The new instance is not stopped.** It runs on its EM, because executors are not preempted. Its report fails the `Running` check (`JobNoLongerRunning`, stale), and the instance pool drops its entry at the next pass.
3. **Cancel first.** The registration's `Running` check fails with `JobNoLongerRunning`, stale, and the EM drops the assignment. A registration that asks for the lock while the cancel's write request is queued waits, then fails the same way.
4. **The commit-to-apply window.** The cancel can commit before the registration's read lock while the cache still shows `Running` (I5). The registration then succeeds, and the case is "registration first".
5. **Termination tasks** behave the same way with the commit-ready check. A cleanup registration never conflicts with a cancel, because the cancel is what creates the cleanup work.

**(d) A retry re-enqueue versus a cancel or an abort.**

1. A failure with a retry left leaves the task `Ready` or `Running`. The job lock is released first, and the entry goes into the unbounded lane, so the cancel's apply never waits for a lane.
2. The cancel then cancels the task.
3. When the stale entry is dispatched, the registration fails the `Running` check (`JobNoLongerRunning`) and the EM drops the assignment.
4. If the entry is dispatched before the cancel is applied, a new instance may register and run. That is case (c).
5. An abort caused by a failure elsewhere in the tree behaves exactly like a cancel. So does the instance pool's own re-enqueue after a soft timeout or an EM death.

**(e) Two siblings' last successes race on the job's counter of unfinished tasks.** J has two regular tasks left, X and Y, neither a successor of the other. Their success reports run concurrently.

1. **Both take J's read lock**, which is shared.
2. **Each succeeds its own task under its own lock.** If X and Y share a successor S, they serialize on S's lock; the second makes S `Ready`. S is then still unfinished, so neither X nor Y is the job's last task.
3. **Each decrements J's counter.** Read-modify-write operations on one atomic variable are totally ordered, and each reads the value that the previous one wrote, whatever memory ordering is requested. So one decrement sees 2 and the other 1: exactly one task is last.
4. **Visibility needs acquire-release ordering.** The last task submits without taking J's write lock, and the committer collects under a read lock, which does not wait for the other sibling's read lock. So the decrement uses acquire-release ordering:
    - each decrement releases its task's task-level step;
    - the decrement that reaches 0 acquires all of them, because read-modify-write operations extend the release sequence;
    - every sibling's task success, output writes and prepared children therefore happen before the submit, and the channel carries that order to the committer's collect: a send happens before the receive that takes it.
    
    The decrement costs 6.5 ns with either ordering (DR-B3).
    
5. **A task whose success made successors ready cannot be the last.** If the counter reached 0 in that case, the task graph would be corrupted, which is an internal error.

**(f) A submit that lands after a cancel or an abort has committed.** An event is checked when the committer plans it, not when it is submitted.

1. **The planner checks each event against the overlay:** the job's state in the tree structure, updated by the round's earlier events. `RegularTasksDone` needs `Running`; `CommitDone` needs `CommitReady`; `CleanupDone` needs `CleanupReady`; `TerminalFailure` needs the state of its lane; `Start` needs `Ready`; `CancelRoot` is stale for a `CleanupReady` or terminal root.
2. **A failed check writes nothing.** The event is answered stale, and the job's prepared children are dropped.
3. **The check cannot miss a committed transition.** Cached job states, and the tree structure's copies of them, change only in the apply step, and the tree's one committer applies round N before it plans round N+1. So every round sees the post-state of the previous one.
4. **A submit to a tree whose committer has exited** fails to send and is answered at once (§3.7).

## 8.9 Stale, duplicate and late reports

| Case | Rejected by |
| --- | --- |
| Old storage session (RPC) | The session check: NOT_FOUND |
| Old storage process still running (its DB write) | The fence: a fenced error, fatal for the **old** process (§9.2) |
| Duplicate or removed instance, or another instance of an already terminal task | The task checks (§8.5): unknown instance or terminal task. They run before any prepared child is stored. |
| Report for a job that an applied round made inactive (aborted sibling, cancelled descendant) | The state checks (§8.4), as stale |
| The same report between that round's COMMIT and its apply | The JCB still shows the pre-state, so the report passes the state check. A task check rejects it, or the planner answers its event stale (§8.8 (f)). |
| Event queued before an abort or a cancel in the same round | The planner answers stale; the job's prepared children are dropped. |
| Terminal failure racing an abort | `TerminalFailure` is planned only if the job's state matches its lane (§3.5); otherwise stale. |
| Report for an evicted (terminal) job | `JobNotFound`, mapped to FAILED_PRECONDITION |
| External job RPC on a non-root id | INVALID_ARGUMENT (§2.8) |
| Any event for a tree whose committer has exited | The submit fails and is answered at once: the stale error for the job's terminal state after a quiescent exit, or UNAVAILABLE while the service shuts down (§3.7) |

Every "lost the race" outcome is stale, which the handlers map to FAILED_PRECONDITION without stopping the service. Anything raised from the DB on a transition path is fatal (§9.5).

## 8.10 DB deadlock freedom

- **A tree's rows are written only by its committer** (I6), so two DB transactions never write the same job row concurrently.
- **Every UPDATE is a primary-key access** (`FORCE INDEX (PRIMARY)`, `WHERE id IN (…)`), so it takes record locks on the rows it changes only, and no range or next-key locks on `job_state`.
- **Child INSERTs take insert-intention locks at the end of the primary key**, which no record lock blocks. The foreign-key check on `resource_group_id` takes an S lock on the resource-group row, as a root INSERT does.
- **The fence is a record S lock on one row.** The only X request on that row is the startup bump, which holds nothing else (§9.2).
- **No DB transaction runs while a job lock is held** (§8.6), so a DB lock wait can never be part of an in-process wait cycle.

Measured: 0 deadlocks in 120 s of mixed stress on `mariadb:10.11.16` with the primary-key hint, 2 without it (DR-A10). This is why there is no deadlock retry loop (§9.5).

---

# 9. Fault tolerance

## 9.1 Crash points

Every multi-job change commits in one DB transaction, so every durable state satisfies I1-I4, and a restart only rebuilds the cache. "Lost" below means volatile state that is regenerated.

| Flow | Crash point | Durable | Lost | Result after the restart |
| --- | --- | --- | --- | --- |
| Registration | prepared children stored in TCBs | parent `Running` | TCB progress, prepared children | the parent re-executes from scratch and re-creates the same children (determinism) |
|  | DB transaction open, before COMMIT | parent `Running` (InnoDB rolls back) | the same | the same |
|  | COMMIT acknowledgement lost (ambiguous) | either outcome | — | fatal, restart, then whichever outcome is durable; both satisfy I1-I4 |
|  | after COMMIT, before the apply, the map insert or the publication | parent `BlockingOnChildren` with outputs; the children `Running` | JCBs, publications | the parent is recovered as `BlockingOnChildren` (its counter recomputed, no regular tasks); the children are recovered `Running` and their tasks resent |
| Completion (several in one round) | before COMMIT | every row of the round unchanged | progress | each job re-executes, or re-runs its commit task |
|  | after COMMIT | every row of the round, cascades included | the apply, commit publications | counters recomputed from the rows; `CommitReady` ancestors' commits resent. Nothing to resume. |
| Commit task | success reported, before COMMIT | the job `CommitReady` | — | the commit re-runs (commit tasks are idempotent) |
| Failure | before COMMIT | the job `Running` or `CommitReady` | retry counters | the job re-executes; its retries reset (Q10) |
|  | after COMMIT | the job and its chain `Failed`; the rest `CleanupReady` or `Cancelled`; skipped `CommitReady` jobs intact | the apply, cleanup publications | `CleanupReady` jobs get their cleanups resent; skipped `CommitReady` jobs get their commits resent |
| Cancel | before COMMIT | the tree intact | — | the tree is recovered; the client's retry cancels it |
|  | after COMMIT | the tree deactivated | the apply | as the failure row; a retry gets `JobCancellationAlreadyRequested` or `JobAlreadyTerminated` |
| Cleanup task | done, before COMMIT | the job `CleanupReady` | — | the cleanup re-runs (cleanup tasks are idempotent) |
| Any | after the apply, before publication or GC enqueue | — | queue entries | the resend of ready work at startup; terminal jobs are not loaded |
| Recovery or repair | a second crash at any point | — | — | every repair is one idempotent DB transaction per tree; recovery starts over |
| Any | RPC future dropped anywhere | — | — | nothing: the handler body and the committer are spawned tasks (§6.3) |
| Any | fatal error (a DB error, a pool-acquire timeout, a confirmed divergence, a panic) with waiters queued | whatever committed | queued events | every waiter is woken (§9.6), and the process exits non-zero within the shutdown deadline; the restart re-derives everything, and EMs re-report or re-execute |
| Any | the old process keeps running (rolling update, partition) | its writes that committed **before** the fence bump | — | the new process recovers after the bump and sees them; later old-process writes fail at the fence, and the old process exits non-zero |
| Any | the old process dies or is partitioned in the middle of a DB transaction (orphaned server connection) | nothing of that DB transaction | — | the bump kills the orphan's connection, InnoDB rolls it back, and the new process starts within seconds (§9.2) |

## 9.2 The session fence

**Problem.** Every storage process bumps the session at startup with `INSERT INTO sessions () VALUES ()`, and the session check of a task-instance RPC compares the request's session only with the serving process's own id. Without more, a superseded process keeps accepting its old cohort and keeps committing after its replacement has rebuilt its cache from the DB. In the benchmark's zombie scenario (an old process's DB transaction commits after the new process rebuilt its cache), every emulated mechanism without exact guards left the cache stuck behind the DB in 35-42 of 60 trials; this design's SQL detected the zombie by its exact guards, but 6-7 of 60 trials still died at startup (DR-A9b). The fence removes both outcomes.

**The fence row.** `storage_fence` holds one row per storage deployment, keyed by a fence id, with the session id of the newest storage process of that deployment that has completed its startup bump. Production uses fence id 0; tests give each storage service its own fence id so that several can share one database. Every write to `jobs` takes a shared lock on that row and checks that it holds the writer's own session id.

**Every write carries the fence.**

- **A write that is one statement carries the fence inside that statement** (the default, `runtime.db.fence_in_write_statement: true`):
    - **`RegisterJob`** is one autocommit INSERT whose `resource_group_id` value is the subquery `(SELECT ? FROM storage_fence WHERE id = ? AND session_id = ? LOCK IN SHARE MODE)`. A stale session makes the subquery NULL, and MariaDB rejects the row with errno 1048 (column cannot be NULL).
    - **A single-row transition** is one guarded UPDATE with `AND EXISTS (SELECT 1 FROM storage_fence WHERE id = ? AND session_id = ? LOCK IN SHARE MODE)`. A stale session matches 0 rows.
- **A multi-job round** runs BEGIN, then `SELECT session_id FROM storage_fence WHERE id = :fence_id LOCK IN SHARE MODE`, which must return the process's own session id, then its statements and COMMIT. A mismatch rolls back with a fenced error.
- **Telling a fenced write from a guard miss.** On 0 matched rows or errno 1048, an autocommit probe reads the fence row on the same connection. Another session's id means a fenced error. The writer's own id means a guard miss: the cache diverged from the DB. A missing fence row counts as a divergence too. Both errors are fatal.

§10.3 gives the statements in full.

**The bump.** At startup, after the session INSERT and before recovery, the new process bumps the fence on a dedicated connection A:

```sql
SET SESSION innodb_lock_wait_timeout = 5;                                                       -- connection A only
SELECT CONNECTION_ID();                                                                         -- :a
UPDATE `storage_fence` SET `session_id` = GREATEST(`session_id`, :new_session) WHERE `id` = :fence_id;  -- autocommit; X lock
```

**Orphaned holders are killed, not waited for.** A writing DB transaction holds the fence S lock until COMMIT, across several statements. If the old process dies or is partitioned in the middle of a DB transaction and its FIN is lost, MariaDB keeps that DB transaction and its S lock until `wait_timeout` or TCP keepalive reaps the connection. Waiting would turn one crash into a long outage. So while A's UPDATE waits, a second connection starts 1 s after it and, every second until A finishes, kills the connections that block A:

```sql
SELECT b.trx_mysql_thread_id
  FROM information_schema.INNODB_LOCK_WAITS w
  JOIN information_schema.INNODB_TRX r ON r.trx_id = w.requesting_trx_id
  JOIN information_schema.INNODB_TRX b ON b.trx_id = w.blocking_trx_id
 WHERE r.trx_mysql_thread_id = :a;
KILL CONNECTION :blocker;                                                                       -- for each row
```

- If A still gets error 1205 (lock-wait timeout), the bump is retried, at most 5 attempts in all, before startup fails. The 5 s timeout is the backstop; the normal orphan case ends after about 1 s.
- **Privileges.** Reading `INNODB_TRX` and `INNODB_LOCK_WAITS` needs the `PROCESS` privilege (Q11). Killing a connection of the same DB user needs nothing more. The storage service uses one DB user.
- **Defence in depth.** Every storage connection sets a session `wait_timeout` of 900 s when it opens. The pool does not ping a connection on checkout (`runtime.db.pool.test_before_acquire: false`), so it caps a connection's lifetime at 300 s; a connection's server-side idle time then stays below 600 s, under the 900 s `wait_timeout`. The deployment should enable server-side TCP keepalive. An orphan is then reaped even without a KILL.
- **Liveness.** Gate H14 partitions a committer from MariaDB in the middle of a DB transaction and restarts storage; the new process must serve within 10 s.

**Why it is correct.**

- **(a) A bump waits for every in-flight write.** Every fenced form, the single statements and the transaction, holds the fence S lock until its commit, at REPEATABLE READ and at READ COMMITTED (O-S3). The bump's X request therefore waits for each of them, and every old-process write that passed the fence commits **before** the new process reads the DB for recovery.
- **(b) A write that starts after the bump writes nothing.** A locking read is a current read at any isolation level, so it sees the new session id: the INSERT gets errno 1048, the single-row UPDATE matches 0 rows, and the transaction form fails with a fenced error. With `innodb_snapshot_isolation` on, every form gets errno 1020 instead, which is fatal for the old process as well (O-S4).
- **A busy zombie cannot starve the bump.** InnoDB queues new S requests behind a waiting X request on a **record**. A range or gap lock would not have this property, which is why the fence is a dedicated row and not a range read on `sessions`.
- **A writer queued behind a bump holds nothing that the bump needs.** The INSERT takes the AUTO-INC lock only after the fence S lock is granted (O-S3, O-S7).
- **Killing is safe.** The new process has served nothing, so every holder of the fence S lock belongs to an older session, and InnoDB rolls the killed DB transaction back. A live old process sees its DB transaction fail, which is fatal for it, just as a fenced error would be.
- **Two new processes at once**, which `strategy: Recreate` prevents, cost a restart, not correctness: a killed DB transaction rolls back and is fatal for its owner, and `GREATEST` keeps the fence monotone.

**Cost.** A single-statement write carries the fence at no extra round trip: `RegisterJob` and every single-row transition are one statement each. A multi-job round adds one fence SELECT to its DB transaction, about +0.07 ms on the benchmark host (DR-A0). §11.3 has the measured costs.

**Deployment.**

- The Helm chart deploys storage with `strategy: type: Recreate`, so a rollout never runs two storage processes at once; the fence makes the old process's exit safe if it ever does (Q5).
- The fatal path exits non-zero (§9.7), so the container's restart policy restarts it.
- A fenced error is fatal in every gRPC error handler, including the job-orchestration handler that `RegisterJob` uses.

## 9.3 Restart and recovery

```mermaid
flowchart TD
    A["Startup: create the tables, or upgrade an older schema"] --> C["INSERT INTO sessions: new session id"]
    C --> D["X-update storage_fence, kill orphaned old-session holders, §9.2"]
    D --> E["Load every non-terminal row, with parent_id and root_id"]
    E --> F["Sort by id, group by root_id, or by id for a root"]
    F --> G["Per tree: rebuild the tree structure, probe each BlockingOnChildren row for a failed child"]
    G --> H{"Repair plan empty?"}
    H -- "yes" --> J["Build the tree control block and the JCBs, cache them, spawn the committer"]
    H -- "no" --> I["Log at error level, write the repair in one fenced DB transaction"]
    I --> J
    J --> K["Serve gRPC: old-session task RPCs get NOT_FOUND"]
    K --> L["Resend ready work into the unbounded lanes"]
```

1. **Startup** creates the tables if they are missing (§10.1; the upgrade of an older schema is in the Migration and PR plan), bumps the session, then bumps the fence (§9.2).
2. **Recovery** loads every row in `Ready`, `Running`, `BlockingOnChildren`, `CommitReady` or `CleanupReady`, with its `parent_id` and `root_id`, and rebuilds the trees before serving:
    1. Sort the rows by id, which is a topological order (I1), and group them into trees by `root_id`, or by id for a root. A tree's root row may be absent, when the root is terminal.
    2. For each tree, rebuild the tree structure from its rows: states, parent links, depths, the commit and cleanup flags from the decoded task graphs, and the counters of active children.
    3. Probe each `BlockingOnChildren` row for a `Failed` or `Cancelled` child, then plan the repair (§9.4). A non-empty repair is logged at `error` level with the job ids and written in one fenced DB transaction; the repaired states replace the loaded ones.
    4. Build the tree control block and one JCB per non-terminal row, according to its state:
        - `Ready` or `Running`: a fresh task graph; a `Running` job restarts from its first task;
        - `BlockingOnChildren`: no regular tasks, the stored outputs, and the commit and cleanup tasks;
        - `CommitReady`: the commit task, the outputs and the cleanup task;
        - `CleanupReady`: the cleanup task.
    5. Insert the tree's JCBs into the job cache, and spawn its committer unless every job is terminal after the repair.
3. **Serve gRPC.** Old-session RPCs get NOT_FOUND at the session check; old-session writes fail at the fence. The scheduler and the EMs flush their state when they see the newer session.
4. **Resend ready work** into the unbounded lanes: `Running` jobs, children included, their ready tasks; `CommitReady` and `CleanupReady` jobs their termination task; `BlockingOnChildren` jobs nothing.

**Rules.**

- No tree-invariant violation stops startup. A repair is logged at `error` level with the job ids.
- Repair finishes before the tree's committer is spawned, and every committer exists before serving starts.
- A repair's DB transaction is fenced, and its failure is fatal, as at runtime. Repairs are idempotent, so the next start finishes them.
- A row whose blobs fail to decode still fails startup, and so does a `BlockingOnChildren` or `CommitReady` row without outputs. Those are row corruptions, not tree invariants.

**Cost.** Recovery is dominated by decoding, about 20 µs per live row; the tree rebuild and the invariant checks take 0.9 % of it (DR-B4). On the real code, recovery costs 13.2 µs per plain job, 1.414-1.502x the cost without trees, and each `BlockingOnChildren` parent adds about 0.4 ms for its sequential failed-child probe (P-B7). Batching that probe is future work (§13.2).

## 9.4 Repair, not refusal

Every transition is atomic, so these predicates are a **safety net** for bugs and manual edits, not a normal recovery mechanism. The repair planner evaluates them over the loaded rows of one tree in ascending id order, plans each step with the normal planner against the overlay of the previous steps, and the repair is written in one fenced DB transaction per tree before serving.

| Predicate | Repair |
| --- | --- |
| **R1, orphan:** a `Running`, `BlockingOnChildren` or `Ready` non-root row whose parent is not a loaded `BlockingOnChildren` row | Deactivate it to its abort target: `Cancelled` for a `Ready` row, else `CleanupReady` if it has a cleanup task, else `Cancelled`. Its descendants then become orphans and are deactivated in the same pass. A `CommitReady` row under an inactive parent is legal (I3) and is left to finish. |
| **R4, failed child under a blocked parent:** a `BlockingOnChildren` row with a loaded child in `CleanupReady`, or for which the failed-child probe finds a `Failed` or `Cancelled` child (violating I2) | The failure rule from `BlockingOnChildren`, with no lane check (§3.5): the row and its `BlockingOnChildren` chain become `Failed`, and every other abortable job of the tree is aborted. "Success is earned" can then never be broken by a later sibling success. |
| **R2, stuck parent:** a `BlockingOnChildren` row with 0 active children after R1 and R4 | R4 has already failed every such row that has a failed child, so the remaining ones have only `Succeeded` children: the unblock step of the cascade (§3.4). It goes to `CommitReady` and publishes the commit when it has a commit task, else to `Succeeded`, and the climb continues. Neither the unblock step nor the failure rule checks a lane here, so neither is a no-op on a `BlockingOnChildren` row. |
| **R3, counter:** a counter of active children disagrees with the loaded rows | Impossible after a rebuild, because the counter is computed from the loaded rows. Listed for completeness. |
| **R5, catch-all:** the invariant check still fails after R1-R4 | The repair is replaced by one that moves every non-terminal row of the tree from its loaded state to `Failed` with the message "tree invariant violation: …", or to `Cancelled` for a `Ready` row. A tree with every row terminal satisfies I1-I4 trivially. |
- **The probe.** The failed-child probe runs once per loaded `BlockingOnChildren` row, before the pure planner. It uses an unprepared statement: a prepared statement first planned against a small table ran the same query 10-20x slower (DR-A8).
- **Repair is a superset of the invariant check.** R1 covers I1 and I3, R4 and R2 cover I2, R3 the counter, and R5 everything else. A property test checks that every repaired tree passes the invariant check, over arbitrary injected row sets. A tree that repair has fixed passes the check, so the next start finds nothing to repair: a violation costs at most **one** restart, never a crash loop.
- **No periodic runtime check.** A violation that no later write touches is found only at the next start. A divergence that a later write touches is detected at once by the exact guards (§5.6).

## 9.5 DB errors in the middle of a transition

- **Any DB error from a round's write is fatal**, except the deterministic payload errors (§5.6): a child payload that the DB rejects, and a job's outputs too large for one statement. Both fail the job instead:
    - the poison guard wakes every waiter queued on the tree (§9.6);
    - every other RPC wait returns UNAVAILABLE once the token fires;
    - the process exits non-zero after a graceful shutdown or at the shutdown deadline, whichever comes first;
    - the restart reads the truth from the DB.
- **Ambiguous COMMIT.** A round has one DB transaction, so a lost COMMIT acknowledgement needs no special handling: the restart sees one of the two outcomes, and both satisfy I1-I4.
- **Deadlocks (1213) and lock-wait timeouts (1205)** are excluded by construction (§8.10). There is no retry loop: a retry would be safe only for errors whose rollback the server reports, never for a failed COMMIT, and it would hide divergence.
- **Pool-acquire timeout.** A committer holds at most one connection. With more busy trees than pool connections, committers wait for a connection as other DB users do. A timeout is fatal.
- **A connection that died while idle.** The pool does not ping a connection on checkout, so a connection that died while idle (a DB restart, a network cut, a manual `KILL`) fails its first statement instead of being replaced. In a round that failure is fatal, and storage restarts and recovers. This risk is accepted in exchange for one round trip less per checkout (§11.4); the 300 s lifetime cap removes the idle-timeout case.
- **Read-only paths.** The only DB reads outside a round are the repair probes at startup. Their errors are fatal, because nothing is served yet and a retry is a restart.

## 9.6 Poison on abnormal exit

The **poison guard** owns a committer's two event receivers. Any exit of the committer that does not disarm it, that is, an error return or a panic, runs it:

1. It sets the fatal flag and cancels the service token.
2. It drops both receivers, and with them every queued event and its reply channel.
- **It runs on an error return and on unwind.** The workspace does not abort on panic.
- **Every waiter wakes.** The committer's buffers and the events of the failing round are dropped with the task. Every reply channel closes, and each waiter turns the closed channel into an internal error. Every event comes from exactly one waiting RPC, so this reaches every caller with no bookkeeping.
- **Later submits.** The token is cancelled before the receivers are dropped, so a submit that fails afterwards is answered UNAVAILABLE (§3.7).
- **Rule: any exit of a committer other than a quiescent exit or a shutdown poisons the service, wakes all its waiters and cancels the service token. The process then exits non-zero within the shutdown deadline.** No waiter is left waiting on a reply channel that nobody will use.

## 9.7 Graceful and bounded shutdown

- **Token-raced waits.** Every RPC waits for its spawned body, and every body for its committer's reply, raced against the service token. When the token fires, the wait returns UNAVAILABLE, which the job client retries.
- **No new round after the token.** A waiting committer's receive is raced against the token, and a running committer checks it before each round. The round in flight finishes its DB transaction or fails it. Then the committer closes both receivers, answers every buffered and queued event UNAVAILABLE, and exits; a submit that fails afterwards is answered UNAVAILABLE too.
- **Tracked tasks.** Committers and spawned handler bodies run in the runtime's task tracker. The runtime's stop closes the tracker and waits for it within its 30 s stop timeout, together with the instance pool and the cache GC.
- **Deadline.** tonic's graceful shutdown waits for every connection to close, with no timeout, and no client sets a deadline on its reports. So once the token has fired, the server's shutdown is raced against the shutdown deadline (10 s, Q12). On expiry the process exits non-zero at once.
- **Exit code.** The fatal path sets a process-wide fatal flag before it cancels the token. It is taken by the gRPC error handlers on an internal error, a guard miss or a fenced error, by the poison guard and by the point-of-no-return guard. The process exits non-zero if that flag is set, if the deadline expired, or if the runtime's stop fails. A SIGTERM or Ctrl-C shutdown that completes in time exits 0. The deployment restarts the process after a fatal exit: Compose with `restart: unless-stopped`, and Kubernetes through the Deployment's own restarts (Migration and PR plan).

---

# 10. Data model and interfaces

## 10.1 Schema

The `jobs` table and the fence table. The `state` ENUM lists the job states, with `BlockingOnChildren` last.

```sql
CREATE TABLE IF NOT EXISTS `jobs` (
  `id`                               BIGINT UNSIGNED NOT NULL AUTO_INCREMENT,
  `resource_group_id`                BIGINT UNSIGNED NOT NULL,
  `state` ENUM('Ready','Running','CommitReady','CleanupReady','Succeeded','Failed','Cancelled','BlockingOnChildren')
                                     NOT NULL DEFAULT 'Ready',
  `compressed_serialized_task_graph` LONGBLOB NOT NULL,
  `compressed_serialized_job_inputs` LONGBLOB NOT NULL,
  `serialized_job_outputs`           LONGBLOB,
  `error_message`                    LONGTEXT,
  `created_at`                       TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `updated_at`                       TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
  `ended_at`                         TIMESTAMP,
  `max_num_retries`                  INT UNSIGNED NOT NULL DEFAULT 0,
  `num_retries`                      INT UNSIGNED NOT NULL DEFAULT 0,
  `parent_id`                        BIGINT UNSIGNED NULL DEFAULT NULL,   -- NULL for a root
  `root_id`                          BIGINT UNSIGNED NULL DEFAULT NULL,   -- NULL for a root
  PRIMARY KEY (`id`),
  INDEX `job_state` (`state`),
  INDEX `job_parent` (`parent_id`),                                        -- repair probes; a lazy child-output fetch
  CONSTRAINT `job_resource_group` FOREIGN KEY (`resource_group_id`)
    REFERENCES `resource_groups` (`id`) ON UPDATE RESTRICT ON DELETE RESTRICT
);

CREATE TABLE IF NOT EXISTS `storage_fence` (
  `id`         BIGINT UNSIGNED NOT NULL PRIMARY KEY,                         -- the fence id; 0 in production
  `session_id` BIGINT UNSIGNED NOT NULL
);
INSERT IGNORE INTO `storage_fence` (`id`, `session_id`) VALUES (:fence_id, 0);
```

- **`parent_id` and `root_id` are immutable after INSERT.** Both are NULL for a root.
- **No foreign key on `parent_id`.** It would add foreign-key S locks on the parent row and force a delete order on retention.
- **No depth, counter or flag columns.** Depth, the commit and cleanup flags and the counters are recomputed in memory at recovery. Flag columns would let recovery skip decoding `BlockingOnChildren` graphs, but decoding costs about 12-13 µs per row and those rows are parents, about 0.1 % of the rows in CLP's 1 : 1,000 shapes (DR-B4).
- **`job_parent` costs little.** It is maintained only at INSERT, because `parent_id` is immutable. One more secondary index measured 0.994 [0.951, 1.017] of the single-row DB transaction's latency at one client and 1.046 [1.022, 1.080] at 64 (DR-A1).
- **`job_root(root_id)`**, a state-free index for the quiescence predicate and tree-granular retention, is added with the first feature that needs it (§13.2).
- **The fence table** holds the single row of §9.2.

How startup upgrades a database created by an older binary is in the Migration and PR plan.

## 10.2 DB interface

The DB layer offers storage one write operation for job states: it writes one round's plan, a list of guarded row updates (job, from-state, to-state, and the outputs or error message to write) and at most one child set, in the forms of §5.6, and returns the new children's ids in order. A guard miss and a fenced write are distinct, fatal errors; a deterministic payload error is classified so that the committer can fail the registering parent instead. Besides `RegisterJob`'s fenced INSERT, there are three reads: the recovery load of every non-terminal row with its parent links, the failed-child probe of the repair pass, and the state-and-parent read that serves the root-only RPCs on a cache miss. The method signatures are in Migration and PR plan, §6.4.

## 10.3 SQL of the hot path

**`RegisterJob`: one autocommit INSERT with the fence in the statement:**

```sql
INSERT INTO `jobs` (`resource_group_id`, `compressed_serialized_task_graph`, `compressed_serialized_job_inputs`)
VALUES ((SELECT ? FROM `storage_fence` WHERE `id` = ? AND `session_id` = ? LOCK IN SHARE MODE), ?, ?);
-- the subquery yields the resource group id only while the fence holds this process's session id
-- errno 1048 (resource_group_id cannot be NULL): fenced, confirmed by the probe below
```

**A single-row transition: one autocommit guarded UPDATE with the fence in the statement:**

```sql
UPDATE `jobs` FORCE INDEX (PRIMARY)
   SET `state` = ?
       [, `serialized_job_outputs` = CASE `id` WHEN ? THEN ? END]   -- when the update carries outputs
       [, `error_message` = ?]                                       -- when `to` is Failed
       [, `ended_at` = CURRENT_TIMESTAMP]                            -- when `to` is terminal
 WHERE `id` IN (?) AND `state` = ?
   AND EXISTS (SELECT 1 FROM `storage_fence` WHERE `id` = ? AND `session_id` = ? LOCK IN SHARE MODE);
-- must match exactly 1 row; 0 rows: the probe below decides between a fenced write and a guard miss
```

**The fence probe** after 0 matched rows or errno 1048, autocommit on the same connection:

```sql
SELECT `session_id` FROM `storage_fence` WHERE `id` = :fence_id;   -- another session: fenced; own session: a guard miss
```

**Every other round: the transaction form:**

```sql
BEGIN;                                                    -- REPEATABLE READ, the default

-- (f) Fence. Must return this process's session id; otherwise ROLLBACK, fenced.
SELECT `session_id` FROM `storage_fence` WHERE `id` = :fence_id LOCK IN SHARE MODE;

-- (a) Updates that carry outputs: one statement per (from, to) group and chunk.
UPDATE `jobs` FORCE INDEX (PRIMARY)
   SET `state` = ?,
       `serialized_job_outputs` = CASE `id` WHEN ? THEN ? WHEN ? THEN ? … END
       [, `ended_at` = CURRENT_TIMESTAMP]                 -- only when `to` is terminal
 WHERE `id` IN (?, ?, …) AND `state` = ?;                 -- matched rows must equal the id count

-- (b) Other updates: one statement per (from, to, error_message) group and chunk.
UPDATE `jobs` FORCE INDEX (PRIMARY)
   SET `state` = ? [, `error_message` = ?] [, `ended_at` = CURRENT_TIMESTAMP]
 WHERE `id` IN (?, ?, …) AND `state` = ?;                 -- matched rows must equal the id count

-- (c) Child rows: multi-row, chunked.
INSERT INTO `jobs` (`resource_group_id`, `parent_id`, `root_id`, `state`,
                    `compressed_serialized_task_graph`, `compressed_serialized_job_inputs`)
VALUES (?, ?, ?, 'Running', ?, ?), … RETURNING `id`;

COMMIT;
```

- **Order.** The fence (f), then the guarded UPDATE groups, outputs groups (a) before the others (b), then the INSERT chunks (c).
- **Guards, the primary-key hint, chunking and `RETURNING`** follow the rules of §5.6: exact guards with a matched-row check, `FORCE INDEX (PRIMARY)` on every guarded statement, at most 500 ids per IN list, at most min(4 MiB, `max_allowed_packet` / 2) of bound payload per statement, ids returned in VALUES order.
- **Statement counts.** `RegisterJob` and a single-row transition are one statement each. A registration round is BEGIN, fence, the parent's UPDATE, the INSERT chunks, COMMIT. A cascade adds at most two grouped UPDATEs to the same DB transaction. A cancel or a failure abort runs one UPDATE per (from, to) group and 500-id chunk.

## 10.4 Cache structures

The cache holds, per job, a JCB with its state, its task graph (the TCBs, the output slots, the commit and cleanup tasks), its counter of unfinished tasks, and its immutable tree data: parent, depth, commit and cleanup flags, and a clone of the tree control block. A TCB holds the prepared children of its task's success until the parent's registration takes them. A prepared child holds its prebuilt task graph and the compressed graph and inputs that the INSERT stores. A recovered `BlockingOnChildren` job has no regular tasks, only its stored outputs and its commit and cleanup tasks; a recovered `CommitReady` job keeps its cleanup task. Per tree, the committer state of §4.4 completes the picture. The field-level structures are in Migration and PR plan, §6.5.

## 10.5 Proto and gRPC

```protobuf
message ChildJobRequest {
  bytes compressed_serialized_task_graph = 1;
  bytes compressed_serialized_task_graph_input = 2;
}

message ReportTaskSuccessRequest {
  // fields 1-6: the task instance and its outputs
  repeated ChildJobRequest children = 7;
}

enum JobState {
  // JOB_STATE_UNSPECIFIED = 0 … CANCELLED = 7
  BLOCKING_ON_CHILDREN = 8;
}
```

- **Transport.** The `children` field is carried from the TDL through the task executor and the EM into `ReportTaskSuccessRequest`. TDL's `create_child_job` collects the requests and refuses one that would exceed the per-report child budget.
- **Decode limit.** The task-instance management service decodes messages of up to 32 MiB: at most 16 MiB of children plus the task's outputs. tonic's 4 MiB default would reject larger reports, and the EM drops a rejected report, leaving the job stuck. Other services keep tonic's default.
- **Root-only external RPCs.** `StartJob`, `CancelJob`, `GetJobState`, `GetJobOutputs` and `GetJobError` reject a non-root id with INVALID_ARGUMENT (Q7). On a cache hit the check reads the JCB's parent; on a miss it reads the job's row.
- **Clients.** A root can report `BLOCKING_ON_CHILDREN`, so a client that submits jobs whose tasks create children must know the value. Other clients never see it.

---

# 11. Limits, configuration and performance

## 11.1 Limits and configuration

Limits are compile-time constants unless the table says otherwise; any of them can become a configuration field later without a design change. Their code names appear in this table only.

| Name | Default | Kind; enforced at | Reason |
| --- | --- | --- | --- |
| `MAX_DEPTH` | 8 (a root is at depth 0) | constant; the handler body, before any mutation | Bounds the cascade recursion and the failure chain. CLP shapes need at most 3 levels. |
| `MAX_CHILDREN_PER_JOB` | 10,000 | constant; the handler body per report, the planner as the total over all reports of a job | The largest tree measured: a 10,000-job cancel is one 369 ms DB transaction (DR-A7a). Registration was measured up to 1,000 children (DR-A6), so gate H16 also covers a 10,000-child registration. |
| `max_child_bytes`, the size of one child | min(4 MiB, `max_allowed_packet` / 2) | derived at startup; the handler body, per child | **Hard constraint:** a child row must fit in one INSERT statement. |
| `MAX_REPORT_CHILD_BYTES` | 16 MiB | constant; TDL and the handler body, per report | Keeps a report within the decode limit. |
| `MAX_REPORT_OUTPUT_BYTES` | 4 MiB | constant; the handler body, per report | Keeps a report's outputs within one UPDATE statement. |
| A job's outputs | `max_allowed_packet` − 64 KiB | derived at startup; the round's DB write | **Hard constraint:** a job's outputs are written by one UPDATE. Larger outputs fail the job (§5.6). |
| `MAX_TASK_INSTANCE_MESSAGE_SIZE` | 32 MiB | constant; the task-instance management service's decode limit | **Hard constraint:** a report must fit in one message: 16 MiB of children plus the outputs. |
| `MAX_JOB_CHILD_BYTES` | 16 MiB | constant; planner, total per job | The largest registration measured: 1,000 children of 16 KiB in 74.72 ms (DR-A6). A registration holds the tree's committer, and nothing pre-empts it. |
| Child sets per round | 1 child set (one parent's children, up to `MAX_CHILDREN_PER_JOB` jobs), not 1 job | the committer's take and the planner | Bounds head-of-line delay and isolates payload errors. §5.5 states what a child set guarantees. |
| `MAX_EVENTS_PER_ROUND` | 256, cancels and failures first | constant; the committer's receive and take, and the planner | Bounds one round's DB transaction and apply. |
| `MAX_ROUND_PAYLOAD` | 16 MiB of outputs plus child blobs | constant; planner | The round's first payload is always admitted (§5.2). |
| IN-list length | 500 ids | constant; the round's DB write | Below MariaDB's `in_predicate_conversion_threshold` (1,000). |
| Statement payload | min(4 MiB, `max_allowed_packet` / 2) | derived at startup; the round's DB write | The same bound as a child row. |
| `SHUTDOWN_DEADLINE` | 10 s | constant; the process, after the token fires | tonic's graceful shutdown otherwise waits for every connection, and no client sets a deadline on its reports (Q12). |
| Runtime stop timeout | 30 s | constant; the runtime's stop | Covers the instance pool, the cache GC and the task tracker. |
| Fence bump | lock-wait timeout 5 s; blocker lookup after 1 s, then every 1 s; 5 attempts | constants; the startup fence bump | The normal orphan case ends after about 1 s (§9.2). |
| Session `wait_timeout` | 900 s | constant; set on every new DB connection | Reaps an orphaned old-session connection that no KILL reached. Kept above twice the pool's connection lifetime. |
| `runtime.db.fence_in_write_statement` | `true` | runtime configuration | A write that is one statement carries the fence inside it (§9.2). `false` runs every write as BEGIN, fence SELECT, statements, COMMIT. |
| `runtime.db.pool.test_before_acquire` | `false` | runtime configuration | No ping on checkout. While it is `false`, a connection's lifetime is capped at 300 s, so a connection's server-side idle time stays below 600 s, under the 900 s `wait_timeout`. The accepted risk is in §9.5. |
| `runtime.db.pool.statement_cache_capacity` | 100 | runtime configuration | The prepared-statement cache per connection. |
| `runtime.db.pool.min_connections` | 0 | runtime configuration | Must not exceed `max_connections`. |
| `runtime.job_cache_gc.terminated_job_retention_sec` | 300 | runtime configuration | How long a terminal job stays cached (C1). |
| `runtime.task_instance_pool.message_channel_capacity` | 128 | runtime configuration | The pool's bounded channel (§6.5). |
| MariaDB `innodb_buffer_pool_size` and redo log (`innodb_log_file_size`) | sized for the blob write rate; for 1 MB inputs at 16 clients, 4 GiB and 2 GiB | deployment | Both are needed to keep blob page writes off the INSERT path (§11.2). |

The inbound-queue lanes have no capacity setting: they are unbounded (§6.4).

## 11.2 Deployment sizing

- **Buffer pool and redo log for large inputs.** Size `innodb_buffer_pool_size` and the redo log (`innodb_log_file_size`) for the blob write rate between checkpoints. With 128 MiB and 96 MiB, 1 MB submissions at 16 clients keep the checkpoint at its limit and write about 60 pages per job during the inserts. 4 GiB of buffer pool plus 2 GiB of redo log removed every one of those page writes, cut the `RegisterJob` p50 to 0.586x and raised throughput 1.72x; neither setting alone removes the page writes (O-Z). This applies to every job, not only to trees.
- **Connection pool.** Each tree's committer uses at most one connection, so T busy trees use at most min(T, pool size) connections. Beyond the pool size, committers queue in process for a connection (§11.4).
- **Privileges and network.** The DB user needs `PROCESS` for the fence bump's blocker lookup (Q11). Server-side TCP keepalive is recommended (§9.2).
- **Rollout.** Storage runs with Helm `strategy: Recreate` and a restart policy that restarts on a non-zero exit (§9.2, §9.7).

## 11.3 Expected cost per operation

The baseline is the single-job storage service without trees, upstream `main` at `278d06f`. r is a round trip and c a COMMIT with fsync: r = 0.072 ms and c = 0.718 ms on the benchmark host (DR-A0, DR-CM). Production-like estimates use r = 0.5 ms and c = 2 ms: a cost model, not a measurement (DR-CM).

| Operation | Statements | Measured | Evidence |
| --- | --- | --- | --- |
| `RegisterJob` | 1 (fenced INSERT) | 1 KB: p50 within 0-10 % of the single-job baseline; 256 KB and 1 MB: no resolved difference | O-P2 |
| Plain-job transition (start, last report, commit, cleanup, failure, cancel of a tree of one node) | 1 (fenced UPDATE) | `StartJob` and the last report 8-22 % faster than the baseline's four-statement transaction | O-L1 |
| Child-job completion that is not the parent's last | 1 DB transaction; the parent row untouched | at about the single-row baseline, to be confirmed on the real SQL (H18) | DR-A2 |
| Completions of one tree under a burst | 1 DB transaction per round | 23,186 [22,339, 24,860] completions/s at 64 reporters, 62.7 events per round; on the real code 21,745/s at 1,000 reporters, 200 events per round | DR-A3, P-B4 |
| Success cascade through D ancestors | + at most 2 grouped UPDATEs | 1.97 ms at D = 1, 2.03 ms at D = 6 | DR-A5 |
| Failure with tree abort | BEGIN, fence, the failing job, the chain, one UPDATE per abort group and chunk, COMMIT | root `Failed` at 3.43 ms, tree quiescent at 3.45 ms, D = 6; on the real code one DB transaction per abort | DR-A5, P-B3 |
| Registration, k ≤ 10 children | BEGIN, fence, UPDATE, 1 INSERT, COMMIT | 5-16 ms | DR-A6 |
| Registration, 1,000 × 4 KiB | the same, with byte chunks | 39.65 [33.38, 50.61] ms | DR-A6 |
| Parent end to child start, one hop | 1 registration round | 1.8-2.0 ms per hop; the child-insert DB transaction alone 0.9 ms p50 | P-B2, O-S10 |
| Root cancel, N = 1,000 / 10,000 jobs | BEGIN, fence, one UPDATE per (from, to) group and chunk, COMMIT | 21.0 / 369 ms in the DB, plus 2.27 / 24.57 ms of apply at 10 tasks per job | DR-A7a, DR-B1 |
| Recovery | 1 query, plus one probe per `BlockingOnChildren` row | about 20 µs per live row, decode-bound; about 0.4 ms per `BlockingOnChildren` parent for its probe | DR-B4, P-B7 |

**In-process costs are three to four orders of magnitude below a DB transaction** (DR-B3): an uncontended mutex 32.8 ns, a read-lock acquisition 29.5 ns, a job-cache lookup 49.1 ns, a channel send plus one-shot reply 257 ns, a task spawn plus join 268 ns. Serializing a tree's completions in process costs 0.63 µs each and caps at 0.72 M/s, 31x the best DB rate (DR-B5). That is why reading JCB states in the planner, keeping one parked committer per live tree and spawning every handler body cost nothing that matters. The tree machinery (the job control block, the cache insert, the channels and the committer) costs 0.011-0.036 ms per `RegisterJob`, 0.005-0.022 ms more than the same stage without a committer (O-P1).

## 11.4 Measured evidence behind the decisions

| Decision | Evidence |
| --- | --- |
| Group commit per tree: one round = one DB transaction | Without grouping, one tree capped at 1,065 completions/s; with it 23,186/s, the same as independent plain jobs with group commit, ratio 1.02 [0.98, 1.09] (DR-A3). |
| An in-memory counter of active children, no counter column on the parent row | A parent-row counter with group commit dropped to 0.37x on a 3-level tree of 1,000 jobs, where one group commit touches up to 100 parent rows (DR-A3). |
| No probe of sibling states per completion | A probe costs a second pool checkout, +0.39-0.51 ms or 23 % of a completion (DR-A2), and made 54.17-54.60 no-op advances per 64-sibling burst (DR-A9a). |
| Waiters queue in process, before taking a pool connection | With 256 busy reporters above a 64-connection pool, other jobs' p50 rose 0.3 ms, against 17.8 ms for the single-job baseline; their p99 still rose 5.10x [2.06, 5.55], against 8.76x (DR-A4b). |
| A cancel and a failure abort are each one DB transaction | 5.2-7.8x faster to quiescence than per-job sweeps (DR-A7a); a failure at depth 6 quiescent in 3.45 ms (DR-A5). |
| The cascade in the same DB transaction | Flat in depth: depth 6 / depth 1 = 1.01 [0.91, 1.19] (DR-A5). |
| `FORCE INDEX (PRIMARY)` on every guarded statement; IN lists of at most 500 | Without the hint, the guards were planned on `job_state` (DR-A0, DR-A2), and mixed stress deadlocked twice; with it, never (DR-A10). |
| Multi-row registration with `RETURNING id` | 4.8-8.6x faster than single-row INSERTs at 1,000 children; no difference at 10 or fewer (DR-A6). |
| A sequential apply | A 16-way parallel apply was 2.30x [1.58, 2.80] slower per job (DR-B1). |
| Child graphs prebuilt outside every lock | Building takes 5.32-50.2 ms per 1,000 children, which would otherwise stall the tree's queued events (DR-B2). |
| The session fence | In the zombie scenario, every mechanism without exact guards left the cache stuck behind the DB in 35-42 of 60 trials (DR-A9b). |
| Repair at startup instead of refusing to start | Refusing to start on a violation caused 6-7 startup failures in 60 zombie trials (DR-A9b). |
| Unprepared repair probes | A prepared statement first planned on a small table ran the same probes 10-20x slower (DR-A8). |
| No commit and cleanup flag columns | Decoding costs about 12-13 µs per row, but the rows that would skip it are parents, about 0.1 % of recovery in CLP's shapes (DR-B4). |
| No range locks; retention at READ COMMITTED | A range-locking DB transaction at REPEATABLE READ caused 1-3 lock waits per trial for neighbours registering children; none at READ COMMITTED (DR-A7c). |
| The fence inside single-statement writes | With BEGIN, a fence SELECT and COMMIT, `RegisterJob` was 23-38 % slower than the single-statement baseline (P-B1), and those round trips were 85 % of the gap at 1 KB (O-P1). In one statement, 1 KB `RegisterJob` is within 0-10 % of the baseline (O-P2), and plain-job transitions are 8-22 % faster (O-L1). The fence's guarantees hold in the statement form (O-S2, O-S3, O-S4, O-S7). |
| No ping on checkout | Saves 0.089-0.30 ms per checkout and brings 1 KB `RegisterJob` to the baseline's level (O-P1, O-P2); the risk is accepted (§9.5). |
| `INSERT … VALUES` with a fence subquery, not `INSERT … SELECT` | `INSERT … SELECT` serializes on the AUTO-INC table lock: a concurrent round's child insert slowed from 6-8 ms to 75-80 ms p50 at 1 MB (O-S10). |
| A committer for every root, created eagerly | The tree machinery costs 0.011-0.036 ms per `RegisterJob` (O-P1); a lazy committer is not worth its complexity. |
| Job payloads inline in `jobs` | A separate payload table cost 6-9 % at 1 KB and gained nothing at 256 KB or 1 MB (O-P1). |
| Decoded inputs are copied, not sliced | Zero-copy decoding, as built, added 2.13 ms per 1 MB job (O-P1). Decoding a 1 MB input is decompression plus page faults on the retained copy, about 6-7 ms at a compression ratio of 4.0, not validation (O-P1, O-D3). |

## 11.5 Per-tree throughput and worst cases

- **Per-tree cap.** Without grouping, one DB transaction per committer hold capped a tree at 1,065/s here and would cap it near 285/s at production-like latency (DR-CM). With grouping, a hold measured 2.40 [2.23, 2.54] ms for a round of about 63 events (DR-A3): about 4 round trips, one COMMIT and 1.4 ms of server work. Applying DR-CM's production-like r = 0.5 ms and c = 2 ms to that hold gives 4 · 0.5 + 2 + 1.4 ≈ 5.4 ms per round of 63, or about 11,000 completions/s per tree. This is an estimate derived here, not a measurement (DR-A3, DR-CM); gate H15 measures it.
- **Low load.** A round holds one event, so a completion costs one DB transaction. At 8 concurrent reporters the group-commit emulation reached 6,319 [2,861, 6,708]/s with a 1.2 ms p50, against 5,633/s for the single-job baseline (DR-A3).
- **A completion behind a large registration** waits for that DB transaction: 39.65-74.72 ms for 1,000 children of 4-16 KiB (DR-A6). Prebuilding removes the graph build from that wait, and "one child set per round" keeps queued registrations in one tree from adding up ahead of a completion. Gate H16 bounds the rest.
- **A cancel of a 10,000-job tree** is one 369 ms DB transaction plus 25 ms of apply. The tree's other events wait, then become stale; other trees are unaffected.
- **Wide trees expand one child set per round.** A depth-7 binary tree takes 7.14x the time of the same shape inside one job, 27.7-28.3 ms per job-nesting hop against 1.8-2.0 ms per hop in a chain (P-B2). Several child sets per round is future work (§13.2).
- **Busy trees above the pool size** raise other jobs' p99 (DR-A4b, above), less than the single-job baseline does but not to zero.
- **Recovery** costs about 2 s per 100,000 live jobs (DR-B4).
- **Instance creation** is the one remaining head-of-line source under a job lock, bounded by the instance pool's own work (§6.5).

## 11.6 Caveats

- **The DR- benchmarks emulated this design's SQL; they did not run this design's code.** The emulation had no fence statement, used set guards and 1,000-id chunks in its abort statements, held job write locks across the DB transaction in its group-commit variant, and excluded lane sends from the cancel measurements. Evidence IDs with the P- and O- prefixes come from the real code. Gates H11, H12 and H18 re-measure the emulated numbers on the real SQL.
- **One shared host.** Every number comes from a single 16-vCPU WSL2 host with periodic disk slow modes. Absolute latencies are host-specific; verdicts rest on paired ratios with A/A controls.
- **The crash tests were SQL-level** (DR-A9b): they aborted in-flight futures and closed the pool, but did not kill a process. The in-process fatal path, an orphaned connection holding the fence, and the repair pass are covered by the gates of §12.6.
- **The fence is one hot row.** Every write to `jobs`, of every tree, takes a shared record lock on the same `storage_fence` row. Shared locks are compatible, but each still goes through InnoDB's lock system for that record. Its cost above 16 clients is unmeasured (gates H12 at 64 clients, and H18).
- **Concurrent trees slow each other.** On the real code, 64 concurrent trees took 5.6x the per-tree time of one tree, and the bound was not identified (P-B5).
- **A possible p99 cost of the fenced INSERT.** Next to 16 clients registering 256 KB jobs, a round's child insert showed a p99 inflation of 10-30 %, at the probe's resolution limit; it was neither confirmed nor excluded (O-S10).
- **Large-payload figures assume an input compression ratio of 4.0** (O-P1). A higher real ratio shifts cost from the DB into decoding.
- **Deadlock results are version-specific.** Primary-key-first addressing is the version-independent fix.
- **Production-like figures are cost-model estimates** (DR-CM), not measurements.

---

# 12. Testing

## 12.1 Planner property tests

The planner is pure, so it is tested against an in-memory row model of the DB, with three property tests:

- **Consistent rounds.** Random interleavings of `Start`, `RegularTasksDone` with and without children, `CommitDone`, `CleanupDone`, `TerminalFailure` in every lane and `CancelRoot`, over random tree shapes, run through the committer's buffering and planning order.
- **Every event answered, every tree quiescent.** Every event is raised once; each must be answered, and the tree must reach quiescence.
- **Repaired trees keep the invariants.** Over arbitrary injected row sets, including the states of §12.4, every repaired tree passes the invariant check.

After every round the tests check:

- I1-I5 hold in the model, and the invariant check passes (protects I1-I5, C10);
- every update's from-state equals the model's row state: no guard miss (C4, §5.6);
- no row is changed twice in a round, at most one child set is registered, and the caps hold (§5.4, C9);
- the events were planned in planning order (§5.2);
- every outcome is either applied or stale, and a round whose events are all stale writes nothing.

**Named cases:**

- a skipped `CommitReady` job whose aborted parent was evicted, receiving `CommitDone`, before and after a restart;
- two siblings failing in one round;
- a cancel, a registration and a completion in one round;
- a cancel and a failure in one round, with the outcome of §5.2;
- a failure planned in the same round as an earlier sibling completion: the failure wins and the completion is stale;
- a cancel or a failure behind more than 256 queued regular events, planned in the next round;
- a failure and a registration of the aborted parent in one round: no child is inserted;
- a child set at the 16 MiB budget behind completions with outputs, admitted in its first round;
- two child sets queued for one round: the second waits, whole, for the next;
- a registration whose children exceed the 16 MiB per-job limit across two reports;
- a deterministic payload error, whose parent then fails in the next round.

## 12.2 Committer lifecycle tests

- The committer exits exactly when its tree structure empties, also when the root became terminal earlier (I5, §4.3).
- A submit that races the quiescent exit, and one after it, is answered at once with the job's stale error (§3.7).
- A shutdown answers every buffered and queued event UNAVAILABLE (§9.7).
- A poisoned committer wakes every waiter with an internal error (§9.6).

## 12.3 Crash-point, handler-drop and fault-injection tests

Test builds can pause or fail the code at named hook points: after the committer receives, before it plans, before and after its DB transaction, after each job's apply, after a task is marked `Succeeded`, before the submit, before the instance-pool send, after the root INSERT, and before and after the repair at startup.

- **Crash points:** before and after COMMIT for a registration, a completion, a failure and a cancel; a crash during recovery; a stale old-session report. Each must converge after a restart (I1-I5).
- **Handler drops:** a dropped handler future at each await of the report path, including between the task's move to `Succeeded` and the decrement of the job's counter, and between the instance's TCB registration and the pool send (C14, §6.3).
- **Fatal paths:** an injected DB error, a panic in the apply, and a lost COMMIT acknowledgement (H17).

## 12.4 Forced repair states

R1, R2 with and without a commit task, R4 (a `BlockingOnChildren` parent with one failed and one running child) and R5 rows are written into the DB before a restart. One restart must converge, and a second restart must find nothing to repair (§9.4).

## 12.5 Cache audit

At quiescent points in every MariaDB test and in the end-to-end harness, an audit checks C1, C4, C7 and C10 against the DB and the TCBs (§7.5), so that any test that leaves the cache inconsistent fails, whatever it asserts itself.

## 12.6 Gates

Benchmark and fault gates on the real code. "flat(1000)" is one root with 1,000 children finishing in a burst; "the A/A band" is the interval of an A/A control run in the same experiment.

| Gate | Hypothesis and pass criterion | Protects |
| --- | --- | --- |
| H11 | Plain jobs through trees of one node: the single-row p50 (DR-A1) and the burst throughput (DR-A3) of the single-job baseline stay within its A/A band. | Goal 2, no regression for plain jobs; the one transition path of §1.2 |
| H12 | Fence cost: the plain-job p50 stays within the DR-A1 A/A band at 1 and 64 concurrent clients. | The fence's cost (§9.2); the hot-row caveat (§11.6) |
| H13 | Fast-forward priority: during a flat(1000) burst at 64 reporters, a `CancelRoot`, and separately a `TerminalFailure`, is acknowledged within 2 × (the duration of the round already in flight + that of its own round), independent of the queue length, including more than 256 queued regular events. Also for a tree whose 1,000 jobs define cleanup tasks, with a stalled scheduler and task instances expiring in the pool: neither the acknowledgement nor the tree's next events wait for the lanes or the pool. | The bound of §5.2; the unbounded inbound queue (§6.4); the stall chain (§6.5) |
| H14 | The zombie scenario with the fence: 60/60 trials converge, 0 fail at startup, and the zombie's writes fail at the fence. A partition in the middle of a DB transaction (iptables DROP between a committer and MariaDB, then a restart): the new process kills the orphan and serves within 10 s. | I6, C15, §9.2 |
| H15 | Production-like per-tree throughput with r = 0.5 ms injected (for example with `tc netem`): flat(1000) with group commit at 64 reporters reaches at least 5,000 completions/s. | Group commit (§5.7); goal 2 |
| H16 | A completion's p99 while registrations run in the same tree is at most one registration's DB transaction (≤ 75 ms on the benchmark host): with one 1,000 × 4 KiB registration, with one registration of 10,000 children totalling 16 MiB, and with 100 concurrent registrations of 1,000 children each. If the 10,000-child case fails, the child-count cap is lowered, not the gate. | One child set per round and the per-job caps (§5.5) |
| H17 | Fatal exit: with a fatal DB error injected under the DR-A3 burst (40 or more waiters queued), a panic injected in the apply, and a lost COMMIT acknowledgement, every waiter is answered and the process exits non-zero within the shutdown deadline + 1 s. | C14, §9.6, §9.7 |
| H18 | Real SQL with exact per-(from, to) guards, 500-id chunks and the fence: a child-job completion that is not the parent's last stays within the DR-A1 A/A band of the single-row baseline, and the cascade and failure (DR-A5) and cancel (DR-A7a) results reproduce on the real code. | The costs of §3.4 and §3.5; the caveats of §11.6 |
| Group-commit gate | flat(1000) with group commit reaches at least the interval of independent plain jobs with group commit (DR-A3). | Group commit per tree (§5.7) |
| Crash-point gate | Every crash point of §12.3 and every dropped-handler injection converges, 100 % (DR-A9b, including H14's zombie scenario). | I1-I5 after a restart, C14 |
| Repair-state gate | The forced repair states of §12.4 converge in one restart, and a second restart finds nothing to repair. | §9.4 |

---

# 13. Future work

## 13.1 Open questions

Each question has a default that this document assumes.

| # | Question | Default |
| --- | --- | --- |
| Q1 | **Tree quiescence.** May the root be terminal while descendants' cleanups or skipped commits still run, with "tree terminal" as a derived predicate (§2.7)? The alternative holds the root in `CleanupReady` until every descendant is terminal, so that a terminal root certifies a quiescent tree. It costs one more counter, a "`CleanupReady` without a cleanup task" waiting meaning, and one recovery predicate. Which semantics should WaitJob and retention see? | The root does not wait |
| Q2 | **Jobs mid-commit.** A cancel or a failure abort skips non-root `CommitReady` jobs, so a cleanup never races a running commit (§2.6). The alternative aborts them and treats their cleanup as the compensation; it is one planner predicate away. Is a commit task ever unsafe to let finish after its tree was cancelled? | Skip them |
| Q3 | **The design choice.** Decided: this design. The Migration and PR plan migrates `main` to it, as the prototype implements it. | This design |
| Q4 | **Root cleanup ordering.** Should an aborted root publish its own cleanup only after its descendants' cleanups finish, for example so that a CLP compression root does not remove staging state that a child's cleanup still uses? Without preemption this narrows the window but does not close it. | No ordering |
| Q5 | **Fence and deployment.** Accept the fence on every write to `jobs` (inside the statement for single-statement writes, one fence SELECT per multi-job round; H12) and Helm `strategy: Recreate`, which means a short storage outage on every rollout? | Accept |
| Q6 | **Limits** (§11.1): `MAX_DEPTH` 8, `MAX_CHILDREN_PER_JOB` 10,000, `max_child_bytes` min(4 MiB, `max_allowed_packet` / 2), 16 MiB of children per report, a 32 MiB decode limit, and `MAX_JOB_CHILD_BYTES` 16 MiB. A larger per-job total needs gate H16 rerun at the new cap, because one registration holds the tree's committer. Are 16 MiB of child payload per job enough for CLP? | As listed |
| Q7 | **Visibility of child ids.** The external RPCs reject non-root ids with INVALID_ARGUMENT. Is that right for `GetJobState` and `GetJobError` too, or should children be readable for debugging? | Root-only |
| Q8 | **Failure semantics in a failed tree.** `Failed` jobs run no cleanup, but non-failing jobs aborted by a sibling's failure run theirs. Confirm. | As stated |
| Q9 | **Forward-only upgrade.** Rolling back to a binary without trees requires that no non-terminal child row exists (Migration and PR plan). Acceptable? | Accept |
| Q10 | **Volatile retry counters.** A deterministically failing child replays its retries after every restart. Acceptable for now? | Accept |
| Q11 | **`PROCESS` grant for the fence bump.** Killing an orphaned old-session connection that holds the fence needs `PROCESS` to read `INNODB_TRX` and `INNODB_LOCK_WAITS`. Without it, after a partition in the middle of a DB transaction, the bump can only wait for the orphan's `wait_timeout`. Is the grant acceptable for the deployed DB user, or should the alternative be built: each pooled connection records `CONNECTION_ID()` under its session id in a small table, and the bump kills the recorded ids of older sessions? | Grant `PROCESS` |
| Q12 | **Shutdown deadline.** After a fatal error the process waits at most `SHUTDOWN_DEADLINE` for a graceful shutdown, then exits non-zero. Is 10 s right, given that the waiters are already answered and the restart re-derives everything? | 10 s |
| Q13 | **Admission control.** The inbound-queue lanes are unbounded, and nothing bounds the number of cached jobs and tasks. Should `RegisterJob` reject a submission once the cache holds more than a configured number of tasks? | No limit |

## 13.2 Extensions

- **Early publication (the future C4).** Publish a new child's ready tasks while its registration commits, under the conditions of §7.4. It removes one DB transaction, about 1-2 ms with small payloads, from every parent-to-child hop.
- **Several child sets per round.** One child set per round makes a wide tree's expansion serial: a depth-7 binary tree takes 7.14x the time of the same shape inside one job (P-B2). Grouping several small child sets into one round within the caps, while keeping one child set per round for large ones, would remove most of that; it needs gate H16 and the payload-error rule of §5.6 reworked, because the culprit of a payload error is then ambiguous.
- **`RegisterJob` admission control.** A configured bound on cached tasks, which is where a hard memory limit belongs (Q13).
- **Batching the recovery repair probe.** The failed-child probe runs once per `BlockingOnChildren` row, sequentially, about 0.4 ms each (P-B7). One batched query, or a projection in the recovery query, would remove that cost from recovery.
- **Measuring the real parent-to-child latency** with the real scheduler and execution manager, with A/A controls. That measurement also settles the possible p99 cost of the fenced INSERT next to large registrations (O-S10) and should use a real input-compression ratio (O-P1).
- **Subtree or sibling cancellation**, for example top-N early termination of a search. The cancel's planning rule generalizes to "deactivate the subtree rooted at x and decrement its parent's counter in the same plan". I2 then admits a `Cancelled` child under a `BlockingOnChildren` parent, which the success rule reads as "not succeeded". Planning the cancel first already gives it priority.
- **Lazy child outputs.** A parent's commit task could fetch its children's outputs with `SELECT id, serialized_job_outputs FROM jobs WHERE parent_id = ? AND state = 'Succeeded'`, served by `job_parent`. "Success is earned" (I2) and tree-granular retention guarantee that the rows exist when it runs.
- **WaitJob and tree-granular retention.** A blocking job-wait RPC is notified from the apply step (§5.1); it and DB retention (§3.8) add the state-free `job_root(root_id)` index for the quiescence predicate (§2.7).
- **Raising the limits** of §11.1 after gate H16 is rerun at the new values (Q6).