use vstd::prelude::*;

use crate::error::CacheError;
use crate::task_state::{is_terminal, TaskState};
use crate::tcb::{TaskControlBlock, TaskControlBlockBase};

verus! {

broadcast use vstd::set::group_set_axioms;

// The functions below are verification harnesses. Each one builds a task, performs the
// operations that C6 talks about, and asserts the claimed outcome. They are checked by Verus
// and never run.

/// A task that is `Ready` with no live instance and no parents.
fn ready_task() -> (t: TaskControlBlock)
    ensures
        t.inv(),
        t.base.state == TaskState::Ready,
        t.base.instance_pool.instance_ids@.is_empty(),
{
    TaskControlBlock::new_regular(0, 0)
}

/// A task that is `Running` with one live instance, instance 1.
fn running_task() -> (t: TaskControlBlock)
    ensures
        t.inv(),
        t.base.state == TaskState::Running,
        t.base.instance_pool.instance_ids@ == Set::<u64>::empty().insert(1),
        t.base.retry_counter.retry_count == 0,
{
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    t
}

/// A task that is `Succeeded` with no live instance.
fn succeeded_task() -> (t: TaskControlBlock)
    ensures
        t.inv(),
        t.base.state == TaskState::Succeeded,
        t.base.instance_pool.instance_ids@.is_empty(),
{
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    let r = t.base.succeed_task_instance(1);
    assert(r.is_ok());
    t
}

/// A task that is `Failed` with no live instance and no retry left.
fn failed_task() -> (t: TaskControlBlock)
    ensures
        t.inv(),
        t.base.state == TaskState::Failed,
        t.base.instance_pool.instance_ids@.is_empty(),
{
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    let r = t.base.fail_task_instance(1);
    assert(match r {
        Ok(state) => state == TaskState::Failed,
        Err(_) => false,
    });
    t
}

/// A task that was cancelled while `Pending`, so it still has an unfinished parent.
fn cancelled_pending_task() -> (t: TaskControlBlock)
    ensures
        t.inv(),
        t.base.state == TaskState::Cancelled,
        t.num_unfinished_parents == 1,
{
    let mut t = TaskControlBlock::new_regular(1, 0);
    t.base.cancel_non_terminal();
    t
}

/// A task that was cancelled while `Running` with two live instances.
fn cancelled_running_task() -> (t: TaskControlBlock)
    ensures
        t.inv(),
        t.base.state == TaskState::Cancelled,
        t.base.instance_pool.instance_ids@ == Set::<u64>::empty().insert(1).insert(2),
{
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    let r = t.base.register_task_instance(2);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Running);
    t.base.cancel_non_terminal();
    t
}

/// C6 edge: the last parent's completion moves a `Pending` task to `Ready`.
fn c6_pending_to_ready() {
    let mut t = TaskControlBlock::new_regular(2, 0);
    assert(t.base.state == TaskState::Pending);
    assert(t.num_unfinished_parents == 2);

    let r = t.parent_completed();
    assert(r.is_ok());
    assert(t.base.state == TaskState::Pending);
    assert(t.num_unfinished_parents == 1);

    let r = t.parent_completed();
    assert(r.is_ok());
    assert(t.base.state == TaskState::Ready);
    assert(t.num_unfinished_parents == 0);
}

/// C6 edge: a commit or cleanup task starts `Ready` and accepts an instance.
fn c6_termination_task_starts_ready() {
    let mut t = TaskControlBlock::new_termination(0);
    assert(t.base.state == TaskState::Ready);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Running);
}

/// C6 edge: a `Pending` task accepts no instance until its parents are done.
fn c6_pending_accepts_no_instance() {
    let mut t = TaskControlBlock::new_regular(1, 0);
    let r = t.base.register_task_instance(1);
    assert(match r {
        Err(CacheError::TaskNotReady) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Pending);
    assert(t.base.instance_pool.instance_ids@.is_empty());
}

/// C6 edge: registering an instance moves a `Ready` task to `Running`.
fn c6_ready_to_running() {
    let mut t = ready_task();
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Running);
}

/// C6 edge: a second instance keeps a `Running` task `Running`.
fn c6_running_to_running() {
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Running);
    let r = t.base.register_task_instance(2);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Running);
}

