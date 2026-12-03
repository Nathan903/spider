//! The variants of `spider_storage::cache::error` that [`crate::base`] constructs.
//!
//! The production enums have more variants, and `thiserror` derives their conversions into
//! [`CacheError`]. The conversions below wrap the source error in the same variant.

use spider_core::task::TaskState;
use vstd::prelude::*;

verus! {

pub enum CacheError {
    Internal(InternalError),
    StaleState(StaleStateError),
}

pub enum InternalError {
    TaskNotRunning,
    TaskNotReady,
    TaskGraphCorrupted(String),
}

pub enum StaleStateError {
    TaskInstanceLimitExceeded,
    TaskAlreadyTerminated(TaskState),
    InvalidTaskInstanceId,
}

impl vstd::std_specs::convert::FromSpecImpl<InternalError> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(error: InternalError) -> Self {
        CacheError::Internal(error)
    }
}

impl From<InternalError> for CacheError {
    fn from(error: InternalError) -> Self {
        CacheError::Internal(error)
    }
}

impl vstd::std_specs::convert::FromSpecImpl<StaleStateError> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(error: StaleStateError) -> Self {
        CacheError::StaleState(error)
    }
}

impl From<StaleStateError> for CacheError {
    fn from(error: StaleStateError) -> Self {
        CacheError::StaleState(error)
    }
}

} // verus!
