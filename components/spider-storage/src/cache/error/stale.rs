//! Errors returned for operations on stale job or task state.

use spider_core::job::JobState;
use spider_core::task::TaskState;

/// Enums for all errors representing operations that are rejected due to stale cache state.
///
/// A stale-state error indicates that the operation cannot be applied to the current cache state:
/// either the state has changed since the operation was issued, or it has not yet reached the state
/// the operation requires.
///
/// These errors are typically caused by stale requests (e.g., outdated cache session or concurrent
/// updates), or by requests made too early (e.g., reading the outputs of a job that has not
/// succeeded). They are expected during normal operation and should be propagated to the caller for
/// notification.
#[cfg_attr(not(verus_keep_ghost), derive(thiserror::Error))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub enum StaleStateError {
    #[cfg_attr(
        not(verus_keep_ghost),
        error("the number of living task instances has reached the upper limit")
    )]
    TaskInstanceLimitExceeded,

    #[cfg_attr(not(verus_keep_ghost), error("task already in terminal state {0:?}"))]
    TaskAlreadyTerminated(TaskState),

    #[cfg_attr(not(verus_keep_ghost), error("the task instance ID is not valid"))]
    InvalidTaskInstanceId,

    #[cfg_attr(not(verus_keep_ghost), error("job no longer running"))]
    JobNoLongerRunning,

    #[cfg_attr(
        not(verus_keep_ghost),
        error("job no longer in the commit-ready state")
    )]
    JobNoLongerCommitReady,

    #[cfg_attr(
        not(verus_keep_ghost),
        error("job no longer in the cleanup-ready state")
    )]
    JobNoLongerCleanupReady,

    #[cfg_attr(not(verus_keep_ghost), error("job already terminated in state {0:?}"))]
    JobAlreadyTerminated(JobState),

    #[cfg_attr(not(verus_keep_ghost), error("job already requested for cancellation"))]
    JobCancellationAlreadyRequested,

    #[cfg_attr(not(verus_keep_ghost), error("job already cancelled"))]
    JobAlreadyCancelled,

    #[cfg_attr(not(verus_keep_ghost), error("job already started"))]
    JobAlreadyStarted,

    #[cfg_attr(not(verus_keep_ghost), error("job not succeeded: in state {0:?}"))]
    JobNotSucceeded(JobState),
}