/// C6 edge: a success report moves a `Running` task to `Succeeded`.
fn c6_running_to_succeeded() {
    let mut t = running_task();
    let r = t.base.succeed_task_instance(1);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Succeeded);
}

/// C6 edge: a failure with no retry left moves a `Running` task to `Failed`.
fn c6_running_to_failed() {
    let mut t = running_task();
    let r = t.base.fail_task_instance(1);
    assert(match r {
        Ok(state) => state == TaskState::Failed,
        Err(_) => false,
    });
    assert(t.base.state == TaskState::Failed);
}

/// C6 edge: a failure with a retry left and no other live instance moves the task to `Ready`.
fn c6_running_to_ready_on_retry() {
    let mut t = TaskControlBlock::new_regular(0, 1);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    let r = t.base.fail_task_instance(1);
    assert(match r {
        Ok(state) => state == TaskState::Ready,
        Err(_) => false,
    });
    assert(t.base.state == TaskState::Ready);
    assert(t.base.retry_counter.retry_count == 0);
}

/// C6 edge: removing the last live instance of a `Running` task moves it to `Ready`.
fn c6_running_to_ready_on_instance_removal() {
    let mut t = running_task();
    let removed = t.base.force_remove_task_instance(1);
    assert(removed);
    assert(t.base.state == TaskState::Ready);
}

/// C6 edges: a cancel moves each non-terminal state to `Cancelled`.
fn c6_cancel_edges() {
    let mut pending = TaskControlBlock::new_regular(1, 0);
    pending.base.cancel_non_terminal();
    assert(pending.base.state == TaskState::Cancelled);

    let mut ready = ready_task();
    ready.base.cancel_non_terminal();
    assert(ready.base.state == TaskState::Cancelled);

    let mut running = running_task();
    running.base.cancel_non_terminal();
    assert(running.base.state == TaskState::Cancelled);
}

