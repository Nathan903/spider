//! Standalone Verus abstraction for the task-control-block claims in C6.
//!
//! The model treats each lock-protected operation as atomic and abstracts the production
//! `HashSet` with a mathematical set. It omits instance capacity and excludes `reset` under the
//! no-reset assumption; it does not verify the production Rust code.

use vstd::prelude::*;

verus! {

#[derive(Copy, Clone, Structural, PartialEq, Eq)]
enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Copy, Clone, Structural, PartialEq, Eq)]
enum Action {
    ParentsCompleted,
    Register(int),
    Succeed(int),
    Fail(int),
    RemoveInstance(int),
    Cancel,
}

struct TaskModel {
    state: TaskState,
    live_instances: Set<int>,
    retries_left: nat,
    successes: nat,
}

/// Identifies the terminal task states.
spec fn is_terminal(state: TaskState) -> bool {
    state is Succeeded || state is Failed || state is Cancelled
}

/// Identifies an empty abstract instance pool.
spec fn no_live_instances(instances: Set<int>) -> bool {
    forall |instance_id: int| !instances.contains(instance_id)
}

/// Initializes a regular task from its number of parents and retry allowance.
///
/// # Returns
///
/// A task in `Pending` or `Ready` with no live instances and no successes.
spec fn initial(num_parents: nat, retries: nat) -> TaskModel {
    TaskModel {
        state: if num_parents == 0 { TaskState::Ready } else { TaskState::Pending },
        live_instances: Set::empty(),
        retries_left: retries,
        successes: 0,
    }
}

/// Defines the abstract registration guard for a task instance.
///
/// The model omits the instance-capacity check, so it admits every registration that passes the
/// state checks. This over-approximates the production implementation's state transitions.
spec fn registration_allowed(model: TaskModel) -> bool {
    model.state is Ready || model.state is Running
}

/// Identifies a report that can make the task succeed in the base control block.
spec fn success_allowed(model: TaskModel, instance_id: int) -> bool {
    model.live_instances.contains(instance_id) && model.state is Running
}

/// Identifies a failure report accepted by the base control block.
spec fn failure_allowed(model: TaskModel, instance_id: int) -> bool {
    model.live_instances.contains(instance_id) && model.state is Running
}

/// Applies one state-changing task operation from the control block.
///
/// Rejected success and failure reports still remove a known instance before the state check,
/// matching `TaskControlBlockBase`; unknown instance ids leave the model unchanged. The success
/// count is ghost history used only to state the one-success property.
spec fn apply(model: TaskModel, action: Action) -> TaskModel {
    match action {
        Action::ParentsCompleted => {
            if model.state is Pending {
                TaskModel {
                    state: TaskState::Ready,
                    live_instances: model.live_instances,
                    retries_left: model.retries_left,
                    successes: model.successes,
                }
            } else {
                model
            }
        },
        Action::Register(instance_id) => {
            if registration_allowed(model) {
                TaskModel {
                    state: TaskState::Running,
                    live_instances: model.live_instances.insert(instance_id),
                    retries_left: model.retries_left,
                    successes: model.successes,
                }
            } else {
                model
            }
        },
        Action::Succeed(instance_id) => {
            if model.live_instances.contains(instance_id) {
                let remaining = model.live_instances.remove(instance_id);
                if model.state is Running {
                    TaskModel {
                        state: TaskState::Succeeded,
                        live_instances: remaining,
                        retries_left: model.retries_left,
                        successes: model.successes + 1,
                    }
                } else {
                    TaskModel {
                        state: model.state,
                        live_instances: remaining,
                        retries_left: model.retries_left,
                        successes: model.successes,
                    }
                }
            } else {
                model
            }
        },
        Action::Fail(instance_id) => {
            if model.live_instances.contains(instance_id) {
                let remaining = model.live_instances.remove(instance_id);
                if model.state is Running {
                    if model.retries_left > 0 {
                        TaskModel {
                            state: if no_live_instances(remaining) {
                                TaskState::Ready
                            } else {
                                TaskState::Running
                            },
                            live_instances: remaining,
                            retries_left: (model.retries_left - 1) as nat,
                            successes: model.successes,
                        }
                    } else {
                        TaskModel {
                            state: TaskState::Failed,
                            live_instances: remaining,
                            retries_left: model.retries_left,
                            successes: model.successes,
                        }
                    }
                } else {
                    TaskModel {
                        state: model.state,
                        live_instances: remaining,
                        retries_left: model.retries_left,
                        successes: model.successes,
                    }
                }
            } else {
                model
            }
        },
        Action::RemoveInstance(instance_id) => {
            if model.live_instances.contains(instance_id) {
                let remaining = model.live_instances.remove(instance_id);
                TaskModel {
                    state: if model.state is Running && no_live_instances(remaining) {
                        TaskState::Ready
                    } else {
                        model.state
                    },
                    live_instances: remaining,
                    retries_left: model.retries_left,
                    successes: model.successes,
                }
            } else {
                model
            }
        },
        Action::Cancel => {
            if !is_terminal(model.state) {
                TaskModel {
                    state: TaskState::Cancelled,
                    live_instances: model.live_instances,
                    retries_left: model.retries_left,
                    successes: model.successes,
                }
            } else {
                model
            }
        },
    }
}

