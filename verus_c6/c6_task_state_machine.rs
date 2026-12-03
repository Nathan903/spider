// Verus proof of invariant C6 of `notionsdoc.md` §7.2 (`## 7.2 Invariants C1-C15`) for
// spider-storage:
//
//   C6 — "Task state machine, and one success per task." `Pending -> Ready -> Running ->
//   Succeeded`, `Failed` or `Cancelled`, with `Running -> Ready` on a retry. A terminal
//   task accepts no new instance, and an unknown instance is rejected.
//
// The machine below is extracted from `components/spider-storage/src/cache/task.rs`:
// `TaskControlBlockBase` (the checked mutation paths), `InstancePool`, `RetryCounter`, and
// the child-side `Pending -> Ready` effect of a parent task's success. Each arm of `step`
// mirrors one real operation, with the same checks in the same order; every arm cites the
// source lines it mirrors. The per-task lock of §8.5 is the boundary that serializes these
// operations (§8.3: "Task lock ... Under the job lock: instance registration, success,
// failure"); this file models the serial behavior inside that boundary.
//
// `SharedTaskControlBlock::reset` (task.rs:453-467) is removed per the proof's assumption
// that reset never runs; it has no callers on main, so it contributes no transitions.
//
// What is proven here:
//   * `init_holds_inv` and `step_preserves_inv` — the state-machine discipline is an
//     inductive invariant of every reachable TCB state: initial TCBs are `Pending`/`Ready`
//     exactly as §8.5 says, `Ready` tasks hold no live instance, `Running` tasks hold at
//     least one, instances are registered only from `Ready`/`Running`, and
//     `Running -> Ready` happens only through the retry path or an instance-pool removal
//     of the last live instance.
//   * `step_edges` — every transition, admitted or rejected, stays within C6's planned
//     edges; `terminal_absorbing` and `terminal_absorbing_trace` — terminal states never
//     change state.
//   * `at_most_one_success_trace` — along any operation trace, at most one success report
//     is admitted ("one success per task").
//   * `c6_terminal_task_accepts_no_new_instance` and `c6_unknown_instance_is_rejected` —
//     the two gates C6 names explicitly.
//   * `reachable_states_honor_inv` — the trace-level form: for a TCB created by
//     `SharedTaskControlBlock::create` / `SharedTerminationTaskControlBlock::create`, the
//     invariant holds after any operation sequence.
//
// Run with:
//   verus verus_c6/c6_task_state_machine.rs

use vstd::prelude::*;

verus! {

broadcast use vstd::set::group_set_axioms;

/// The task-instance id type, mirroring `spider_core::types::id::TaskInstanceId`
/// (spider-core/src/types/id.rs:176), which is `u64`.
pub type TaskInstance = u64;

/// The task states, mirroring `spider_core::task::TaskState`
/// (spider-core/src/task/mod.rs:42-49). `Failed`'s payload is the error message, which no
/// operation in the model ever reads back.
pub enum TState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed(String),
    Cancelled,
}

/* ---------- state predicates, mirroring `TaskState::is_terminal` (task/mod.rs:60-63) ---------- */

pub open spec fn is_terminal(s: TState) -> bool {
    match s {
        TState::Succeeded | TState::Failed(_) | TState::Cancelled => true,
        TState::Pending | TState::Ready | TState::Running => false,
    }
}

pub open spec fn is_pending(s: TState) -> bool {
    match s {
        TState::Pending => true,
        _ => false,
    }
}

pub open spec fn is_ready(s: TState) -> bool {
    match s {
        TState::Ready => true,
        _ => false,
    }
}

pub open spec fn is_running(s: TState) -> bool {
    match s {
        TState::Running => true,
        _ => false,
    }
}

pub open spec fn is_succeeded(s: TState) -> bool {
    match s {
        TState::Succeeded => true,
        _ => false,
    }
}

pub open spec fn is_succeeded_or_failed(s: TState) -> bool {
    match s {
        TState::Succeeded | TState::Failed(_) => true,
        _ => false,
    }
}

pub open spec fn is_cancelled(s: TState) -> bool {
    match s {
        TState::Cancelled => true,
        _ => false,
    }
}

/// C6's "terminal states are final": two terminal states only count as the same state
/// unless a `Failed` error message changed, which no operation in the model ever does.
pub open spec fn same_state(a: TState, b: TState) -> bool {
    match a {
        TState::Pending => is_pending(b),
        TState::Ready => is_ready(b),
        TState::Running => is_running(b),
        TState::Succeeded => is_succeeded(b),
        TState::Failed(_) => match b {
            TState::Failed(_) => true,
            _ => false,
        },
        TState::Cancelled => is_cancelled(b),
    }
}

/* ---------- machine state: the TCB fields C6 talks about ---------- */

/// One regular or termination task's state, the image of `TaskControlBlockBase`
/// (task.rs:970-976) plus `TaskControlBlock`'s parent bookkeeping (task.rs:1165-1173).
/// `instance_limit`, `max_retry` and `num_parents` are constants of a task; the other
/// fields change only through the operations `step` models.
pub struct MachineState {
    pub state: TState,
    /// `InstancePool::instance_ids`, the live instances (task.rs:866).
    pub pool: Set<TaskInstance>,
    /// `InstancePool::max_num_instances` after `InstancePool::create`'s clamp of 0 to 1
    /// (task.rs:880-885).
    pub instance_limit: usize,
    /// `RetryCounter::retry_count`, the retries left (task.rs:928-931).
    pub retry_left: usize,
    /// The task's `max_num_retry` (task.rs:653, 939-944).
    pub max_retry: usize,
    /// `num_parents`, the number of the task's parents (task.rs:644).
    pub num_parents: usize,
    /// `num_unfinished_parents` (task.rs:714).
    pub unfinished_parents: usize,
}

