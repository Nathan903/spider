//! Ready work announced by a tree transition.

#[cfg(verus_keep_ghost)]
use spider_core::job::JobState;
use spider_core::task::TaskIndex;
use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Ready work that a plan makes available once its updates are applied.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub enum Publication {
    /// The ready tasks of a job.
    Ready {
        job_id: JobId,
        task_indices: Vec<TaskIndex>,
    },

    /// The commit task of a job.
    Commit(JobId),

    /// The cleanup task of a job.
    Cleanup(JobId),
}

impl Publication {
    /// # Returns
    ///
    /// The job whose work the publication makes available.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(id => ensures id == self.owner()))]
    pub const fn job_id(&self) -> JobId {
        match self {
            Self::Ready { job_id, .. } | Self::Commit(job_id) | Self::Cleanup(job_id) => *job_id,
        }
    }
}

#[cfg(verus_keep_ghost)]
verus! {
impl Publication {
    pub open spec fn owner(self) -> JobId {
        match self {
            Self::Ready { job_id, .. } | Self::Commit(job_id) | Self::Cleanup(job_id) => job_id,
        }
    }

    pub open spec fn announced(self) -> JobState {
        match self {
            Self::Ready { .. } => JobState::Running,
            Self::Commit(_) => JobState::CommitReady,
            Self::Cleanup(_) => JobState::CleanupReady,
        }
    }
}
}
