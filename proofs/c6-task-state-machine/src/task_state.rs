use vstd::prelude::*;

verus! {

/// The states of a task, mirroring `spider_core::task::TaskState`.
///
/// Production's `Failed` carries a message. The message does not affect any C6 transition, so
/// the model drops it.
#[derive(Clone, Copy, PartialEq, Eq, Structural)]
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Whether `state` is terminal.
pub open spec fn is_terminal(state: TaskState) -> bool {
    match state {
        TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => true,
        _ => false,
    }
}

impl TaskState {
    /// Whether this state is terminal.
    pub fn is_terminal(&self) -> (result: bool)
        ensures
            result == is_terminal(*self),
    {
        matches!(
            self,
            TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled
        )
    }
}

/// The state changes that C6 allows.
///
/// The final disjunct is a stutter: an operation that leaves the state alone, including any
/// operation on a terminal task. C6's prose lists the progress edges. Section 8.5 adds the
/// cancel edges from `Pending` and `Ready`, which are included here.
pub open spec fn allowed_transition(from: TaskState, to: TaskState) -> bool {
    ||| (from == TaskState::Pending && (to == TaskState::Ready || to == TaskState::Cancelled))
    ||| (from == TaskState::Ready && (to == TaskState::Running || to == TaskState::Cancelled))
    ||| (from == TaskState::Running && (
        to == TaskState::Running
            || to == TaskState::Ready
            || to == TaskState::Succeeded
            || to == TaskState::Failed
            || to == TaskState::Cancelled
    ))
    ||| from == to
}

/// A terminal state is final: no allowed change moves away from it.
pub proof fn terminal_is_final(from: TaskState, to: TaskState)
    requires
        is_terminal(from),
        allowed_transition(from, to),
    ensures
        to == from,
{
    match from {
        TaskState::Succeeded => {},
        TaskState::Failed => {},
        TaskState::Cancelled => {},
        _ => {},
    }
}

}