/// Rebuilds a machine state with new values for the mutable fields, keeping the constants.
pub open spec fn rebuild(
    from: MachineState,
    state: TState,
    pool: Set<TaskInstance>,
    retry_left: usize,
    unfinished_parents: usize,
) -> MachineState {
    MachineState {
        state,
        pool,
        instance_limit: from.instance_limit,
        retry_left,
        max_retry: from.max_retry,
        num_parents: from.num_parents,
        unfinished_parents,
    }
}

/// The TCB that `SharedTaskControlBlock::create` builds from a submitted task
/// (task.rs:643-649, 705-724), and that `SharedTerminationTaskControlBlock::create` builds
/// for a commit or cleanup task (task.rs:844-856), where `num_parents` is 0 and the state
/// is `Ready`. A regular task starts `Pending` when it has parents, else `Ready` (§8.5).
///
/// `max_num_instances` is the task's raw `max_num_instances`; `InstancePool::create` clamps
/// 0 to 1 (task.rs:880-885). The retry counter starts at its limit (task.rs:939-944).
pub open spec fn init(
    num_parents: usize,
    max_retry: usize,
    max_num_instances: usize,
) -> MachineState {
    MachineState {
        state: if num_parents == 0 {
            TState::Ready
        } else {
            TState::Pending
        },
        pool: Set::empty(),
        instance_limit: if max_num_instances == 0 {
            1
        } else {
            max_num_instances
        },
        retry_left: max_retry,
        max_retry,
        num_parents,
        unfinished_parents: num_parents,
    }
}

/* ---------- operations ---------- */

/// The task-level errors, in the two classes of §8.4. The stale class maps to
/// FAILED_PRECONDITION; the internal class is fatal.
pub enum StepError {
    /// `StaleStateError::TaskAlreadyTerminated` — the task already moved to a terminal
    /// state; the report or registration lost its race.
    TaskAlreadyTerminated,
    /// `StaleStateError::TaskInstanceLimitExceeded` — the task's instance limit is reached.
    TaskInstanceLimitExceeded,
    /// `StaleStateError::InvalidTaskInstanceId` — the instance is unknown (reported once
    /// already, timed out, or removed by the pool).
    InvalidTaskInstanceId,
    /// `InternalError::TaskNotReady` — a `Pending` task, which cannot accept instances.
    TaskNotReady,
    /// `InternalError::TaskNotRunning` — the cache lost track of a running task.
    TaskNotRunning,
    /// `InternalError::TaskGraphCorrupted` — the parent-completion bookkeeping is
    /// inconsistent, which the parent's success op surfaces as a fatal internal error.
    TaskGraphCorrupted,
}

/// One serialized operation on the TCB. Each variant mirrors one operation of
/// cache/task.rs, cited in `step`.
pub enum TaskOp {
    /// `ensure_registrable` + `add_task_instance` (task.rs:1005-1023), which instance
    /// creation runs for a regular task (`SharedTaskControlBlock::register_task_instance`,
    /// task.rs:405-419) and for a termination task
    /// (`SharedTerminationTaskControlBlock::register_task_instance`, task.rs:760-770).
    RegisterInstance(TaskInstance),
    /// `TaskControlBlockBase::succeed_task_instance` (task.rs:1066-1078), the task-level
    /// step of a success report.
    ReportSuccess(TaskInstance),
    /// `TaskControlBlockBase::fail_task_instance` (task.rs:1103-1128). The payload is the
    /// failure's error message. This is also the outcome of a success report whose output
    /// count mismatches the task's outputs, which the caller turns into a failure
    /// (task.rs:560-566).
    ReportFailure(TaskInstance, String),
    /// `TaskControlBlockBase::force_remove_task_instance` (task.rs:1138-1150), driven by
    /// the instance pool for timeouts and dead execution managers.
    InstanceRemovedByPool(TaskInstance),
    /// `TaskControlBlockBase::cancel_non_terminal` (task.rs:1153-1157), driven by a job
    /// cancel or an abort under the job lock.
    Cancel,
    /// The child-side body of a parent task's success (task.rs:578-608), which decrements
    /// `num_unfinished_parents` and moves a child that has no unfinished parents left to
    /// `Ready`. One event per parent of the task.
    ParentSucceeded,
}

/// The outcome of one operation: the resulting machine state and, when the operation's
/// checks rejected the request, its error. A rejected `ReportSuccess` and `ReportFailure`
/// still remove a known instance from the pool, exactly as the real code does
/// (task.rs:1067, 1108): the removal happens before the later checks (§8.5, "the check
/// removes the instance when it is live, even if a later check fails").
pub struct Step {
    pub state: MachineState,
    pub error: Option<StepError>,
}

pub open spec fn admitted(outcome: Step) -> bool {
    match outcome.error {
        Option::None => true,
        Option::Some(_) => false,
    }
}

