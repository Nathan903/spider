//! Per-task state and instance safety at the task lock, with reset excluded.
//!
//! `verify.py` expands `source!` from the current Rust sources before invoking Verus.

use std::collections::HashSet;

use vstd::prelude::*;

verus! {

broadcast use {
    vstd::set::group_set_axioms,
    vstd::std_specs::hash::group_hash_axioms,
};

source!("TaskInstanceId");
source!("TaskState");
source!("InstancePool");
source!("RetryCounter");
source!("TaskControlBlockBase");
source!("TaskControlBlock");
source!("TerminationTaskControlBlock");

// Verus does not infer the contracts of the derived implementations for this enum.
impl Clone for TaskState {
    fn clone(&self) -> (result: Self)
        ensures result == *self,
    {
        match self {
            Self::Pending => Self::Pending,
            Self::Ready => Self::Ready,
            Self::Running => Self::Running,
            Self::Succeeded => Self::Succeeded,
            Self::Failed(message) => Self::Failed(message.clone()),
            Self::Cancelled => Self::Cancelled,
        }
    }
}

impl vstd::std_specs::cmp::PartialEqSpecImpl for TaskState {
    open spec fn obeys_eq_spec() -> bool {
        true
    }

    open spec fn eq_spec(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Failed(a), Self::Failed(b)) => a@ == b@,
            _ => *self == *other,
        }
    }
}

impl PartialEq for TaskState {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Failed(a), Self::Failed(b)) => <String as PartialEq>::eq(a, b),
            (Self::Pending, Self::Pending)
            | (Self::Ready, Self::Ready)
            | (Self::Running, Self::Running)
            | (Self::Succeeded, Self::Succeeded)
            | (Self::Cancelled, Self::Cancelled) => true,
            _ => false,
        }
    }
}

type TdlContext = ();
type TimeoutPolicy = ();

struct ExecutionPolicy {
    max_num_instances: usize,
    max_num_retry: usize,
}

/// Error variants used by the projected code. The payloads and `From` mappings match `cache/error.rs`.
pub enum CacheError {
    Internal(InternalError),
    StaleState(StaleStateError),
    ReportRejected(ReportRejection),
}

pub enum InternalError {
    TaskNotReady,
    TaskNotRunning,
    TaskGraphCorrupted(String),
}

pub enum StaleStateError {
    TaskAlreadyTerminated(TaskState),
    TaskInstanceLimitExceeded,
    InvalidTaskInstanceId,
}

pub enum ReportRejection {
    OutputsLengthMismatch { expected: usize, actual: usize },
}

impl InternalError {
    fn into(self) -> (result: CacheError)
        ensures result == CacheError::Internal(self),
    {
        CacheError::Internal(self)
    }
}

impl StaleStateError {
    fn into(self) -> (result: CacheError)
        ensures result == CacheError::StaleState(self),
    {
        CacheError::StaleState(self)
    }
}

impl ReportRejection {
    fn into(self) -> (result: CacheError)
        ensures result == CacheError::ReportRejected(self),
    {
        CacheError::ReportRejected(self)
    }
}

/// Specializes `std::cmp::max` to the instance limit's integer type.
fn max(a: usize, b: usize) -> (maximum: usize)
    ensures maximum == if a >= b { a } else { b },
{
    if a >= b { a } else { b }
}

/// Identifies the absorbing task states.
pub open spec fn terminal(state: TaskState) -> bool {
    matches!(state, TaskState::Succeeded | TaskState::Failed(_) | TaskState::Cancelled)
}

/// Counts a committed success as a write of `Succeeded`, even if the handler later fails.
spec fn success_indicator(state: TaskState) -> nat {
    if state is Succeeded { 1 } else { 0 }
}

/// Permits the task state changes described by §8.5 and counts the success, if any, in this step.
spec fn phase_step(before: TaskState, after: TaskState, commits_success: bool) -> bool {
    let valid_edge = before == after || match before {
        TaskState::Pending => matches!(after, TaskState::Ready | TaskState::Cancelled),
        TaskState::Ready => matches!(after, TaskState::Running | TaskState::Cancelled),
        TaskState::Running => matches!(
            after, TaskState::Ready | TaskState::Succeeded | TaskState::Failed(_) | TaskState::Cancelled,
        ),
        _ => false,
    };
    valid_edge && success_indicator(after) == success_indicator(before)
        + if commits_success { 1nat } else { 0nat }
}

