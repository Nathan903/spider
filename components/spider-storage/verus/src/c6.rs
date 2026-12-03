//! Invariant C6 of the storage design ("task state machine, and one success per task"), proved for
//! every sequence of operations on one task.
//!
//! [`apply`] ties the operations to the production functions. The lemmas below it reason about
//! [`crate::task_model`] alone, and [`theorem_c6`] collects them for the states that a created task
//! can reach.

use spider_core::task::TaskState;
use spider_core::task::TdlContext;
use spider_core::task::TimeoutPolicy;
use spider_core::types::id::TaskInstanceId;
use vstd::prelude::*;

use crate::base::TaskControlBlockBase;
use crate::cache::error::CacheError;
use crate::cache::error::StaleStateError;
use crate::task_model::TaskModel;
use crate::task_model::admit_success;
use crate::task_model::cancel;
use crate::task_model::complete_parent;
use crate::task_model::fail;
use crate::task_model::force_remove;
use crate::task_model::is_terminal;
use crate::task_model::new;
use crate::task_model::register;
use crate::task_model::succeed;

verus! {

/// One call that can change a task's control block.
pub enum Operation {
    Register(TaskInstanceId),
    AdmitSuccess(TaskInstanceId),
    Succeed(TaskInstanceId),
    Fail(TaskInstanceId, String),
    ForceRemove(TaskInstanceId),
    Cancel,
    CompleteParent,
}

pub open spec fn step(task: TaskModel, operation: Operation) -> TaskModel {
    match operation {
        Operation::Register(instance_id) => register(task, instance_id).0,
        Operation::AdmitSuccess(instance_id) => admit_success(task, instance_id).0,
        Operation::Succeed(instance_id) => succeed(task, instance_id).0,
        Operation::Fail(instance_id, error_message) => fail(task, instance_id, error_message).0,
        Operation::ForceRemove(instance_id) => force_remove(task, instance_id).0,
        Operation::Cancel => cancel(task),
        Operation::CompleteParent => complete_parent(task).0,
    }
}

pub open spec fn run(task: TaskModel, operations: Seq<Operation>) -> TaskModel
    decreases operations.len(),
{
    if operations.len() == 0 {
        task
    } else {
        run(step(task, operations.first()), operations.drop_first())
    }
}

/// Runs `operation` through the production function that it stands for.
fn apply(base: &mut TaskControlBlockBase, operation: Operation)
    ensures
        final(base)@ == step(old(base)@, operation),
{
    match operation {
        Operation::Register(instance_id) => {
            let _ = base.register_task_instance(instance_id);
        },
        Operation::AdmitSuccess(instance_id) => {
            let _ = base.admit_success(instance_id);
        },
        Operation::Succeed(instance_id) => {
            let _ = base.succeed_task_instance(instance_id);
        },
        Operation::Fail(instance_id, error_message) => {
            let _ = base.fail_task_instance(instance_id, error_message);
        },
        Operation::ForceRemove(instance_id) => {
            let _ = base.force_remove_task_instance(instance_id);
        },
        Operation::Cancel => {
            base.cancel_non_terminal();
        },
        Operation::CompleteParent => {
            let _ = base.complete_parent();
        },
    }
}

/// Makes the calls of `SharedTaskControlBlock::register_task_instance`, which registers an instance
/// of a regular task in two steps with the read of the task's inputs in between.
///
/// The read does not touch the control block, so `inputs_are_read` stands for its outcome.
fn register_regular_task_instance(
    base: &mut TaskControlBlockBase,
    instance_id: TaskInstanceId,
    inputs_are_read: bool,
)
    ensures
        final(base)@ == old(base)@ || final(base)@ == step(
            old(base)@,
            Operation::Register(instance_id),
        ),
{
    if base.ensure_registrable().is_err() {
        return ;
    }
    if !inputs_are_read {
        return ;
    }
    base.add_task_instance(instance_id);
}

/// The state changes that the C6 row of the design document lists.
pub open spec fn is_documented_edge(from: TaskState, to: TaskState) -> bool {
    ||| from is Pending && to is Ready
    ||| from is Ready && to is Running
    ||| from is Running && (to is Succeeded || to is Failed || to is Cancelled || to is Ready)
}

/// The state changes that the operations make, each with the operation that makes it.
pub open spec fn is_edge(from: TaskState, to: TaskState, operation: Operation) -> bool {
    ||| from is Pending && to is Ready && operation is CompleteParent
    ||| from is Ready && to is Running && operation is Register
    ||| from is Running && to is Succeeded && operation is Succeed
    ||| from is Running && to is Failed && operation is Fail
    ||| from is Running && to is Ready && (operation is Fail || operation is ForceRemove)
    ||| !is_terminal(from) && to is Cancelled && operation is Cancel
}

/// What holds of a task between operations.
///
/// The first line is what makes `Pending → Ready` the only change of state that a parent's success
/// causes. The other two say that a task is `Running` exactly while it has a live instance, unless
/// it has terminated.
pub open spec fn inv(task: TaskModel) -> bool {
    &&& (task.state is Ready || task.state is Running) ==> task.num_unfinished_parents == 0
    &&& (task.state is Pending || task.state is Ready) ==> task.live_instances.is_empty()
    &&& task.state is Running ==> !task.live_instances.is_empty()
}

pub proof fn lemma_new_satisfies_inv(
    num_parents: usize,
    max_num_instances: usize,
    max_num_retries: usize,
)
    ensures
        inv(new(num_parents, max_num_instances, max_num_retries)),
{
}

/// Every operation keeps [`inv`], and changes the state along an edge of [`is_edge`] or not at all.
pub proof fn lemma_step_follows_an_edge(task: TaskModel, operation: Operation)
    requires
        inv(task),
    ensures
        inv(step(task, operation)),
        step(task, operation).state == task.state || is_edge(
            task.state,
            step(task, operation).state,
            operation,
        ),
{
    match operation {
        Operation::ForceRemove(instance_id) => {
            if !task.live_instances.contains(instance_id) {
                assert(task.live_instances.remove(instance_id) =~= task.live_instances);
            }
        },
        _ => {},
    }
}

/// Every edge is one that C6 lists, except the cancel of a task that is not yet `Running`.
pub proof fn lemma_edge_is_documented_or_early_cancel(
    from: TaskState,
    to: TaskState,
    operation: Operation,
)
    requires
        is_edge(from, to, operation),
    ensures
        is_documented_edge(from, to) || (operation is Cancel && (from is Pending || from is Ready)
            && to is Cancelled),
{
}

/// `Running → Ready` happens in two ways: a failure report that consumes a retry, or the forced
/// removal of an instance. In both, the instance that leaves is the task's last live one.
pub proof fn lemma_running_to_ready(task: TaskModel, operation: Operation)
    requires
        inv(task),
        task.state is Running,
        step(task, operation).state is Ready,
    ensures
        match operation {
            Operation::Fail(instance_id, _) => {
                &&& task.live_instances.contains(instance_id)
                &&& task.live_instances.remove(instance_id).is_empty()
                &&& task.num_retries_left > 0
                &&& step(task, operation).num_retries_left == task.num_retries_left - 1
            },
            Operation::ForceRemove(instance_id) => {
                &&& task.live_instances.contains(instance_id)
                &&& task.live_instances.remove(instance_id).is_empty()
                &&& step(task, operation).num_retries_left == task.num_retries_left
            },
            _ => false,
        },
{
}

/// A terminal state is final, and a terminal task accepts no new instance.
pub proof fn lemma_terminal_is_final(task: TaskModel, operation: Operation)
    requires
        is_terminal(task.state),
    ensures
        step(task, operation).state == task.state,
        step(task, operation).live_instances.subset_of(task.live_instances),
        forall|instance_id: TaskInstanceId| #[trigger]
            register(task, instance_id) == (
                task,
                Err::<(), CacheError>(
                    CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(task.state)),
                ),
            ),
{
}