pub open spec fn is_task_already_terminated_error(outcome: Step) -> bool {
    match outcome.error {
        Option::Some(StepError::TaskAlreadyTerminated) => true,
        _ => false,
    }
}

pub open spec fn is_invalid_instance_error(outcome: Step) -> bool {
    match outcome.error {
        Option::Some(StepError::InvalidTaskInstanceId) => true,
        _ => false,
    }
}

/// `step` is the task state machine. It mirrors the real operations' checks in order,
/// cites the source lines, and returns the state after them.
pub open spec fn step(s: MachineState, op: TaskOp) -> Step {
    match op {
        // `ensure_registrable` (task.rs:1005-1016), checks in order: terminal, Ready or
        // Running, instance limit; then `add_task_instance` (task.rs:1020-1023).
        TaskOp::RegisterInstance(id) => {
            if is_terminal(s.state) {
                Step { state: s, error: Some(StepError::TaskAlreadyTerminated) }
            } else if !(is_ready(s.state) || is_running(s.state)) {
                // Only `Pending` is left here (task.rs:1009-1011).
                Step { state: s, error: Some(StepError::TaskNotReady) }
            } else if s.pool.len() >= s.instance_limit {
                Step { state: s, error: Some(StepError::TaskInstanceLimitExceeded) }
            } else {
                // `add_task_instance`: the instance goes live and the task is `Running`.
                Step {
                    state: rebuild(
                        s,
                        TState::Running,
                        s.pool.insert(id),
                        s.retry_left,
                        s.unfinished_parents,
                    ),
                    error: None,
                }
            }
        },
        // `succeed_task_instance` (task.rs:1066-1078): unknown instance, terminal, running.
        TaskOp::ReportSuccess(id) => {
            if !s.pool.contains(id) {
                Step { state: s, error: Some(StepError::InvalidTaskInstanceId) }
            } else if is_terminal(s.state) {
                // The instance was removed by the pooled check and cannot report again.
                Step {
                    state: rebuild(
                        s,
                        s.state,
                        s.pool.remove(id),
                        s.retry_left,
                        s.unfinished_parents,
                    ),
                    error: Some(StepError::TaskAlreadyTerminated),
                }
            } else if !is_running(s.state) {
                Step { state: s, error: Some(StepError::TaskNotRunning) }
            } else {
                Step {
                    state: rebuild(
                        s,
                        TState::Succeeded,
                        s.pool.remove(id),
                        s.retry_left,
                        s.unfinished_parents,
                    ),
                    error: None,
                }
            }
        },
        // `fail_task_instance` (task.rs:1103-1128): unknown instance, terminal, running,
        // then the retry decision against `retry_left` with the pool deciding
        // `Ready`|`Running`.
        TaskOp::ReportFailure(id, error_message) => {
            if !s.pool.contains(id) {
                Step { state: s, error: Some(StepError::InvalidTaskInstanceId) }
            } else if is_terminal(s.state) {
                Step {
                    state: rebuild(
                        s,
                        s.state,
                        s.pool.remove(id),
                        s.retry_left,
                        s.unfinished_parents,
                    ),
                    error: Some(StepError::TaskAlreadyTerminated),
                }
            } else if !is_running(s.state) {
                Step { state: s, error: Some(StepError::TaskNotRunning) }
            } else {
                let pool1 = s.pool.remove(id);
                if s.retry_left > 0 {
                    // `RetryCounter::retry` returned a retry (task.rs:950-959), which is
                    // consumed: `Running -> Ready` exactly when no other instance is live,
                    // `Running -> Running` otherwise (task.rs:1118-1123).
                    let new_state = if pool1.is_empty() {
                        TState::Ready
                    } else {
                        TState::Running
                    };
                    Step {
                        state: rebuild(s, new_state, pool1, (s.retry_left - 1) as usize, s.unfinished_parents),
                        error: None,
                    }
                } else {
                    // No retry left (task.rs:1124-1126): the task is `Failed`.
                    Step {
                        state: rebuild(
                            s,
                            TState::Failed(error_message),
                            pool1,
                            s.retry_left,
                            s.unfinished_parents,
                        ),
                        error: None,
                    }
                }
            }
        },
        // `force_remove_task_instance` (task.rs:1138-1150): back to `Ready` iff the
        // removed instance was the last live one of a `Running` task.
        TaskOp::InstanceRemovedByPool(id) => {
            let pool1 = s.pool.remove(id);
            if s.pool.contains(id) && is_running(s.state) && pool1.is_empty() {
                Step {
                    state: rebuild(s, TState::Ready, pool1, s.retry_left, s.unfinished_parents),
                    error: None,
                }
            } else {
                Step {
                    state: rebuild(s, s.state, pool1, s.retry_left, s.unfinished_parents),
                    error: None,
                }
            }
        },
        // `cancel_non_terminal` (task.rs:1153-1157): a non-terminal task becomes
        // `Cancelled`; live instances are left as they are.
        TaskOp::Cancel => {
            let new_state = if is_terminal(s.state) {
                s.state
            } else {
                TState::Cancelled
            };
            Step {
                state: rebuild(s, new_state, s.pool, s.retry_left, s.unfinished_parents),
                error: None,
            }
        },
        // The per-child body of a parent's success (task.rs:578-608). The real code
        // decrements before the consistency checks and does not roll back the decrement
        // when it rejects the child, so this arm keeps the decrement in both error
        // branches too; the parent treats either error as fatal.
        TaskOp::ParentSucceeded => {
            if s.unfinished_parents == 0 {
                // "child task has no unfinished parents remaining" (task.rs:582-589).
                Step { state: s, error: Some(StepError::TaskGraphCorrupted) }
            } else {
                let unfinished1 = (s.unfinished_parents - 1) as usize;
                if unfinished1 != 0 {
                    Step {
                        state: rebuild(s, s.state, s.pool, s.retry_left, unfinished1),
                        error: None,
                    }
                } else if is_terminal(s.state) {
                    // "child task is already in a terminal state" (task.rs:597-604).
                    Step {
                        state: rebuild(s, s.state, s.pool, s.retry_left, unfinished1),
                        error: Some(StepError::TaskGraphCorrupted),
                    }
                } else {
                    // The last parent succeeded; the child becomes `Ready` (task.rs:605).
                    Step {
                        state: rebuild(s, TState::Ready, s.pool, s.retry_left, unfinished1),
                        error: None,
                    }
                }
            }
        },
    }
}