/// Keeps the task pending until a parent completion drains its unfinished-parent counter.
spec fn base_step(before: TaskState, after: TaskState, commits_success: bool) -> bool {
    phase_step(before, after, commits_success) && !(before is Pending && after is Ready)
}

/// Relates a regular task's state to the unfinished-parent counter in its own control block.
spec fn parent_count_ok(state: TaskState, unfinished: usize) -> bool {
    state is Cancelled || (state is Pending <==> unfinished > 0)
}

/// Shows that a base operation preserves the counter invariant when the counter stays fixed.
proof fn base_step_keeps_parent_count(
    before: TaskState,
    after: TaskState,
    unfinished: usize,
    commits_success: bool,
)
    requires
        parent_count_ok(before, unfinished),
        base_step(before, after, commits_success),
    ensures parent_count_ok(after, unfinished),
{
}

}

#[verus_verify]
impl TaskState {
    #[verus_spec(result => ensures result == terminal(*self))]
    source!("TaskState::is_terminal");
}

#[verus_verify]
impl InstancePool {
    #[verus_spec(pool => ensures
        pool.instance_ids@ == Set::<TaskInstanceId>::empty(),
        pool.max_num_instances == if max_num_instances < 1 { 1 } else { max_num_instances },
    )]
    source!("InstancePool::create");

    #[verus_spec(full => ensures full == (self.instance_ids@.len() >= self.max_num_instances))]
    source!("InstancePool::is_full");

    #[verus_spec(ensures
        final(self).instance_ids@ == old(self).instance_ids@.insert(instance_id),
        final(self).max_num_instances == old(self).max_num_instances,
    )]
    source!("InstancePool::add");

    #[verus_spec(found => ensures
        found == old(self).instance_ids@.contains(instance_id),
        final(self).instance_ids@ == old(self).instance_ids@.remove(instance_id),
        final(self).max_num_instances == old(self).max_num_instances,
    )]
    source!("InstancePool::remove");

    #[verus_spec(found => ensures found == self.instance_ids@.contains(instance_id))]
    source!("InstancePool::contains");

    #[verus_spec(empty => ensures empty == self.instance_ids@.is_empty())]
    source!("InstancePool::is_empty");
}

#[verus_verify]
impl RetryCounter {
    #[verus_spec(result => ensures result.retry_count == max_num_retries_allowed)]
    source!("RetryCounter::new");

    #[verus_spec(left => ensures
        left == old(self).retry_count,
        final(self).retry_count == if left > 0 { left - 1 } else { 0int },
        final(self).max_num_retries_allowed == old(self).max_num_retries_allowed,
    )]
    source!("RetryCounter::retry");
}

verus! {

impl TaskControlBlockBase {
    /// # Returns
    ///
    /// The live instance IDs at the task lock.
    spec fn live(&self) -> Set<TaskInstanceId> {
        self.instance_pool.instance_ids@
    }

    /// # Returns
    ///
    /// The result of the registration guard, in check order.
    spec fn registration_check(&self) -> Result<(), CacheError> {
        if terminal(self.state) {
            Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(self.state)))
        } else if self.state is Pending {
            Err(CacheError::Internal(InternalError::TaskNotReady))
        } else if self.live().len() >= self.instance_pool.max_num_instances {
            Err(CacheError::StaleState(StaleStateError::TaskInstanceLimitExceeded))
        } else {
            Ok(())
        }
    }

    /// # Returns
    ///
    /// The result of the report guard, before any instance removal.
    spec fn report_check(&self, id: TaskInstanceId) -> Result<(), CacheError> {
        if !self.live().contains(id) {
            Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId))
        } else if terminal(self.state) {
            Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(self.state)))
        } else if !(self.state is Running) {
            Err(CacheError::Internal(InternalError::TaskNotRunning))
        } else {
            Ok(())
        }
    }
}

}

