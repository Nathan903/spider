//! Verus specification of the task state machine (C6 of the job cache contract).
//!
//! `cache::task`'s control-block operations carry contracts that refer to the definitions
//! here. [`allowed_step`] is the complete set of task-state changes that the control block
//! can make, and the lemmas establish that the transitions never leave a terminal state.
//!
//! The specification is compiled away by a normal Rust build; only Verus reads it.
//!
//! # Trusted boundary
//!
//! The control block's operations are verified against their bodies. The thread-safe wrappers
//! around them are async functions over `tokio::sync::Mutex`, which Verus does not model, so they
//! stay outside the verified core; the proof assumes that each wrapper holds the task's mutex for
//! the whole operation. `TaskState` comes from `spider-core`, which the verifier cannot see, so
//! its `is_terminal`, `Clone` and `PartialEq` implementations are specified by assumption. Those
//! three items are `assume_specification` declarations; Verus reports them under `--no-cheating`.

use vstd::prelude::*;

verus! {

#[cfg(verus_only)]
use spider_core::task::TaskState;

/// The task states that end a task's life.
pub open spec fn is_terminal_state(state: TaskState) -> bool {
    match state {
        TaskState::Succeeded => true,
        TaskState::Failed(_) => true,
        TaskState::Cancelled => true,
        _ => false,
    }
}

/// Whether `state` is [`TaskState::Failed`], regardless of the failure message.
pub open spec fn is_failed_state(state: TaskState) -> bool {
    match state {
        TaskState::Failed(_) => true,
        _ => false,
    }
}

/// Equality of task states, comparing the strings of two [`TaskState::Failed`] states by value.
pub open spec fn spec_state_eq(left: TaskState, right: TaskState) -> bool {
    match (left, right) {
        (TaskState::Pending, TaskState::Pending) => true,
        (TaskState::Ready, TaskState::Ready) => true,
        (TaskState::Running, TaskState::Running) => true,
        (TaskState::Succeeded, TaskState::Succeeded) => true,
        (TaskState::Failed(left_message), TaskState::Failed(right_message)) => {
            left_message@ == right_message@
        },
        (TaskState::Cancelled, TaskState::Cancelled) => true,
        _ => false,
    }
}

/// The states a task can be created in: `Ready` for a task without parents, `Pending` for one
/// that waits for its parents.
pub open spec fn is_initial_state(state: TaskState) -> bool {
    state == TaskState::Pending || state == TaskState::Ready
}

/// Every task-state change that the control block may make.
///
/// The edges are those of C6 and §8.5: a task becomes `Ready` when its last parent succeeds, a
/// `Ready` or `Running` task becomes `Running` when an instance registers, a `Running` task
/// succeeds, fails, or returns to `Ready` on a retry or when the instance pool removes its last
/// instance, and a non-terminal task is cancelled.
pub open spec fn allowed_step(pre: TaskState, post: TaskState) -> bool {
    ||| spec_state_eq(pre, post)
    ||| (pre == TaskState::Pending && post == TaskState::Ready)
    ||| (pre == TaskState::Ready && post == TaskState::Running)
    ||| (pre == TaskState::Running && (post == TaskState::Succeeded || post == TaskState::Running
        || post == TaskState::Ready))
    ||| (pre == TaskState::Running && is_failed_state(post))
    ||| (!is_terminal_state(pre) && post == TaskState::Cancelled)
}

/// Whether consecutive states of `states` are joined by [`allowed_step`].
pub open spec fn is_step_sequence(states: Seq<TaskState>) -> bool {
    forall|i: int| 0 <= i < states.len() - 1 ==> #[trigger] allowed_step(
        states[i],
        states[i + 1],
    )
}

/// The step at index `i` of a step sequence.
pub proof fn lemma_step_at(states: Seq<TaskState>, i: int)
    requires
        is_step_sequence(states),
        0 <= i < states.len() - 1,
    ensures
        allowed_step(states[i], states[i + 1]),
{
}

/// A terminal state absorbs every allowed step.
pub proof fn lemma_terminal_step_is_stutter(pre: TaskState, post: TaskState)
    requires
        is_terminal_state(pre),
        allowed_step(pre, post),
    ensures
        spec_state_eq(pre, post),
{
}

/// Once a task is terminal, every later state in a sequence of allowed steps equals it.
pub proof fn lemma_terminal_state_is_sticky(
    states: Seq<TaskState>,
    first: int,
    last: int,
)
    requires
        is_step_sequence(states),
        0 <= first <= last < states.len(),
        is_terminal_state(states[first]),
    ensures
        spec_state_eq(states[first], states[last]),
    decreases last - first,
{
    if last > first {
        lemma_terminal_state_is_sticky(states, first, last - 1);
        lemma_step_at(states, last - 1);
        lemma_terminal_step_is_stutter(states[last - 1], states[last]);
    }
}

/// A task cannot succeed twice.
///
/// If `states[success]` is `Running` and `states[success + 1]` is `Succeeded`, no later state
/// in the same sequence of allowed steps is `Running`, which is the precondition that a success
/// needs. Here `states[second]` is the pre-state of the second success report.
pub proof fn lemma_no_second_success(
    states: Seq<TaskState>,
    success: int,
    second: int,
)
    requires
        is_step_sequence(states),
        0 <= success < states.len() - 1,
        states[success] == TaskState::Running,
        states[success + 1] == TaskState::Succeeded,
        0 <= second < states.len(),
        states[second] == TaskState::Running,
        success + 1 <= second,
    ensures
        false,
{
    lemma_terminal_state_is_sticky(states, success + 1, second);
}

} // verus!