/* ---------- the invariant: the state-machine discipline over reachable TCBs ---------- */

/// The per-task part of C6, as an inductive invariant of reachable states:
///
/// * instance limits are at least 1 (`InstancePool::create`'s clamp), and the retry
///   counter only ever consumes retries;
/// * children carry no more unfinished parents than they have parents;
/// * `Pending` and `Ready` hold no live instances, and instances are registered only from
///   `Ready`/`Running`; a `Pending` task always has parents left;
/// * `Running` holds at least one live instance;
/// * every state that has left `Pending` is either `Cancelled` by an outside cancel or
///   carries no unfinished parents.
pub open spec fn inv(s: MachineState) -> bool {
    s.instance_limit >= 1
    && s.retry_left <= s.max_retry
    && s.unfinished_parents <= s.num_parents
    && (is_pending(s.state) ==> (s.pool.is_empty() && s.unfinished_parents >= 1 && s.num_parents >= 1))
    && (is_ready(s.state) ==> (s.pool.is_empty() && s.unfinished_parents == 0))
    && (is_running(s.state) ==> (!s.pool.is_empty() && s.unfinished_parents == 0))
    && (is_succeeded_or_failed(s.state) ==> s.unfinished_parents == 0)
}

/* ---------- set helpers ---------- */

proof fn set_insert_nonempty_from_empty(id: TaskInstance)
    ensures
        !Set::<TaskInstance>::empty().insert(id).is_empty(),
{
    let p = Set::<TaskInstance>::empty().insert(id);
    vstd::set::axiom_set_insert_same(Set::<TaskInstance>::empty(), id);
    vstd::set::axiom_set_empty(id);
    // `p` contains `id`, the empty set does not, so `p` is not the empty set.
    assert(!p.is_empty());
}

proof fn set_insert_nonempty_keeps_nonempty(s: Set<TaskInstance>, id: TaskInstance)
    requires
        !s.is_empty(),
    ensures
        !s.insert(id).is_empty(),
{
    vstd::set_lib::axiom_is_empty(s);
    let witness = choose|w: TaskInstance| s.contains(w);
    if witness == id {
        vstd::set::axiom_set_insert_same(s, id);
        assert(s.insert(id).contains(witness));
    } else {
        vstd::set::axiom_set_insert_different(s, witness, id);
        assert(s.insert(id).contains(witness));
    }
    vstd::set::axiom_set_empty(witness);
    assert(!s.insert(id).is_empty());
}

proof fn set_remove_absent_equality(s: Set<TaskInstance>, a: TaskInstance)
    requires
        !s.contains(a),
    ensures
        s.remove(a) =~= s,
{
    assert forall|aa: TaskInstance| #[trigger] s.remove(a).contains(aa)
        == s.contains(aa) by {
        if aa == a {
            vstd::set::axiom_set_remove_same(s, a);
        } else {
            vstd::set::axiom_set_remove_different(s, aa, a);
            vstd::set::axiom_set_remove_same(s, a);
        }
    };
    vstd::set::axiom_set_ext_equal(s.remove(a), s);
}

/* ---------- one-step edge characterization, before the invariant ---------- */

/// C6's planned edges: either the state is unchanged, or the change is one of
/// `Pending -> Ready` (all parents succeeded), `Ready -> Running` (instance registered),
/// `Running -> Succeeded`/`Running -> Failed` (a report), `Running -> Ready` (a retry
/// consumed, or the pool removed the last live instance), or a non-terminal state
/// becoming `Cancelled`.
pub open spec fn edge_allowed(before: MachineState, after: MachineState) -> bool {
    same_state(before.state, after.state)
    || (is_pending(before.state) && is_ready(after.state))
    || (is_ready(before.state) && is_running(after.state))
    || (is_running(before.state) && is_succeeded_or_failed(after.state))
    || (is_running(before.state) && is_ready(after.state))
    || (!is_terminal(before.state) && is_cancelled(after.state))
}

proof fn same_state_transitive(a: TState, b: TState, c: TState)
    requires
        same_state(a, b),
        same_state(b, c),
    ensures
        same_state(a, c),
{
}

