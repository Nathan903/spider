mod stale;

use spider_core::job::JobState;
use spider_core::types::id::JobId;
use spider_utils::wire::WireError;
pub use stale::StaleStateError;

use crate::db::DbError;
use crate::job_submission::JobSubmissionError;
use crate::limits::MAX_CHILDREN_PER_JOB;
use crate::limits::MAX_JOB_CHILDREN_SIZE;

/// Enums for all possible errors that can occur in a cache operation.
#[derive(thiserror::Error, Debug)]
pub enum CacheError {
    #[error(transparent)]
    Internal(#[from] InternalError),

    #[error(transparent)]
    StaleState(#[from] StaleStateError),

    #[error("storage service is shutting down")]
    ServiceStopping,

    #[error("task outputs length mismatch: expected {expected}, got {actual}")]
    TaskOutputsLengthMismatch { expected: usize, actual: usize },
}

impl From<DbError> for CacheError {
    fn from(err: DbError) -> Self {
        Self::Internal(InternalError::Db(err))
    }
}

/// Enums for all internal errors.
///
/// An internal error indicates that the cache has entered an inconsistent or undefined state,
/// typically due to invariant violations, corrupted state, or unexpected system failures.
///
/// When such an error occurs, the cache is considered unsafe to continue serving requests. Recovery
/// generally requires restarting the service and rebuilding the cache state from the underlying
/// persistent storage.
#[derive(thiserror::Error, Debug)]
pub enum InternalError {
    #[error("task not in running state")]
    TaskNotRunning,

    #[error("task not ready when attempting to register a task instance")]
    TaskNotReady,

    #[error("task input not ready")]
    TaskInputNotReady,

    #[error("a single-source task output has already been written")]
    TaskOutputAlreadyWritten,

    #[error("task graph corrupted: {0}")]
    TaskGraphCorrupted(String),

    #[error("job not started")]
    JobNotStarted,

    #[error("job not found: {0:?}")]
    JobNotFound(JobId),

    #[error("job already exists: {0:?}")]
    JobAlreadyExists(JobId),

    #[error("job in state {current}, expect state {expected}")]
    UnexpectedJobState {
        current: JobState,
        expected: JobState,
    },

    #[error("job {0:?} would change twice in one round")]
    JobChangedTwiceInRound(JobId),

    #[error("the round's event that registers the children of job {0:?} differs from its plan")]
    RegistrationMismatch(JobId),

    #[error("the round's plan has {num_outcomes} outcomes for {num_events} events")]
    RoundOutcomeCountMismatch {
        num_outcomes: usize,
        num_events: usize,
    },

    #[error("job {0:?} blocks on its children without an active child")]
    BlockingJobWithoutActiveChild(JobId),

    #[error("job {parent_id:?}, the parent of the active job {job_id:?}, is {state}")]
    UnexpectedParentState {
        job_id: JobId,
        parent_id: JobId,
        state: JobState,
    },

    #[error("job {0:?} is cancelled, but it is not the root of its tree")]
    NonRootCancelled(JobId),

    /// A broken invariant: [`ServiceState::succeed_task_instance`] reserves every report's children
    /// against the limits of one job (see [`SharedJobControlBlock::reserve_children_usage`]) before
    /// it stores them.
    ///
    /// [`ServiceState::succeed_task_instance`]:
    ///     crate::state::ServiceState::succeed_task_instance
    /// [`SharedJobControlBlock::reserve_children_usage`]:
    ///     crate::cache::job::SharedJobControlBlock::reserve_children_usage
    #[error(
        "job {job_id:?} registers {count} child jobs of {size} bytes, over the limits of \
         {count_limit} child jobs and {size_limit} bytes per job",
        count_limit = MAX_CHILDREN_PER_JOB,
        size_limit = MAX_JOB_CHILDREN_SIZE
    )]
    ChildrenOverJobLimits {
        job_id: JobId,
        count: usize,
        size: u64,
    },

    #[error("task index out of bound")]
    TaskIndexOutOfBound,

    #[error("job has no commit task")]
    UndefinedCommitTask,

    #[error("job has no cleanup task")]
    UndefinedCleanupTask,

    #[error("job {job_id:?} is cached as {actual}, but a committed transition expects {expected}")]
    CacheDbDivergence {
        job_id: JobId,
        expected: JobState,
        actual: JobState,
    },

    #[error("spawned handler body failed: {0}")]
    HandlerBodyFailed(String),

    #[cfg(feature = "test-hooks")]
    #[error("injected fault: {0}")]
    InjectedFault(String),

    #[error("task instance pool corrupted: {0}")]
    TaskInstancePoolCorrupted(String),

    #[error("invalid task instance pool config: {0}")]
    TaskInstancePoolInvalidConfig(&'static str),

    #[error("invalid job cache GC config: {0}")]
    JobCacheGcInvalidConfig(&'static str),

    #[error("inbound queue channel is closed")]
    InboundQueueChannelClosed,

    #[error("job tree poisoned: an event was dropped without a reply")]
    TreePoisoned,

    #[error("job {job_id:?} is cached as {state}, but its tree no longer tracks it")]
    UntrackedLiveJob { job_id: JobId, state: JobState },

    #[error("invalid recoverable job context: {0}")]
    InvalidRecoverableJobContext(String),

    #[error(transparent)]
    WireError(#[from] WireError),

    #[error(transparent)]
    TaskOutputs(#[from] spider_core::types::io::TaskOutputsError),

    #[error(transparent)]
    Db(#[from] crate::db::DbError),
}

/// Enums for all errors that can occur while preparing a child job of a task's success report.
#[derive(thiserror::Error, Debug)]
pub enum ChildPreparationError {
    #[error(transparent)]
    Submission(#[from] JobSubmissionError),

    #[error(transparent)]
    TaskGraph(#[from] InternalError),
}
