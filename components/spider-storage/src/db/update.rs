//! A guarded state change written by a committer round.

use spider_core::job::JobState;
use spider_core::types::id::JobId;
use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// One guarded job state update of a tree transition.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[cfg_attr(not(verus_keep_ghost), derive(Clone))]
#[derive(Debug, PartialEq, Eq)]
pub struct JobStateUpdate {
    pub job_id: JobId,

    /// The exact state the job's row must be in.
    pub from: JobState,

    pub to: JobState,

    /// The job outputs to persist, if any.
    pub outputs: Option<Vec<TaskOutput>>,

    /// The error message to persist, if any.
    pub error_message: Option<String>,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl JobStateUpdate {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// An update of `job_id` from `from` to `to` that writes no outputs and no error message.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns
        (Self { job_id, from, to, outputs: None, error_message: None }),
    ))]
    pub const fn new(job_id: JobId, from: JobState, to: JobState) -> Self {
        Self {
            job_id,
            from,
            to,
            outputs: None,
            error_message: None,
        }
    }
}