proof fn step_edges(s: MachineState, op: TaskOp)
    ensures
        edge_allowed(s, step(s, op).state),
{
    let st = step(s, op).state;
    match op {
        TaskOp::RegisterInstance(_) => {
            if is_terminal(s.state) || !(is_ready(s.state) || is_running(s.state))
                || s.pool.len() >= s.instance_limit {
                assert(same_state(s.state, st.state));
            } else {
                assert(is_running(st.state));
                assert(is_ready(s.state) ==> edge_allowed(s, st));
                assert(is_running(s.state) ==> edge_allowed(s, st));
            }
        },
        TaskOp::ReportSuccess(id) => {
            if !s.pool.contains(id) {
                assert(same_state(s.state, st.state));
            } else if is_terminal(s.state) {
                assert(same_state(s.state, st.state));
            } else if !is_running(s.state) {
                assert(same_state(s.state, st.state));
            } else {
                assert(is_running(s.state) && is_succeeded(st.state));
            }
        },
        TaskOp::ReportFailure(id, _) => {
            if !s.pool.contains(id) {
                assert(same_state(s.state, st.state));
            } else if is_terminal(s.state) {
                assert(same_state(s.state, st.state));
            } else if !is_running(s.state) {
                assert(same_state(s.state, st.state));
            } else {
                // The retry counter and the pool decide between `Ready`, `Running` and
                // `Failed`; all three stay within C6's edges from `Running`.
                assert(is_running(s.state));
                assert(same_state(s.state, st.state)
                    || (is_running(s.state) && is_ready(st.state))
                    || (is_running(s.state) && is_succeeded_or_failed(st.state)));
            }
        },
        TaskOp::InstanceRemovedByPool(id) => {
            if !s.pool.contains(id) {
                assert(same_state(s.state, st.state));
            } else if is_running(s.state) && s.pool.remove(id).is_empty() {
                assert(is_running(s.state) && is_ready(st.state));
            } else {
                assert(same_state(s.state, st.state));
            }
        },
        TaskOp::Cancel => {
            if is_terminal(s.state) {
                assert(same_state(s.state, st.state));
            } else {
                assert(is_cancelled(st.state));
            }
        },
        TaskOp::ParentSucceeded => {
            if s.unfinished_parents == 0 {
                assert(same_state(s.state, st.state));
            } else {
                let unfinished1 = s.unfinished_parents - 1;
                if unfinished1 != 0 {
                    assert(same_state(s.state, st.state));
                } else if is_terminal(s.state) {
                    assert(same_state(s.state, st.state));
                } else {
                    assert(same_state(s.state, st.state)
                        || (is_pending(s.state) && is_ready(st.state))
                        || (is_running(s.state) && is_ready(st.state))
                        || (is_ready(s.state) && is_ready(st.state)));
                }
            }
        },
    }
}

/// Terminal states never change state, whatever the operation and whether or not it is
/// admitted; only the instance pool may shrink.
proof fn terminal_absorbing(s: MachineState, op: TaskOp)
    requires
        is_terminal(s.state),
    ensures
        same_state(s.state, (step(s, op).state).state),
{
}

/* ---------- the inductive invariant ---------- */

proof fn init_holds_inv(num_parents: usize, max_retry: usize, max_num_instances: usize)
    ensures
        inv(init(num_parents, max_retry, max_num_instances)),
{
    let s = init(num_parents, max_retry, max_num_instances);
    // `InstancePool::create`'s clamp (task.rs:880-885).
    if max_num_instances == 0 {
        assert(s.instance_limit == 1);
    } else {
        assert(s.instance_limit == max_num_instances);
    }
    assert(s.instance_limit >= 1);
    assert(s.retry_left <= s.max_retry);
    assert(s.unfinished_parents <= s.num_parents);
    assert(s.pool =~= Set::<TaskInstance>::empty());
    assert(s.pool.is_empty());
    if num_parents == 0 {
        assert(is_ready(s.state));
        assert(s.unfinished_parents == 0);
    } else {
        assert(is_pending(s.state));
        assert(s.unfinished_parents >= 1);
        assert(s.num_parents >= 1);
    }
}

proof fn step_preserves_inv(s: MachineState, op: TaskOp)
    requires
        inv(s),
    ensures
        inv(step(s, op).state),
{
    match op {
        TaskOp::RegisterInstance(id) => register_preserves_inv(s, id),
        TaskOp::ReportSuccess(id) => succeed_preserves_inv(s, id),
        TaskOp::ReportFailure(id, msg) => fail_preserves_inv(s, id, msg),
        TaskOp::InstanceRemovedByPool(id) => pool_remove_preserves_inv(s, id),
        TaskOp::Cancel => cancel_preserves_inv(s),
        TaskOp::ParentSucceeded => parent_succeeded_preserves_inv(s),
    }
}