/// C6: a terminal task accepts no new instance.
fn c6_terminal_accepts_no_instance() {
    let mut succeeded = succeeded_task();
    let r = succeeded.base.register_task_instance(2);
    assert(match r {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(succeeded.base.state == TaskState::Succeeded);

    let mut failed = failed_task();
    let r = failed.base.register_task_instance(2);
    assert(match r {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(failed.base.state == TaskState::Failed);

    let mut cancelled = cancelled_pending_task();
    let r = cancelled.base.register_task_instance(2);
    assert(match r {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(cancelled.base.state == TaskState::Cancelled);
}

/// C6: a terminal state is final. Reports from the live instances of a cancelled task are
/// rejected, and cancel and instance removal leave the state `Cancelled`.
fn c6_terminal_state_is_final() {
    let mut t = cancelled_running_task();

    let r = t.base.succeed_task_instance(1);
    assert(match r {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Cancelled);

    let r = t.base.fail_task_instance(2);
    assert(match r {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Cancelled);

    let r = t.base.register_task_instance(3);
    assert(match r {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Cancelled);

    t.base.cancel_non_terminal();
    assert(t.base.state == TaskState::Cancelled);

    let removed = t.base.force_remove_task_instance(3);
    assert(!removed);
    assert(t.base.state == TaskState::Cancelled);
}

/// C6: one success per task. Two live instances report success, only the first is accepted, and
/// the second report cannot revive or re-succeed the task.
fn c6_one_success_per_task() {
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    let r = t.base.register_task_instance(2);
    assert(r.is_ok());
    assert(t.base.state == TaskState::Running);
    assert(t.base.instance_pool.instance_ids@.contains(1));
    assert(t.base.instance_pool.instance_ids@.contains(2));

    let first = t.base.succeed_task_instance(1);
    assert(first.is_ok());
    assert(t.base.state == TaskState::Succeeded);

    let second = t.base.succeed_task_instance(2);
    assert(match second {
        Err(CacheError::TaskAlreadyTerminated) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Succeeded);

    let duplicate = t.base.succeed_task_instance(1);
    assert(match duplicate {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Succeeded);
}

/// C6: an unknown instance is rejected by every report, and none of them changes the state.
fn c6_unknown_instance_rejected() {
    let mut t = ready_task();
    let before = t.base.state;

    let r = t.base.succeed_task_instance(7);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    assert(t.base.state == before);

    let r = t.base.fail_task_instance(7);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    assert(t.base.state == before);

    let r = t.base.admit_success(7);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    assert(t.base.state == before);

    let removed = t.base.force_remove_task_instance(7);
    assert(!removed);
    assert(t.base.state == before);
    assert(t.base.instance_pool.instance_ids@.is_empty());
}

/// C6: a report from an instance that has left the pool is rejected as unknown, even though
/// another instance of the same task is still live.
fn c6_removed_instance_report_rejected() {
    let mut t = TaskControlBlock::new_regular(0, 0);
    let r = t.base.register_task_instance(1);
    assert(r.is_ok());
    let r = t.base.register_task_instance(2);
    assert(r.is_ok());

    let removed = t.base.force_remove_task_instance(1);
    assert(removed);
    assert(t.base.state == TaskState::Running);

    let r = t.base.succeed_task_instance(1);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Running);

    let r = t.base.fail_task_instance(1);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Running);
    assert(t.base.instance_pool.instance_ids@.contains(2));
}

/// C6, defensive branch: a parent that completes after the child was cancelled does not move the
/// terminal child back to `Ready`; production reports an internal error.
fn c6_cancelled_child_is_not_resurrected() {
    let mut t = cancelled_pending_task();
    let r = t.parent_completed();
    assert(match r {
        Err(CacheError::TaskGraphCorrupted) => true,
        _ => false,
    });
    assert(t.base.state == TaskState::Cancelled);
    assert(t.num_unfinished_parents == 0);
}

/// The invariant of the base control block is inductive over the operations that do not touch
/// parent bookkeeping. Each call is checked against the previous postcondition.
fn c6_base_invariant_is_inductive(b: &mut TaskControlBlockBase, instance_id: u64)
    requires
        old(b).inv(),
    ensures
        final(b).inv(),
{
    let _ = b.register_task_instance(instance_id);
    let _ = b.admit_success(instance_id);
    let _ = b.succeed_task_instance(instance_id);
    let _ = b.fail_task_instance(instance_id);
    let _ = b.force_remove_task_instance(instance_id);
    b.cancel_non_terminal();
}

/// C6, general form: no two success reports can both be accepted for a task.
fn c6_no_second_success(b: &mut TaskControlBlockBase, first: u64, second: u64)
    requires
        old(b).inv(),
    ensures
        final(b).inv(),
{
    let first_result = b.succeed_task_instance(first);
    let second_result = b.succeed_task_instance(second);
    assert(!(first_result.is_ok() && second_result.is_ok()));
}

/// C6, general form: a terminal state is absorbing. Every operation leaves the state as it was.
fn c6_terminal_state_absorbs(b: &mut TaskControlBlockBase, instance_id: u64)
    requires
        old(b).inv(),
        is_terminal(old(b).state),
    ensures
        final(b).inv(),
        final(b).state == old(b).state,
{
    let _ = b.register_task_instance(instance_id);
    let _ = b.admit_success(instance_id);
    let _ = b.succeed_task_instance(instance_id);
    let _ = b.fail_task_instance(instance_id);
    let _ = b.force_remove_task_instance(instance_id);
    b.cancel_non_terminal();
}

/// C6, general form: an unknown instance is rejected by every report, which leaves the state and
/// the live instances alone.
fn c6_unknown_instance_is_rejected(b: &mut TaskControlBlockBase, instance_id: u64)
    requires
        old(b).inv(),
        !old(b).instance_pool.instance_ids@.contains(instance_id),
    ensures
        final(b).inv(),
        final(b).state == old(b).state,
        final(b).instance_pool.instance_ids@ =~= old(b).instance_pool.instance_ids@,
{
    let r = b.succeed_task_instance(instance_id);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    let r = b.fail_task_instance(instance_id);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    let r = b.admit_success(instance_id);
    assert(match r {
        Err(CacheError::InvalidTaskInstanceId) => true,
        _ => false,
    });
    let removed = b.force_remove_task_instance(instance_id);
    assert(!removed);
}

}