/// States whether a pair of task states is an implemented state transition.
spec fn implemented_edge(from: TaskState, to: TaskState) -> bool {
    from == to || match from {
        TaskState::Pending => to is Ready || to is Cancelled,
        TaskState::Ready => to is Running || to is Cancelled,
        TaskState::Running => {
            to is Ready || to is Succeeded || to is Failed || to is Cancelled
        },
        TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => false,
    }
}

/// States the changed-state edges listed literally in C6.
spec fn c6_listed_edge(from: TaskState, to: TaskState) -> bool {
    (from is Pending && to is Ready)
        || (from is Ready && to is Running)
        || (from is Running
            && (to is Ready || to is Succeeded || to is Failed || to is Cancelled))
}

/// States the success-history invariant for the task model.
spec fn c6_invariant(model: TaskModel) -> bool {
    model.successes <= 1 && ((model.state is Succeeded) == (model.successes == 1))
}

/// Applies an arbitrary finite trace and proves each intermediate state preserves C6's safety facts.
spec fn run_trace(initial_model: TaskModel, actions: Seq<Action>) -> TaskModel
    decreases actions.len()
{
    if actions.len() == 0 {
        initial_model
    } else {
        run_trace(apply(initial_model, actions[0]), actions.drop_first())
    }
}

/// Identifies whether every adjacent state pair in a trace is an implemented transition.
spec fn trace_has_implemented_edges(initial_model: TaskModel, actions: Seq<Action>) -> bool
    decreases actions.len()
{
    if actions.len() == 0 {
        true
    } else {
        implemented_edge(initial_model.state, apply(initial_model, actions[0]).state)
            && trace_has_implemented_edges(
                apply(initial_model, actions[0]),
                actions.drop_first(),
            )
    }
}

/// Proves that a task created in `Pending` or `Ready` satisfies the success invariant.
proof fn initial_satisfies_c6(num_parents: nat, retries: nat)
    ensures c6_invariant(initial(num_parents, retries))
{
}

/// Proves that one modeled operation preserves the state-machine and one-success properties.
proof fn step_preserves_c6(model: TaskModel, action: Action)
    requires c6_invariant(model)
    ensures
        c6_invariant(apply(model, action)),
        implemented_edge(model.state, apply(model, action).state),
{
    match action {
        Action::ParentsCompleted => {},
        Action::Register(_) => {},
        Action::Succeed(_) => {},
        Action::Fail(_) => {},
        Action::RemoveInstance(_) => {},
        Action::Cancel => {},
    }
}

/// Proves that every finite trace from a valid initial model preserves C6's safety facts.
proof fn trace_preserves_c6(initial_model: TaskModel, actions: Seq<Action>)
    requires c6_invariant(initial_model)
    ensures
        c6_invariant(run_trace(initial_model, actions)),
        trace_has_implemented_edges(initial_model, actions),
    decreases actions.len()
{
    if actions.len() > 0 {
        step_preserves_c6(initial_model, actions[0]);
        trace_preserves_c6(
            apply(initial_model, actions[0]),
            actions.drop_first(),
        );
    }
}

/// Proves that a terminal task rejects registration without adding an instance.
proof fn terminal_task_rejects_registration(model: TaskModel, instance_id: int)
    requires is_terminal(model.state)
    ensures
        !registration_allowed(model),
        apply(model, Action::Register(instance_id)).state == model.state,
        apply(model, Action::Register(instance_id)).live_instances == model.live_instances,
{
}

/// Proves that an unknown instance cannot succeed or fail and leaves the model unchanged.
proof fn unknown_instance_report_is_rejected(model: TaskModel, instance_id: int)
    requires !model.live_instances.contains(instance_id)
    ensures
        !success_allowed(model, instance_id),
        !failure_allowed(model, instance_id),
        apply(model, Action::Succeed(instance_id)).state == model.state,
        apply(model, Action::Succeed(instance_id)).successes == model.successes,
        apply(model, Action::Succeed(instance_id)).live_instances == model.live_instances,
        apply(model, Action::Fail(instance_id)).state == model.state,
        apply(model, Action::Fail(instance_id)).successes == model.successes,
        apply(model, Action::Fail(instance_id)).live_instances == model.live_instances,
{
}

/// Proves that a succeeded task rejects another success, including reports from stragglers.
proof fn succeeded_task_rejects_straggler(model: TaskModel, instance_id: int)
    requires model.state is Succeeded
    ensures
        !registration_allowed(model),
        !success_allowed(model, instance_id),
        apply(model, Action::Succeed(instance_id)).state is Succeeded,
        apply(model, Action::Succeed(instance_id)).successes == model.successes,
{
}

/// Exhibits the direct cancellation edge omitted by a strict reading of C6's listed path.
proof fn cancellation_from_pending_is_not_listed(retries: nat)
    ensures
        initial(1, retries).state is Pending,
        apply(initial(1, retries), Action::Cancel).state is Cancelled,
        !c6_listed_edge(
            initial(1, retries).state,
            apply(initial(1, retries), Action::Cancel).state,
        ),
{
}

/// Provides an entry point for the standalone proof crate.
fn main() {}

} // verus!
