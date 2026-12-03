//! Verifies the task-control-block safety properties behind C6.
//!
//! Each `Operation` models one serialized call on `TaskControlBlockBase`. The model abstracts an
//! instance identifier to `instance_is_live`, which is true exactly when the identifier is in the
//! source `InstancePool`. It omits capacity and retry-count bounds because C9, rather than C6,
//! owns those properties. `SharedTaskControlBlock::reset` is intentionally absent: the production
//! method is removed under the design assumption that reset never runs. The final lemma proves that
//! C6's literal arrow list excludes an implemented `Pending → Cancelled` transition, so this file
//! verifies the attainable safety subset rather than claiming that C6 is true as written.

use vstd::prelude::*;

verus! {

/// Represents the states that matter to C6.
pub ghost enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Represents the task-control-block state relevant to C6.
pub ghost struct TaskModel {
    pub state: TaskState,
    pub live_instances: nat,
    pub successful_reports: nat,
}

/// Represents one serialized task-control-block operation.
pub ghost enum Operation {
    ParentCompleted,
    Register,
    Succeed(bool),
    Fail(bool, bool),
    RemoveFromPool(bool),
    Cancel,
}

/// Returns whether a task state is terminal.
pub open spec fn is_terminal(state: TaskState) -> bool {
    state == TaskState::Succeeded || state == TaskState::Failed || state == TaskState::Cancelled
}

/// Constructs the state of a newly created regular task.
pub open spec fn initial(has_parents: bool) -> TaskModel {
    TaskModel {
        state: if has_parents {
            TaskState::Pending
        } else {
            TaskState::Ready
        },
        live_instances: 0,
        successful_reports: 0,
    }
}

/// Returns whether an operation completes its task-control-block transition successfully.
pub open spec fn is_accepted(model: TaskModel, operation: Operation) -> bool {
    match operation {
        Operation::ParentCompleted => model.state == TaskState::Pending,
        Operation::Register => {
            !is_terminal(model.state)
                && (model.state == TaskState::Ready || model.state == TaskState::Running)
        }
        Operation::Succeed(instance_is_live) | Operation::Fail(instance_is_live, _) => {
            instance_is_live && model.live_instances > 0 && model.state == TaskState::Running
        }
        Operation::RemoveFromPool(instance_is_live) => {
            instance_is_live && model.live_instances > 0
        }
        Operation::Cancel => !is_terminal(model.state),
    }
}

/// Applies one serialized task-control-block operation.
pub open spec fn step(model: TaskModel, operation: Operation) -> TaskModel {
    match operation {
        Operation::ParentCompleted => {
            if model.state == TaskState::Pending {
                TaskModel {
                    state: TaskState::Ready,
                    live_instances: model.live_instances,
                    successful_reports: model.successful_reports,
                }
            } else {
                model
            }
        }
        Operation::Register => {
            if is_accepted(model, Operation::Register) {
                TaskModel {
                    state: TaskState::Running,
                    live_instances: model.live_instances + 1,
                    successful_reports: model.successful_reports,
                }
            } else {
                model
            }
        }
        Operation::Succeed(instance_is_live) => {
            if !instance_is_live || model.live_instances == 0 {
                model
            } else {
                let remaining_instances = (model.live_instances - 1) as nat;
                if model.state != TaskState::Running {
                    TaskModel {
                        state: model.state,
                        live_instances: remaining_instances,
                        successful_reports: model.successful_reports,
                    }
                } else {
                    TaskModel {
                        state: TaskState::Succeeded,
                        live_instances: remaining_instances,
                        successful_reports: model.successful_reports + 1,
                    }
                }
            }
        }
        Operation::Fail(instance_is_live, retry_is_available) => {
            if !instance_is_live || model.live_instances == 0 {
                model
            } else {
                let remaining_instances = (model.live_instances - 1) as nat;
                if model.state != TaskState::Running {
                    TaskModel {
                        state: model.state,
                        live_instances: remaining_instances,
                        successful_reports: model.successful_reports,
                    }
                } else if retry_is_available {
                    TaskModel {
                        state: if remaining_instances == 0 {
                            TaskState::Ready
                        } else {
                            TaskState::Running
                        },
                        live_instances: remaining_instances,
                        successful_reports: model.successful_reports,
                    }
                } else {
                    TaskModel {
                        state: TaskState::Failed,
                        live_instances: remaining_instances,
                        successful_reports: model.successful_reports,
                    }
                }
            }
        }
        Operation::RemoveFromPool(instance_is_live) => {
            if !instance_is_live || model.live_instances == 0 {
                model
            } else {
                let remaining_instances = (model.live_instances - 1) as nat;
                TaskModel {
                    state: if model.state == TaskState::Running && remaining_instances == 0 {
                        TaskState::Ready
                    } else {
                        model.state
                    },
                    live_instances: remaining_instances,
                    successful_reports: model.successful_reports,
                }
            }
        }
        Operation::Cancel => {
            if is_terminal(model.state) {
                model
            } else {
                TaskModel {
                    state: TaskState::Cancelled,
                    live_instances: model.live_instances,
                    successful_reports: model.successful_reports,
                }
            }
        }
    }
}

/// States the inductive C6 safety condition for the abstract task control block.
pub open spec fn c6_safety(model: TaskModel) -> bool {
    &&& model.successful_reports <= 1
    &&& (model.successful_reports == 1) == (model.state == TaskState::Succeeded)
    &&& (model.state == TaskState::Pending || model.state == TaskState::Ready)
        ==> model.live_instances == 0
    &&& model.state == TaskState::Running ==> model.live_instances > 0
}

/// Applies a finite sequence of serialized operations.
pub open spec fn execute(model: TaskModel, operations: Seq<Operation>) -> TaskModel
    decreases operations.len()
{
    if operations.len() == 0 {
        model
    } else {
        execute(step(model, operations[0]), operations.skip(1))
    }
}

/// Proves that construction establishes the C6 safety condition.
proof fn lemma_initial_satisfies_c6(has_parents: bool)
    ensures
        c6_safety(initial(has_parents)),
{
}

/// Proves that every modeled task-control-block operation preserves C6 safety.
proof fn lemma_step_preserves_c6(model: TaskModel, operation: Operation)
    requires
        c6_safety(model),
    ensures
        c6_safety(step(model, operation)),
{
    match operation {
        Operation::ParentCompleted => {},
        Operation::Register => {},
        Operation::Succeed(_) => {},
        Operation::Fail(_, _) => {},
        Operation::RemoveFromPool(_) => {},
        Operation::Cancel => {},
    }
}

/// Proves that every finite serialized operation trace preserves C6 safety.
proof fn lemma_execute_preserves_c6(model: TaskModel, operations: Seq<Operation>)
    requires
        c6_safety(model),
    ensures
        c6_safety(execute(model, operations)),
    decreases operations.len()
{
    if operations.len() > 0 {
        lemma_step_preserves_c6(model, operations[0]);
        lemma_execute_preserves_c6(step(model, operations[0]), operations.skip(1));
    }
}

/// Proves that terminal tasks reject new instance registrations.
proof fn lemma_terminal_rejects_registration(model: TaskModel)
    requires
        c6_safety(model),
        is_terminal(model.state),
    ensures
        !is_accepted(model, Operation::Register),
        step(model, Operation::Register) == model,
{
}

/// Proves that reports from unknown instances are rejected without changing task state.
proof fn lemma_unknown_reports_are_rejected(model: TaskModel)
    requires
        c6_safety(model),
    ensures
        !is_accepted(model, Operation::Succeed(false)),
        step(model, Operation::Succeed(false)) == model,
        !is_accepted(model, Operation::Fail(false, false)),
        step(model, Operation::Fail(false, false)) == model,
{
}

/// Proves that a task can record at most one accepted success in any finite trace.
proof fn lemma_trace_has_at_most_one_success(has_parents: bool, operations: Seq<Operation>)
    ensures
        c6_safety(execute(initial(has_parents), operations)),
        execute(initial(has_parents), operations).successful_reports <= 1,
        (execute(initial(has_parents), operations).successful_reports == 1)
            == (execute(initial(has_parents), operations).state == TaskState::Succeeded),
{
    lemma_initial_satisfies_c6(has_parents);
    lemma_execute_preserves_c6(initial(has_parents), operations);
}

/// Returns whether C6's literal arrow list permits a state transition or a rejected-operation stutter.
pub open spec fn c6_literal_transition(before: TaskState, after: TaskState) -> bool {
    before == after
        || (before == TaskState::Pending && after == TaskState::Ready)
        || (before == TaskState::Ready && after == TaskState::Running)
        || (before == TaskState::Running
            && (after == TaskState::Ready
                || after == TaskState::Succeeded
                || after == TaskState::Failed
                || after == TaskState::Cancelled))
}

/// Proves that cancellation from a pending task is excluded by C6's literal arrow list.
proof fn lemma_c6_literal_excludes_pending_cancellation()
    ensures
        step(initial(true), Operation::Cancel).state == TaskState::Cancelled,
        !c6_literal_transition(TaskState::Pending, TaskState::Cancelled),
{
}

/// Provides the standalone proof file's Rust entry point.
fn main() {
}

} // verus!