/// A report or a removal that names an instance outside the task's live instances changes nothing,
/// and a report is rejected as `InvalidTaskInstanceId`.
pub proof fn lemma_unknown_instance_is_rejected(task: TaskModel, instance_id: TaskInstanceId)
    requires
        !task.live_instances.contains(instance_id),
    ensures
        admit_success(task, instance_id) == (
            task,
            Err::<(), CacheError>(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId)),
        ),
        succeed(task, instance_id) == (
            task,
            Err::<(), CacheError>(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId)),
        ),
        forall|error_message: String| #[trigger]
            fail(task, instance_id, error_message) == (
                task,
                Err::<TaskState, CacheError>(
                    CacheError::StaleState(StaleStateError::InvalidTaskInstanceId),
                ),
            ),
        force_remove(task, instance_id) == (task, false),
{
    assert(task.live_instances.remove(instance_id) =~= task.live_instances);
}

/// A success report is accepted exactly when its instance is live and the task is `Running`, and
/// it moves the task to `Succeeded`.
pub proof fn lemma_success_is_accepted_iff(task: TaskModel, instance_id: TaskInstanceId)
    ensures
        succeed(task, instance_id).1 is Ok <==> task.live_instances.contains(instance_id)
            && task.state is Running,
        succeed(task, instance_id).1 is Ok ==> succeed(task, instance_id).0.state is Succeeded,
{
}

pub open spec fn is_accepted_success(task: TaskModel, operation: Operation) -> bool {
    operation matches Operation::Succeed(instance_id) && succeed(task, instance_id).1 is Ok
}

/// The number of success reports that the task accepts while `operations` run from `task`.
pub open spec fn num_accepted_successes(task: TaskModel, operations: Seq<Operation>) -> nat
    decreases operations.len(),
{
    if operations.len() == 0 {
        0
    } else {
        let rest = num_accepted_successes(
            step(task, operations.first()),
            operations.drop_first(),
        );
        if is_accepted_success(task, operations.first()) {
            rest + 1
        } else {
            rest
        }
    }
}

