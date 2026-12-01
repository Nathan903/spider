//! Job states that admit each class of tree event.

use spider_core::job::JobState;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::cache::error::StaleStateError;

/// The lane of a task: whether it is a regular, commit or cleanup task of its job.
///
/// A job runs the tasks of one lane per state: its regular tasks while [`JobState::Running`], its
/// commit task while [`JobState::CommitReady`] and its cleanup task while
/// [`JobState::CleanupReady`].
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Regular,
    Commit,
    Cleanup,
}

impl Lane {
    /// Checks that a job in `state` runs the tasks of this lane.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::JobAlreadyTerminated`] if `state` is terminal.
    /// * [`StaleStateError::JobNoLongerRunning`], [`StaleStateError::JobNoLongerCommitReady`] or
    ///   [`StaleStateError::JobNoLongerCleanupReady`], by lane, if `state` is any other state that
    ///   does not run this lane.
    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
        r.is_ok() == self.runs_in(state),
        state.terminal() ==> r == Err::<(), _>(StaleStateError::JobAlreadyTerminated(state)),
    ))]
    pub const fn ensure_accepts(self, state: JobState) -> Result<(), StaleStateError> {
        match (self, state) {
            (Self::Regular, JobState::Running)
            | (Self::Commit, JobState::CommitReady)
            | (Self::Cleanup, JobState::CleanupReady) => Ok(()),
            _ if state.is_terminal() => Err(StaleStateError::JobAlreadyTerminated(state)),
            (Self::Regular, _) => Err(StaleStateError::JobNoLongerRunning),
            (Self::Commit, _) => Err(StaleStateError::JobNoLongerCommitReady),
            (Self::Cleanup, _) => Err(StaleStateError::JobNoLongerCleanupReady),
        }
    }
}

/// The job state that an event requires.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, Clone, Copy)]
pub enum StateRequirement {
    /// The job is [`JobState::Ready`]: a start.
    Ready,

    /// The job is in the state that runs the tasks of the lane.
    Lane(Lane),

    /// The job is in any state that a cancel can leave, i.e., neither [`JobState::CleanupReady`]
    /// nor terminal.
    Cancellable,
}

impl StateRequirement {
    /// Checks that a job in `state` meets this requirement.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::JobAlreadyStarted`] if [`Self::Ready`] finds the job not
    ///   [`JobState::Ready`].
    /// * [`StaleStateError::JobAlreadyTerminated`] if [`Self::Cancellable`] finds the job
    ///   [`JobState::Succeeded`] or [`JobState::Failed`].
    /// * [`StaleStateError::JobCancellationAlreadyRequested`] if [`Self::Cancellable`] finds the
    ///   job [`JobState::CleanupReady`].
    /// * [`StaleStateError::JobAlreadyCancelled`] if [`Self::Cancellable`] finds the job
    ///   [`JobState::Cancelled`].
    /// * Forwards [`Lane::ensure_accepts`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
        r.is_ok() == match self {
            Self::Ready => state is Ready,
            Self::Lane(lane) => lane.runs_in(state),
            Self::Cancellable => !state.terminal() && !(state is CleanupReady),
        },
        state.terminal() ==> r.is_err(),
    ))]
    pub const fn ensure_met(self, state: JobState) -> Result<(), StaleStateError> {
        match self {
            Self::Ready => match state {
                JobState::Ready => Ok(()),
                _ => Err(StaleStateError::JobAlreadyStarted),
            },
            Self::Lane(lane) => lane.ensure_accepts(state),
            Self::Cancellable => match state {
                JobState::CleanupReady => Err(StaleStateError::JobCancellationAlreadyRequested),
                JobState::Cancelled => Err(StaleStateError::JobAlreadyCancelled),
                state if state.is_terminal() => Err(StaleStateError::JobAlreadyTerminated(state)),
                _ => Ok(()),
            },
        }
    }
}

#[cfg(verus_keep_ghost)]
verus! {
impl Lane {
    pub open spec fn runs_in(self, state: JobState) -> bool {
        match self {
            Self::Regular => state is Running,
            Self::Commit => state is CommitReady,
            Self::Cleanup => state is CleanupReady,
        }
    }
}
}
