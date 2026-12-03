//! Admission of a session ID presented by an RPC or read from the storage fence.

use spider_core::types::id::SessionId;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct SessionMismatch {
    pub current: SessionId,
    pub observed: SessionId,
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub enum FenceError<ReadError> {
    Read(ReadError),
    Missing,
    Mismatch(SessionMismatch),
}

/// # Errors
///
/// Returns an error if:
///
/// * [`SessionMismatch`] if the RPC or fence does not identify the current session.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_ok() == (current == observed),
        result matches Err(e) ==> e.current == current && e.observed == observed,
))]
pub const fn check_session(current: SessionId, observed: SessionId) -> Result<(), SessionMismatch> {
    if current != observed {
        return Err(SessionMismatch { current, observed });
    }
    Ok(())
}

/// Runs a task-instance RPC body only in the session it addresses.
///
/// # Type Parameters
///
/// * `ValueType` - The type of the value that the handler body returns.
/// * `BodyType` - The type of the handler body future.
///
/// # Returns
///
/// The body's result on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards [`check_session`]'s return values on failure, without polling the body.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires current == observed ==> build.requires(()),
    ensures match result {
        Ok(value) => current == observed && exists|body: BodyType|
            #[trigger] build.ensures((), body) && body.awaited() && value == body@,
        Err(mismatch) => current != observed && mismatch.current == current
            && mismatch.observed == observed,
    },
))]
pub async fn run_if_current<ValueType, BodyType: Future<Output = ValueType>>(
    current: SessionId,
    observed: SessionId,
    build: impl FnOnce() -> BodyType,
) -> Result<ValueType, SessionMismatch> {
    check_session(current, observed)?;
    Ok(build().await)
}

/// Awaits the SQL read before admitting a write or confirming a fence probe.
///
/// # Type Parameters
///
/// * `ReadError` - The type of the error that the SQL read returns.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`FenceError::Read`] if the SQL read fails.
/// * [`FenceError::Missing`] if the fence row does not exist.
/// * [`FenceError::Mismatch`] if the fence row holds a session other than the current one.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures read.awaited(), match (read@, result) {
        (Err(e), Err(FenceError::Read(actual))) => e == actual,
        (Ok(None), Err(FenceError::Missing)) => true,
        (Ok(Some(row)), Ok(())) => row == current,
        (Ok(Some(row)), Err(FenceError::Mismatch(mismatch))) => current != row
            && mismatch.current == current && mismatch.observed == row,
        _ => false,
    },
))]
pub async fn check_fence_read<ReadError>(
    current: SessionId,
    read: impl Future<Output = Result<Option<SessionId>, ReadError>>,
) -> Result<(), FenceError<ReadError>> {
    match read.await {
        Err(error) => Err(FenceError::Read(error)),
        Ok(None) => Err(FenceError::Missing),
        Ok(Some(observed)) => match check_session(current, observed) {
            Ok(()) => Ok(()),
            Err(mismatch) => Err(FenceError::Mismatch(mismatch)),
        },
    }
}