#[verus_verify]
impl TaskControlBlockBase {
    #[verus_spec(result => ensures
        result == old(self).registration_check(),
        registration_effect(old(self), final(self), instance_id, result is Ok),
    )]
    source!("TaskControlBlockBase::register_task_instance");

    #[verus_spec(result => ensures result == self.registration_check())]
    source!("TaskControlBlockBase::ensure_registrable");

    #[verus_spec(
        requires old(self).registration_check() is Ok,
        ensures registration_effect(old(self), final(self), instance_id, true),
    )]
    source!("TaskControlBlockBase::add_task_instance");

    #[verus_spec(result => ensures
        result == old(self).report_check(instance_id),
        final(self).state == old(self).state,
        result is Ok ==> *final(self) == *old(self),
        final(self).retry_counter == old(self).retry_counter,
        final(self).live() == if terminal(old(self).state) {
            old(self).live().remove(instance_id)
        } else {
            old(self).live()
        },
    )]
    source!("TaskControlBlockBase::admit_success");

    #[verus_spec(result => ensures
        result == old(self).report_check(instance_id),
        base_step(old(self).state, final(self).state, result is Ok),
        result is Err ==> final(self).state == old(self).state,
        final(self).live() == old(self).live().remove(instance_id),
        final(self).retry_counter == old(self).retry_counter,
    )]
    source!("TaskControlBlockBase::succeed_task_instance");

    #[verus_spec(result => ensures
        result == match old(self).report_check(task_instance_id) {
            Ok(()) => Ok(final(self).state),
            Err(error) => Err(error),
        },
        base_step(old(self).state, final(self).state, false),
        final(self).live() == old(self).live().remove(task_instance_id),
        final(self).state == if result is Err {
            old(self).state
        } else if old(self).retry_counter.retry_count == 0 {
            TaskState::Failed(error_message)
        } else if final(self).live().is_empty() {
            TaskState::Ready
        } else {
            TaskState::Running
        },
        final(self).retry_counter.retry_count == if result is Ok && old(self).retry_counter.retry_count > 0 {
            old(self).retry_counter.retry_count - 1
        } else {
            old(self).retry_counter.retry_count as int
        },
    )]
    source!("TaskControlBlockBase::fail_task_instance");

    #[verus_spec(found => ensures
        found == old(self).live().contains(instance_id),
        final(self).live() == old(self).live().remove(instance_id),
        final(self).retry_counter == old(self).retry_counter,
        final(self).state == if found && old(self).state is Running && final(self).live().is_empty() {
            TaskState::Ready
        } else {
            old(self).state
        },
        base_step(old(self).state, final(self).state, false),
    )]
    source!("TaskControlBlockBase::force_remove_task_instance");

    #[verus_spec(ensures
        final(self).state == if terminal(old(self).state) { old(self).state } else { TaskState::Cancelled },
        final(self).instance_pool == old(self).instance_pool,
        final(self).retry_counter == old(self).retry_counter,
        base_step(old(self).state, final(self).state, false),
    )]
    source!("TaskControlBlockBase::cancel_non_terminal");
}

