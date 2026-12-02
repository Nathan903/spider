//! Shutdown decisions for abandoned or partially completed handler bodies.

use std::task::Poll;

#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
#[verifier::external_type_specification]
#[verifier::accept_recursive_types(ValueType)]
pub struct ExPoll<ValueType>(Poll<ValueType>);
}

/// An abandoned handler failure requiring a log or a fatal shutdown.
///
/// # Type Parameters
///
/// * `BodyError` - The type of the error that the handler body returns.
/// * `JoinError` - The type of the error that joining the handler task returns.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub enum AbandonedFailure<BodyError, JoinError> {
    DuringShutdown(BodyError),
    Fatal(BodyError),
    Panicked(JoinError),
}

/// Retains the join handle only while its result has not been delivered.
///
/// # Type Parameters
///
/// * `HandleType` - The type of the join handle.
/// * `ValueType` - The type of the value that the handle delivers.
///
/// # Returns
///
/// The original poll result.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == observed,
        *final(pending) == if observed is Ready { None } else { *old(pending) },
))]
pub fn after_poll<HandleType, ValueType>(
    pending: &mut Option<HandleType>,
    observed: Poll<ValueType>,
) -> Poll<ValueType> {
    match observed {
        Poll::Ready(value) => {
            *pending = None;
            Poll::Ready(value)
        }
        Poll::Pending => Poll::Pending,
    }
}

/// Transfers the still-pending join handle to its supervisor at most once.
///
/// # Type Parameters
///
/// * `HandleType` - The type of the join handle.
/// * `StartType` - The type that starting supervision returns.
///
/// # Returns
///
/// The result of starting supervision, or `None` if the result was already delivered.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires *old(pending) matches Some(h) ==> start.requires((h,)),
    ensures final(pending).is_none(), match (*old(pending), result) {
        (Some(h), Some(r)) => start.ensures((h,), r),
        (None, None) => true,
        _ => false,
    },
))]
pub fn handoff_pending<HandleType, StartType>(
    pending: &mut Option<HandleType>,
    start: impl FnOnce(HandleType) -> StartType,
) -> Option<StartType> {
    pending.take().map(start)
}

/// A dropped guard must upgrade shutdown to fatal unless the service was already stopping without a
/// panic. Observe shutdown lazily: a panic is fatal even if shutdown races with the drop.
#[cfg_attr(verus_keep_ghost, verus_spec(fatal =>
    requires is_stopping.requires(()),
    ensures if panicking { fatal } else { is_stopping.ensures((), !fatal) },
))]
pub fn partial_mutation_is_fatal(panicking: bool, is_stopping: impl FnOnce() -> bool) -> bool {
    panicking || !is_stopping()
}

/// Joins the original spawned body after its RPC stops waiting for it.
///
/// # Type Parameters
///
/// * `ValueType` - The type of the value that the body returns on success.
/// * `BodyError` - The type of the error that the body returns.
/// * `JoinError` - The type of the error that joining the body's task returns.
///
/// # Returns
///
/// The failure requiring action, or `None` for a completed body, a nonfatal error, or a join error
/// other than panic. A panic wins even during graceful shutdown.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires
        forall|e: &BodyError| is_fatal.requires((e,)),
        forall|e: &JoinError| is_panic.requires((e,)),
        is_graceful.requires(()),
    ensures
        body.awaited(),
        match (body@, result) {
            (Ok(Ok(_)), None) => true,
            (Ok(Err(e)), None) => is_fatal.ensures((&e,), false),
            (Ok(Err(e)), Some(AbandonedFailure::DuringShutdown(actual))) =>
                e == actual && is_fatal.ensures((&e,), true) && is_graceful.ensures((), true),
            (Ok(Err(e)), Some(AbandonedFailure::Fatal(actual))) =>
                e == actual && is_fatal.ensures((&e,), true) && is_graceful.ensures((), false),
            (Err(e), Some(AbandonedFailure::Panicked(actual))) =>
                e == actual && is_panic.ensures((&e,), true),
            (Err(e), None) => is_panic.ensures((&e,), false),
            _ => false,
        },
))]
pub async fn join_abandoned<ValueType, BodyError, JoinError>(
    body: impl Future<Output = Result<Result<ValueType, BodyError>, JoinError>>,
    is_fatal: impl FnOnce(&BodyError) -> bool,
    is_panic: impl FnOnce(&JoinError) -> bool,
    is_graceful: impl FnOnce() -> bool,
) -> Option<AbandonedFailure<BodyError, JoinError>> {
    match body.await {
        Ok(Err(error)) if is_fatal(&error) => Some(if is_graceful() {
            AbandonedFailure::DuringShutdown(error)
        } else {
            AbandonedFailure::Fatal(error)
        }),
        Err(error) if is_panic(&error) => Some(AbandonedFailure::Panicked(error)),
        _ => None,
    }
}