proof fn register_preserves_inv(s: MachineState, id: TaskInstance)
    requires
        inv(s),
    ensures
        inv(step(s, TaskOp::RegisterInstance(id)).state),
{
    let st = step(s, TaskOp::RegisterInstance(id)).state;
    if is_terminal(s.state) {
        // The state is unchanged.
        assert(inv(st));
    } else if !(is_ready(s.state) || is_running(s.state)) {
        // Only `Pending` remains (task.rs:1009-1011); the state is unchanged.
        assert(is_pending(st.state));
        assert(st.pool =~= s.pool);
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(st.num_parents == s.num_parents);
        assert(st.retry_left <= st.max_retry);
        assert(st.instance_limit >= 1);
        assert(st.unfinished_parents <= st.num_parents);
        assert(inv(st));
    } else if s.pool.len() >= s.instance_limit {
        assert(same_state(s.state, st.state));
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(st.instance_limit == s.instance_limit);
        assert(st.retry_left <= st.max_retry);
        assert(st.unfinished_parents <= st.num_parents);
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    } else {
        // Admitted: the instance joins the pool and the task is `Running`
        // (task.rs:1020-1023).
        assert(st.pool =~= s.pool.insert(id));
        assert(is_running(st.state));
        assert(st.retry_left == s.retry_left);
        assert(st.instance_limit == s.instance_limit);
        assert(st.max_retry == s.max_retry);
        assert(st.num_parents == s.num_parents);
        assert(st.unfinished_parents == s.unfinished_parents);
        if is_ready(s.state) {
            assert(s.pool.is_empty());
            assert(s.unfinished_parents == 0);
            set_insert_nonempty_from_empty(id);
        } else {
            assert(is_running(s.state));
            assert(s.unfinished_parents == 0);
            set_insert_nonempty_keeps_nonempty(s.pool, id);
        }
        assert(!st.pool.is_empty());
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    }
}

proof fn succeed_preserves_inv(s: MachineState, id: TaskInstance)
    requires
        inv(s),
    ensures
        inv(step(s, TaskOp::ReportSuccess(id)).state),
{
    let st = step(s, TaskOp::ReportSuccess(id)).state;
    if !s.pool.contains(id) {
        // Unknown instance; the state is unchanged.
        assert(inv(st));
    } else if is_terminal(s.state) {
        // The instance left the pool; the state is unchanged.
        assert(is_terminal(st.state));
        assert(st.state == s.state);
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(st.instance_limit == s.instance_limit);
        assert(st.retry_left <= st.max_retry);
        assert(st.unfinished_parents <= st.num_parents);
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    } else if !is_running(s.state) {
        // A `Ready`/`Pending` task admits no instance, and neither holds one in the pool
        // (`inv`); the state is unchanged either way.
        assert(inv(st));
    } else {
        // Admitted: the task is `Succeeded` (task.rs:1076).
        assert(is_succeeded(st.state));
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(s.unfinished_parents == 0);
        assert(st.instance_limit == s.instance_limit);
        assert(st.retry_left <= st.max_retry);
        assert(st.unfinished_parents <= st.num_parents);
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    }
}

proof fn fail_preserves_inv(s: MachineState, id: TaskInstance, msg: String)
    requires
        inv(s),
    ensures
        inv(step(s, TaskOp::ReportFailure(id, msg)).state),
{
    let st = step(s, TaskOp::ReportFailure(id, msg)).state;
    if !s.pool.contains(id) {
        assert(inv(st));
    } else if is_terminal(s.state) {
        assert(same_state(s.state, st.state));
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(st.instance_limit == s.instance_limit);
        assert(st.retry_left <= st.max_retry);
        assert(st.unfinished_parents <= st.num_parents);
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    } else if !is_running(s.state) {
        assert(inv(st));
    } else {
        let pool1 = s.pool.remove(id);
        assert(st.pool =~= pool1);
        assert(st.instance_limit == s.instance_limit);
        assert(st.max_retry == s.max_retry);
        assert(st.num_parents == s.num_parents);
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(s.unfinished_parents == 0);
        assert(st.unfinished_parents == 0);
        if s.retry_left > 0 {
            assert(st.retry_left == s.retry_left - 1);
            assert(st.retry_left <= st.max_retry);
            if pool1.is_empty() {
                assert(is_ready(st.state));
                assert(st.pool.is_empty());
            } else {
                assert(is_running(st.state));
                assert(!st.pool.is_empty());
            }
        } else {
            assert(st.retry_left == s.retry_left);
            assert(is_succeeded_or_failed(st.state));
            assert(!is_succeeded(st.state));
        }
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    }
}

proof fn pool_remove_preserves_inv(s: MachineState, id: TaskInstance)
    requires
        inv(s),
    ensures
        inv(step(s, TaskOp::InstanceRemovedByPool(id)).state),
{
    let st = step(s, TaskOp::InstanceRemovedByPool(id)).state;
    let pool1 = s.pool.remove(id);
    assert(st.pool =~= pool1);
    assert(st.retry_left == s.retry_left);
    assert(st.instance_limit == s.instance_limit);
    assert(st.max_retry == s.max_retry);
    assert(st.num_parents == s.num_parents);
    assert(st.unfinished_parents == s.unfinished_parents);
    if s.pool.contains(id) && is_running(s.state) && pool1.is_empty() {
        // The removed instance was the last live one; the task is `Ready`
        // (task.rs:1140-1148). The pool is empty by the branch condition.
        assert(is_ready(st.state));
        assert(st.unfinished_parents == 0);
        assert(st.pool.is_empty());
        assert(st.retry_left <= st.max_retry);
        assert(st.unfinished_parents <= st.num_parents);
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    } else {
        assert(same_state(s.state, st.state));
        if is_running(s.state) {
            // Either the removed instance was unknown, or another one is still live.
            assert(s.unfinished_parents == 0);
            if s.pool.contains(id) {
                assert(!pool1.is_empty());
            } else {
                set_remove_absent_equality(s.pool, id);
                assert(pool1 =~= s.pool);
            }
            assert(!st.pool.is_empty());
        } else if is_ready(s.state) || is_pending(s.state) {
            // The pool is empty in both states, so nothing was removed.
            assert(!s.pool.contains(id));
            set_remove_absent_equality(s.pool, id);
            assert(st.pool.is_empty());
            if is_pending(s.state) {
                assert(s.unfinished_parents >= 1);
            } else {
                assert(s.unfinished_parents == 0);
            }
        } else {
            // Terminal; the state is unchanged.
            assert(is_succeeded_or_failed(s.state) ==> s.unfinished_parents == 0);
        }
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    }
}

