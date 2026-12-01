#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The job's next action after one successful regular-task report.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) enum AfterTaskSuccess {
    PublishReadyTasks,
    WaitForTasks,
    CollectOutputs,
    ReadyTasksAfterCompletion,
}

/// # Returns
///
/// The action for the reporter that observed `previous` in the job counter's `fetch_sub(1)`.
#[cfg_attr(verus_keep_ghost, verus_verify(dual_spec))]
#[cfg_attr(verus_keep_ghost, verus_spec(action =>
    requires previous > 0,
    ensures
        (action is CollectOutputs) == (previous == 1 && !has_ready_tasks),
        (action is ReadyTasksAfterCompletion) == (previous == 1 && has_ready_tasks),
        (action is PublishReadyTasks) == (previous > 1 && has_ready_tasks),
        (action is WaitForTasks) == (previous > 1 && !has_ready_tasks),
    returns after_task_success(previous, has_ready_tasks),
))]
pub(super) const fn after_task_success(previous: usize, has_ready_tasks: bool) -> AfterTaskSuccess {
    let remaining = previous - 1;
    match (remaining == 0, has_ready_tasks) {
        (true, true) => AfterTaskSuccess::ReadyTasksAfterCompletion,
        (true, false) => AfterTaskSuccess::CollectOutputs,
        (false, true) => AfterTaskSuccess::PublishReadyTasks,
        (false, false) => AfterTaskSuccess::WaitForTasks,
    }
}

/// Initializes the output slot while its write lock is held.
///
/// # Returns
///
/// Whether the slot was empty and accepted the payload.
#[cfg_attr(verus_keep_ghost, verus_spec(written =>
    ensures
        written == old(slot).is_none(),
        written ==> *final(slot) == Some(value),
        !written ==> *final(slot) == *old(slot),
))]
pub(super) fn write_output(slot: &mut Option<Vec<u8>>, value: Vec<u8>) -> bool {
    if slot.is_some() {
        return false;
    }
    *slot = Some(value);
    true
}
