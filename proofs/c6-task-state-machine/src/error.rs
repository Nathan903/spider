use vstd::prelude::*;

verus! {

/// The errors that the task control block operations in C6 rely on.
///
/// The production code splits these across `StaleStateError` and `InternalError`. C6 only needs
/// which check rejected the operation, not the payload of `TaskAlreadyTerminated` or the message
/// of `TaskGraphCorrupted`.
pub enum CacheError {
    InvalidTaskInstanceId,
    TaskAlreadyTerminated,
    TaskNotReady,
    TaskNotRunning,
    TaskGraphCorrupted,
}

}