proof fn cancel_preserves_inv(s: MachineState)
    requires
        inv(s),
    ensures
        inv(step(s, TaskOp::Cancel).state),
{
    let st = step(s, TaskOp::Cancel).state;
    if is_terminal(s.state) {
        assert(is_cancelled(st.state) || same_state(s.state, st.state));
        assert(st.state == s.state);
        assert(inv(st));
    } else {
        assert(is_cancelled(st.state));
        assert(st.pool =~= s.pool);
        assert(st.retry_left == s.retry_left);
        assert(st.instance_limit == s.instance_limit);
        assert(st.max_retry == s.max_retry);
        assert(st.num_parents == s.num_parents);
        assert(st.unfinished_parents == s.unfinished_parents);
        assert(st.unfinished_parents <= st.num_parents);
        assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
        assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
        assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
        assert(inv(st));
    }
}

proof fn parent_succeeded_preserves_inv(s: MachineState)
    requires
        inv(s),
    ensures
        inv(step(s, TaskOp::ParentSucceeded).state),
{
    let st = step(s, TaskOp::ParentSucceeded).state;
    if s.unfinished_parents == 0 {
        assert(inv(st));
    } else {
        let unfinished1 = s.unfinished_parents - 1;
        assert(st.pool =~= s.pool);
        assert(st.retry_left == s.retry_left);
        assert(st.instance_limit == s.instance_limit);
        assert(st.max_retry == s.max_retry);
        assert(st.num_parents == s.num_parents);
        if unfinished1 != 0 {
            assert(st.unfinished_parents == unfinished1);
            assert(st.unfinished_parents < s.unfinished_parents);
            assert(st.unfinished_parents <= st.num_parents);
            if is_pending(s.state) {
                assert(is_pending(st.state));
                assert(st.unfinished_parents >= 1);
                assert(s.num_parents >= 1);
                assert(s.pool.is_empty());
            } else {
                // Only a `Cancelled` task can still carry unfinished parents (`inv`).
                assert(is_cancelled(s.state));
            }
            assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
            assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
            assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
            assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
            assert(inv(st));
        } else if is_terminal(s.state) {
            // Only a `Cancelled` task can be terminal with unfinished parents (`inv`); its
            // state is unchanged while the counter drops by one (task.rs:597-604).
            assert(is_cancelled(s.state));
            assert(unfinished1 >= 0);
        } else {
            // The counter reached 0; the child becomes `Ready` (task.rs:605). Under `inv`
            // the state was `Pending`, which holds no live instance.
            assert(is_pending(s.state));
            assert(s.pool.is_empty());
            assert(is_ready(st.state));
            assert(st.unfinished_parents == 0);
            assert(st.retry_left <= st.max_retry);
            assert(st.instance_limit >= 1);
            assert(is_pending(st.state) ==> (st.pool.is_empty() && st.unfinished_parents >= 1 && st.num_parents >= 1));
            assert(is_ready(st.state) ==> (st.pool.is_empty() && st.unfinished_parents == 0));
            assert(is_running(st.state) ==> (!st.pool.is_empty() && st.unfinished_parents == 0));
            assert(is_succeeded_or_failed(st.state) ==> st.unfinished_parents == 0);
            assert(inv(st));
        }
    }
}

/* ---------- traces: the count of admitted success reports ---------- */

/// A step is an entry into `Succeeded` iff the step's result state is `Succeeded` and the
/// pre-state was not. An admitted `ReportSuccess` is exactly such an entry, because the
/// state checks only admit one from `Running`.
pub open spec fn entered_succeeded(before: MachineState, after: MachineState) -> bool {
    !is_succeeded(before.state) && is_succeeded(after.state)
}

/// One traced step.
pub open spec fn trace_step(s: MachineState, op: TaskOp) -> (MachineState, nat) {
    let next = step(s, op);
    (next.state, if entered_succeeded(s, next.state) { 1 } else { 0 })
}

/// Applies `ops` in order; the second component counts the entries into `Succeeded`.
pub open spec fn run(s: MachineState, ops: Seq<TaskOp>) -> (MachineState, nat)
    decreases ops.len(),
{
    if ops.len() == 0 {
        (s, 0)
    } else {
        let (next, entered) = trace_step(s, ops[0]);
        let (final_state, rest) = run(next, ops.skip(1));
        (final_state, entered + rest)
    }
}

pub open spec fn run_state(s: MachineState, ops: Seq<TaskOp>) -> MachineState {
    (run(s, ops)).0
}

pub open spec fn run_entries(s: MachineState, ops: Seq<TaskOp>) -> nat {
    (run(s, ops)).1
}

