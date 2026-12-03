//! The abstract model of one task: the values that decide its state, and one pure function per
//! operation of `TaskControlBlockBase`.
//!
//! Each contract in [`crate::base`] says that the production function changes the control block as
//! the function of the same name here does.

use spider_core::task::TaskState;
use spider_core::types::id::TaskInstanceId;
use vstd::prelude::*;

use crate::cache::error::CacheError;
use crate::cache::error::InternalError;
use crate::cache::error::StaleStateError;

verus! {

pub struct TaskModel {
    pub state: TaskState,
    pub live_instances: Set<TaskInstanceId>,
    pub max_num_instances: nat,
    pub num_retries_left: nat,
    pub num_unfinished_parents: nat,
}

pub open spec fn is_terminal(state: TaskState) -> bool {
    state is Succeeded || state is Failed || state is Cancelled
}

pub open spec fn new(num_parents: usize, max_num_instances: usize, max_num_retries: usize)
    -> TaskModel {
    TaskModel {
        state: if num_parents == 0 {
            TaskState::Ready
        } else {
            TaskState::Pending
        },
        live_instances: Set::empty(),
        max_num_instances: vstd::math::max(max_num_instances as int, 1) as nat,
        num_retries_left: max_num_retries as nat,
        num_unfinished_parents: num_parents as nat,
    }
}

pub open spec fn ensure_registrable(task: TaskModel) -> Result<(), CacheError> {
    if is_terminal(task.state) {
        Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(task.state)))
    } else if !(task.state is Ready || task.state is Running) {
        Err(CacheError::Internal(InternalError::TaskNotReady))
    } else if task.live_instances.len() >= task.max_num_instances {
        Err(CacheError::StaleState(StaleStateError::TaskInstanceLimitExceeded))
    } else {
        Ok(())
    }
}

pub open spec fn add_instance(task: TaskModel, instance_id: TaskInstanceId) -> TaskModel {
    TaskModel {
        state: TaskState::Running,
        live_instances: task.live_instances.insert(instance_id),
        ..task
    }
}

pub open spec fn register(task: TaskModel, instance_id: TaskInstanceId) -> (
    TaskModel,
    Result<(), CacheError>,
) {
    match ensure_registrable(task) {
        Ok(()) => (add_instance(task, instance_id), Ok(())),
        Err(error) => (task, Err(error)),
    }
}

pub open spec fn remove_instance(task: TaskModel, instance_id: TaskInstanceId) -> TaskModel {
    TaskModel { live_instances: task.live_instances.remove(instance_id), ..task }
}

pub open spec fn admit_success(task: TaskModel, instance_id: TaskInstanceId) -> (
    TaskModel,
    Result<(), CacheError>,
) {
    if !task.live_instances.contains(instance_id) {
        (task, Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId)))
    } else if is_terminal(task.state) {
        (
            remove_instance(task, instance_id),
            Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(task.state))),
        )
    } else if task.state != TaskState::Running {
        (task, Err(CacheError::Internal(InternalError::TaskNotRunning)))
    } else {
        (task, Ok(()))
    }
}

/// The check shared by a success and a failure report, made after the instance has left the pool.
pub open spec fn report_rejection(task: TaskModel, instance_id: TaskInstanceId) -> Option<
    CacheError,
> {
    if !task.live_instances.contains(instance_id) {
        Some(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId))
    } else if is_terminal(task.state) {
        Some(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(task.state)))
    } else if task.state != TaskState::Running {
        Some(CacheError::Internal(InternalError::TaskNotRunning))
    } else {
        None
    }
}

pub open spec fn succeed(task: TaskModel, instance_id: TaskInstanceId) -> (
    TaskModel,
    Result<(), CacheError>,
) {
    let removed = remove_instance(task, instance_id);
    match report_rejection(task, instance_id) {
        Some(error) => (removed, Err(error)),
        None => (TaskModel { state: TaskState::Succeeded, ..removed }, Ok(())),
    }
}

pub open spec fn fail(task: TaskModel, instance_id: TaskInstanceId, error_message: String) -> (
    TaskModel,
    Result<TaskState, CacheError>,
) {
    let removed = remove_instance(task, instance_id);
    match report_rejection(task, instance_id) {
        Some(error) => (removed, Err(error)),
        None => {
            if task.num_retries_left != 0 {
                let state = if removed.live_instances.is_empty() {
                    TaskState::Ready
                } else {
                    TaskState::Running
                };
                (
                    TaskModel {
                        state,
                        num_retries_left: (task.num_retries_left - 1) as nat,
                        ..removed
                    },
                    Ok(state),
                )
            } else {
                let state = TaskState::Failed(error_message);
                (TaskModel { state, ..removed }, Ok(state))
            }
        },
    }
}

pub open spec fn force_remove(task: TaskModel, instance_id: TaskInstanceId) -> (TaskModel, bool) {
    let existed = task.live_instances.contains(instance_id);
    let removed = remove_instance(task, instance_id);
    if existed && task.state == TaskState::Running && removed.live_instances.is_empty() {
        (TaskModel { state: TaskState::Ready, ..removed }, existed)
    } else {
        (removed, existed)
    }
}

pub open spec fn cancel(task: TaskModel) -> TaskModel {
    if is_terminal(task.state) {
        task
    } else {
        TaskModel { state: TaskState::Cancelled, ..task }
    }
}

/// The second component is whether the task became ready, or `None` for the error
/// `InternalError::TaskGraphCorrupted`.
pub open spec fn complete_parent(task: TaskModel) -> (TaskModel, Option<bool>) {
    if task.num_unfinished_parents == 0 {
        (task, None)
    } else {
        let decremented = TaskModel {
            num_unfinished_parents: (task.num_unfinished_parents - 1) as nat,
            ..task
        };
        if decremented.num_unfinished_parents != 0 {
            (decremented, Some(false))
        } else if is_terminal(task.state) {
            (decremented, None)
        } else {
            (TaskModel { state: TaskState::Ready, ..decremented }, Some(true))
        }
    }
}

pub open spec fn is_parent_completion(ret: Result<bool, InternalError>, expected: Option<bool>)
    -> bool {
    match expected {
        Some(became_ready) => ret == Ok::<bool, InternalError>(became_ready),
        None => ret matches Err(InternalError::TaskGraphCorrupted(_)),
    }
}

} // verus!
