//! Child job limits and compressed submissions received from tasks.

#[cfg(not(verus_keep_ghost))]
use serde::Deserialize;
#[cfg(not(verus_keep_ghost))]
use serde::Serialize;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The maximum number of child jobs of one job, over all of its tasks' reports.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_CHILDREN_PER_JOB: usize = 1024;

/// The maximum compressed size of the child jobs of one job, over all of its tasks' reports.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_JOB_CHILDREN_SIZE: u64 = 16 * 1024 * 1024;

/// The maximum compressed size of child job submissions from one task.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_TASK_CHILDREN_SIZE: u64 = 16 * 1024 * 1024;

/// A job submission as submitted: its zstd-compressed serialized task graph and its zstd-compressed
/// serialized job inputs, not validated yet.
#[cfg_attr(not(verus_keep_ghost), derive(Serialize, Deserialize))]
#[cfg_attr(verus_keep_ghost, verifier::verify, verifier::external_derive(Clone))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressedJobSubmission {
    pub compressed_serialized_task_graph: Vec<u8>,
    pub compressed_serialized_job_inputs: Vec<u8>,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl CompressedJobSubmission {
    /// # Returns
    ///
    /// The total size of the compressed serialized task graph and job inputs.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(size =>
        requires self.bytes() <= u64::MAX,
        ensures size == self.bytes(),
    ))]
    pub const fn size(&self) -> u64 {
        self.compressed_serialized_task_graph.len() as u64
            + self.compressed_serialized_job_inputs.len() as u64
    }
}

#[cfg(verus_keep_ghost)]
verus! {
impl CompressedJobSubmission {
    pub open spec fn bytes(self) -> nat {
        self.compressed_serialized_task_graph@.len() + self.compressed_serialized_job_inputs@.len()
    }
}
}