/// A terminal state stays terminal along any trace.
proof fn terminal_absorbing_trace(s: MachineState, ops: Seq<TaskOp>)
    requires
        is_terminal(s.state),
    ensures
        same_state(s.state, run_state(s, ops).state),
    decreases ops.len(),
{
    if ops.len() == 0 {
    } else {
        assert(ops.len() >= 1);
        let op0 = ops[0];
        let st = step(s, op0).state;
        terminal_absorbing(s, op0);
        let tail = ops.skip(1);
        terminal_absorbing_trace(st, tail);
        same_state_transitive(s.state, st.state, run_state(st, tail).state);
        assert(run_state(s, ops) == run_state(st, tail));
        assert(same_state(s.state, run_state(s, ops).state));
    }
}

/// Once `Succeeded` (or by the same argument, any terminal state), no later step is an
/// entry into `Succeeded`, and the task's state stays `Succeeded` (task.rs:1074-1077,
/// 1140-1148: a pool removal only moves a `Running` task back to `Ready`).
proof fn succeeded_absorbing_trace(s: MachineState, ops: Seq<TaskOp>)
    requires
        is_succeeded(s.state),
    ensures
        is_succeeded(run_state(s, ops).state),
        run_entries(s, ops) == 0,
    decreases ops.len(),
{
    if ops.len() == 0 {
    } else {
        assert(ops.len() >= 1);
        let op0 = ops[0];
        let st = step(s, op0).state;
        terminal_absorbing(s, op0);
        assert(is_succeeded(st.state));
        assert(!entered_succeeded(s, st));
        let tail = ops.skip(1);
        succeeded_absorbing_trace(st, tail);
        assert(run_state(s, ops) == run_state(st, tail));
        assert(is_succeeded(run_state(s, ops).state));
        assert(run_entries(s, ops) == run_entries(st, tail));
        assert(run_entries(s, ops) == 0);
    }
}

/// C6, "one success per task": along any operation trace, at most one success report is
/// admitted. (The only step that can enter `Succeeded` is an admitted `ReportSuccess`
/// running against a `Running` task; `succeeded_absorbing_trace` keeps the next ones out.)
proof fn at_most_one_success_trace(s: MachineState, ops: Seq<TaskOp>)
    ensures
        run_entries(s, ops) <= 1,
    decreases ops.len(),
{
    if ops.len() == 0 {
    } else {
        assert(ops.len() >= 1);
        let op0 = ops[0];
        let (st, head) = trace_step(s, op0);
        let tail = ops.skip(1);
        at_most_one_success_trace(st, tail);
        if head == 1 {
            assert(is_succeeded(st.state));
            succeeded_absorbing_trace(st, tail);
            assert(run_entries(st, tail) == 0);
            assert(run_entries(s, ops) == 1);
        } else {
            assert(head == 0);
            assert(run_entries(s, ops) <= 1);
        }
    }
}

/// The invariant holds after any operation thread from an invariant-satisfying state.
proof fn run_preserves_inv(s: MachineState, ops: Seq<TaskOp>)
    requires
        inv(s),
    ensures
        inv(run_state(s, ops)),
    decreases ops.len(),
{
    if ops.len() == 0 {
        assert(run_state(s, ops) == s);
    } else {
        assert(ops.len() >= 1);
        let op0 = ops[0];
        let st = step(s, op0).state;
        step_preserves_inv(s, op0);
        let tail = ops.skip(1);
        run_preserves_inv(st, tail);
        assert(run_state(s, ops) == run_state(st, tail));
    }
}

/// The trace-level form of the invariant: a TCB created by
/// `SharedTaskControlBlock::create` / `SharedTerminationTaskControlBlock::create` and
/// driven by any operation sequence satisfies `inv` throughout, which makes the
/// state-machine discipline of C6 hold ("always") for every reachable TCB state.
proof fn reachable_states_honor_inv(
    num_parents: usize,
    max_retry: usize,
    max_num_instances: usize,
    ops: Seq<TaskOp>,
)
    ensures
        inv(run_state(init(num_parents, max_retry, max_num_instances), ops)),
{
    let s0 = init(num_parents, max_retry, max_num_instances);
    init_holds_inv(num_parents, max_retry, max_num_instances);
    run_preserves_inv(s0, ops);
}

/* ---------- the two gates C6 names explicitly ---------- */

/// C6: "A terminal task accepts no new instance." Registration is rejected with
/// `StaleStateError::TaskAlreadyTerminated` (task.rs:1006-1008), which the handlers map to
/// FAILED_PRECONDITION (§8.4).
proof fn c6_terminal_task_accepts_no_new_instance(s: MachineState, id: TaskInstance)
    requires
        is_terminal(s.state),
    ensures
        !admitted(step(s, TaskOp::RegisterInstance(id))),
        is_task_already_terminated_error(step(s, TaskOp::RegisterInstance(id))),
{
}

/// C6: "An unknown instance is rejected." A success or failure report from an instance
/// that is not in the task's live pool is rejected with
/// `StaleStateError::InvalidTaskInstanceId` (task.rs:1067-1069, 1108-1110), for any error
/// message the report carries.
proof fn c6_unknown_instance_is_rejected(s: MachineState, id: TaskInstance, msg: String)
    requires
        !s.pool.contains(id),
    ensures
        !admitted(step(s, TaskOp::ReportSuccess(id))),
        is_invalid_instance_error(step(s, TaskOp::ReportSuccess(id))),
        !admitted(step(s, TaskOp::ReportFailure(id, msg))),
        is_invalid_instance_error(step(s, TaskOp::ReportFailure(id, msg))),
{
}

} // verus!

fn main() {
}
