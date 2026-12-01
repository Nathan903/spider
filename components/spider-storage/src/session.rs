//! Admission of a session ID presented by an RPC or read from the storage fence.

use spider_core::types::id::SessionId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct SessionMismatch {
    pub current: SessionId,
    pub observed: SessionId,
}

/// # Errors
///
/// Returns both IDs if the RPC or fence does not identify the current session.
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