verus! {

/// Specifies the state and pool effects of an instance registration under the task lock.
spec fn registration_effect(
    before: &TaskControlBlockBase,
    after: &TaskControlBlockBase,
    id: TaskInstanceId,
    registered: bool,
) -> bool {
    &&& base_step(before.state, after.state, false)
    &&& after.retry_counter == before.retry_counter
    &&& after.instance_pool.max_num_instances == before.instance_pool.max_num_instances
    &&& if registered {
        before.registration_check() is Ok && after.state is Running
            && after.live() == before.live().insert(id)
    } else {
        *after == *before
    }
}

/// Initializes the task state from the number of parents, before the control block is shared.
fn create_regular(num_parents: usize, max_num_instances: usize, max_num_retry: usize)
    -> (tcb: TaskControlBlock)
    ensures
        tcb.base.state == if num_parents == 0 { TaskState::Ready } else { TaskState::Pending },
        tcb.num_unfinished_parents == num_parents,
        parent_count_ok(tcb.base.state, tcb.num_unfinished_parents),
        tcb.base.live() == Set::<TaskInstanceId>::empty(),
        tcb.base.instance_pool.max_num_instances == if max_num_instances < 1 { 1 } else { max_num_instances },
        tcb.base.retry_counter.retry_count == max_num_retry,
{
    source!("regular_initial_state");
    let tdl_context = ();
    let instance_pool = InstancePool::create(max_num_instances);
    let retry_counter = RetryCounter::new(max_num_retry);
    let timeout_policy = ();
    let tcb =
    source!("regular_initializer");
    tcb
}

/// Initializes a commit or cleanup task before the control block is shared.
fn create_termination(execution_policy: ExecutionPolicy) -> (base: TaskControlBlockBase)
    ensures
        base.state is Ready,
        base.live() == Set::<TaskInstanceId>::empty(),
        base.instance_pool.max_num_instances == if execution_policy.max_num_instances < 1 {
            1
        } else {
            execution_policy.max_num_instances
        },
        base.retry_counter.retry_count == execution_policy.max_num_retry,
{
    let tcb =
    source!("termination_initializer");
    tcb.base
}

/// Keeps the registration guard and insertion on the same side of the task lock.
///
/// `inputs` is the result of fetching inputs while the caller holds that lock.
fn register_regular(
    tcb: &mut TaskControlBlock,
    instance_id: TaskInstanceId,
    inputs: Result<(), CacheError>,
) -> (result: Result<(), CacheError>)
    ensures
        result == match old(tcb).base.registration_check() { Ok(()) => inputs, Err(error) => Err(error) },
        registration_effect(&old(tcb).base, &final(tcb).base, instance_id, result is Ok),
        final(tcb).num_unfinished_parents == old(tcb).num_unfinished_parents,
{
    source!("register_regular");
    Ok(())
}

/// Specifies the regular success checks that precede the write of `Succeeded`.
spec fn regular_report_check(
    tcb: &TaskControlBlockBase,
    id: TaskInstanceId,
    expected: usize,
    actual: usize,
) -> Result<(), CacheError> {
    if expected != actual {
        Err(CacheError::ReportRejected(ReportRejection::OutputsLengthMismatch { expected, actual }))
    } else {
        tcb.report_check(id)
    }
}

/// Checks a regular success report without reserving the success.
fn admit_regular(
    tcb: &mut TaskControlBlock,
    instance_id: TaskInstanceId,
    expected_outputs: usize,
    num_task_outputs: usize,
) -> (result: Result<(), CacheError>)
    ensures
        result == regular_report_check(&old(tcb).base, instance_id, expected_outputs, num_task_outputs),
        final(tcb).base.state == old(tcb).base.state,
        final(tcb).num_unfinished_parents == old(tcb).num_unfinished_parents,
        result is Ok || num_task_outputs != expected_outputs ==> *final(tcb) == *old(tcb),
{
    source!("admit_regular");
}

/// Rechecks a regular success report at the point where the state can become `Succeeded`.
fn succeed_regular(
    tcb: &mut TaskControlBlock,
    instance_id: TaskInstanceId,
    expected_outputs: usize,
    num_task_outputs: usize,
) -> (result: Result<(), CacheError>)
    ensures
        result == regular_report_check(&old(tcb).base, instance_id, expected_outputs, num_task_outputs),
        base_step(old(tcb).base.state, final(tcb).base.state, result is Ok),
        result is Err ==> final(tcb).base.state == old(tcb).base.state,
        final(tcb).num_unfinished_parents == old(tcb).num_unfinished_parents,
        if num_task_outputs == expected_outputs {
            final(tcb).base.live() == old(tcb).base.live().remove(instance_id)
        } else {
            *final(tcb) == *old(tcb)
        },
{
    source!("succeed_regular");
    Ok(())
}

/// Applies exactly one iteration of the parent's successor loop, under the successor's lock.
///
/// # Returns
///
/// Whether the successor became ready, on success.
fn parent_finished(child_tcb: &mut TaskControlBlock) -> (result: Result<bool, CacheError>)
    requires parent_count_ok(old(child_tcb).base.state, old(child_tcb).num_unfinished_parents),
    ensures
        parent_count_ok(final(child_tcb).base.state, final(child_tcb).num_unfinished_parents),
        phase_step(old(child_tcb).base.state, final(child_tcb).base.state, false),
        final(child_tcb).base.instance_pool == old(child_tcb).base.instance_pool,
        final(child_tcb).base.retry_counter == old(child_tcb).base.retry_counter,
        final(child_tcb).num_unfinished_parents == if old(child_tcb).num_unfinished_parents > 0 {
            old(child_tcb).num_unfinished_parents - 1
        } else {
            0int
        },
        (result is Err) <==> (old(child_tcb).num_unfinished_parents == 0
            || (old(child_tcb).num_unfinished_parents == 1 && terminal(old(child_tcb).base.state))),
        (result matches Ok(true)) <==> (old(child_tcb).base.state is Pending && final(child_tcb).num_unfinished_parents == 0),
        if result matches Ok(true) {
            final(child_tcb).base.state is Ready
        } else {
            final(child_tcb).base.state == old(child_tcb).base.state
        },
{
    source!("parent_finished");
    Ok(true)
}

/// Counts committed successes in the first `len` steps of a history.
spec fn count_successes(commits: Seq<bool>, len: nat) -> nat
    decreases len,
{
    if len == 0 { 0 } else {
        let prev = (len - 1) as nat;
        count_successes(commits, prev) + if commits[prev as int] { 1nat } else { 0nat }
    }
}

/// Extends the per-operation guarantees to an arbitrary finite history of a single control block.
proof fn at_most_one_success(states: Seq<TaskState>, commits: Seq<bool>, len: nat)
    requires
        len <= commits.len(),
        states.len() == commits.len() + 1,
        states[0] is Pending || states[0] is Ready,
        forall|idx: int| 0 <= idx < commits.len() ==>
            phase_step(states[idx], states[idx + 1], #[trigger] commits[idx]),
    ensures
        count_successes(commits, len) == success_indicator(states[len as int]),
        count_successes(commits, len) <= 1,
    decreases len,
{
    if len > 0 {
        let prev = (len - 1) as nat;
        at_most_one_success(states, commits, prev);
        assert(phase_step(states[prev as int], states[len as int], commits[prev as int]));
    }
}

/// Witnesses both cancellation edges omitted from the C6 row.
fn cancellation_before_running() {
    let mut pending = create_regular(1, 1, 0);
    let mut ready = create_regular(0, 1, 0);
    assert(pending.base.state is Pending);
    assert(ready.base.state is Ready);

    pending.base.cancel_non_terminal();
    ready.base.cancel_non_terminal();
    assert(pending.base.state is Cancelled);
    assert(ready.base.state is Cancelled);
}

/// Witnesses a return to `Ready` with no retry budget.
fn force_remove_last_without_retry() {
    let mut task = create_termination(ExecutionPolicy { max_num_instances: 1, max_num_retry: 0 });
    let registered = task.register_task_instance(1);
    assert(registered is Ok);
    assert(task.state is Running && task.retry_counter.retry_count == 0);

    let removed = task.force_remove_task_instance(1);
    assert(removed);
    assert(task.state is Ready && task.retry_counter.retry_count == 0);
    let late = task.succeed_task_instance(1);
    assert(late matches Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId)));
}

/// Checks a replay and a still-live straggler after another instance succeeds.
fn duplicate_and_straggler() {
    let mut task = create_regular(2, 2, 0);
    let first_parent = parent_finished(&mut task);
    assert(first_parent matches Ok(false));
    assert(task.base.state is Pending);
    let last_parent = parent_finished(&mut task);
    assert(last_parent matches Ok(true));
    assert(task.base.state is Ready);

    let first_instance = register_regular(&mut task, 1, Ok(()));
    let second_instance = register_regular(&mut task, 2, Ok(()));
    assert(first_instance is Ok && second_instance is Ok);
    let admitted = admit_regular(&mut task, 2, 0, 0);
    assert(admitted is Ok);

    let first_success = succeed_regular(&mut task, 1, 0, 0);
    assert(first_success is Ok);
    let replay = succeed_regular(&mut task, 1, 0, 0);
    assert(replay matches Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId)));
    let straggler = succeed_regular(&mut task, 2, 0, 0);
    assert(straggler matches Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(TaskState::Succeeded))));
    let late_registration = register_regular(&mut task, 3, Ok(()));
    assert(late_registration matches Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(TaskState::Succeeded))));
    assert(task.base.state is Succeeded);
}

}