/// A task accepts at most one success report, whatever operations run and in whatever order. A task
/// that has not succeeded ends `Succeeded` exactly when it accepted one.
pub proof fn lemma_one_success_per_task(task: TaskModel, operations: Seq<Operation>)
    ensures
        num_accepted_successes(task, operations) <= 1,
        task.state is Succeeded ==> num_accepted_successes(task, operations) == 0 && run(
            task,
            operations,
        ).state is Succeeded,
        !(task.state is Succeeded) ==> (num_accepted_successes(task, operations) == 1 <==> run(
            task,
            operations,
        ).state is Succeeded),
    decreases operations.len(),
{
    if operations.len() != 0 {
        lemma_one_success_per_task(step(task, operations.first()), operations.drop_first());
    }
}

pub proof fn lemma_run_keeps_inv(task: TaskModel, operations: Seq<Operation>)
    requires
        inv(task),
    ensures
        inv(run(task, operations)),
    decreases operations.len(),
{
    if operations.len() != 0 {
        lemma_step_follows_an_edge(task, operations.first());
        lemma_run_keeps_inv(step(task, operations.first()), operations.drop_first());
    }
}

/// C6, for a task created with any parameters, after any `history` of operations, and for any next
/// `operation`.
pub proof fn theorem_c6(
    num_parents: usize,
    max_num_instances: usize,
    max_num_retries: usize,
    history: Seq<Operation>,
    operation: Operation,
)
    ensures
        ({
            let created = new(num_parents, max_num_instances, max_num_retries);
            let before = run(created, history);
            let after = step(before, operation);
            &&& after.state == before.state || is_edge(before.state, after.state, operation)
            &&& is_terminal(before.state) ==> {
                &&& after.state == before.state
                &&& after.live_instances.subset_of(before.live_instances)
                &&& forall|instance_id: TaskInstanceId| #[trigger]
                    register(before, instance_id).1 is Err
            }
            &&& forall|instance_id: TaskInstanceId|
                !before.live_instances.contains(instance_id) ==> {
                    &&& #[trigger] succeed(before, instance_id) == (
                        before,
                        Err::<(), CacheError>(
                            CacheError::StaleState(StaleStateError::InvalidTaskInstanceId),
                        ),
                    )
                    &&& admit_success(before, instance_id).1 is Err
                    &&& forall|error_message: String| #[trigger]
                        fail(before, instance_id, error_message).1 is Err
                }
            &&& num_accepted_successes(created, history) <= 1
        }),
{
    let created = new(num_parents, max_num_instances, max_num_retries);
    let before = run(created, history);
    lemma_new_satisfies_inv(num_parents, max_num_instances, max_num_retries);
    lemma_run_keeps_inv(created, history);
    lemma_step_follows_an_edge(before, operation);
    if is_terminal(before.state) {
        lemma_terminal_is_final(before, operation);
    }
    assert forall|instance_id: TaskInstanceId|
        !before.live_instances.contains(instance_id) implies #[trigger] succeed(
        before,
        instance_id,
    ) == (
        before,
        Err::<(), CacheError>(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId)),
    ) by {
        lemma_unknown_instance_is_rejected(before, instance_id);
    }
    lemma_one_success_per_task(created, history);
}

/// Shows on the production code that the C6 row omits an edge: a cancel moves a `Pending` task
/// straight to `Cancelled`.
fn cancel_pending_task(tdl_context: TdlContext, timeout_policy: TimeoutPolicy) {
    let mut base = TaskControlBlockBase::new(1, tdl_context, 1, 0, timeout_policy);
    assert(base@.state is Pending);
    base.cancel_non_terminal();
    assert(base@.state is Cancelled);
    assert(!is_documented_edge(TaskState::Pending, TaskState::Cancelled));
}

/// Shows the same for a `Ready` task.
fn cancel_ready_task(tdl_context: TdlContext, timeout_policy: TimeoutPolicy) {
    let mut base = TaskControlBlockBase::new(0, tdl_context, 1, 0, timeout_policy);
    assert(base@.state is Ready);
    base.cancel_non_terminal();
    assert(base@.state is Cancelled);
    assert(!is_documented_edge(TaskState::Ready, TaskState::Cancelled));
}

/// Shows on the production code that `Running → Ready` also happens without a retry: the forced
/// removal of the last live instance, for a task that has no retry at all.
fn force_remove_last_instance(tdl_context: TdlContext, timeout_policy: TimeoutPolicy) {
    let mut base = TaskControlBlockBase::new(0, tdl_context, 1, 0, timeout_policy);
    let registered = base.register_task_instance(7);
    assert(registered is Ok && base@.state is Running);
    let existed = base.force_remove_task_instance(7);
    assert(existed && base@.state is Ready && base@.num_retries_left == 0);
}

} // verus!
