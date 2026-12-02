//! State requirements for operations on a locked job.

use spider_core::job::JobState;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) enum Mismatch {
    NotStarted,
    Unexpected,
    Stale,
}

/// Checks that a job in the `actual` state satisfies the operation's `required` state.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`Mismatch::NotStarted`] if a regular task request targets a job that has not started.
/// * [`Mismatch::Unexpected`] if a termination task request targets a job in an unexpected state.
/// * [`Mismatch::Stale`] if the job is in any other state.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_ok() == (actual == required),
        matches!(result, Err(Mismatch::NotStarted)) == (required is Running && actual is Ready),
        matches!(result, Err(Mismatch::Unexpected)) == (
            (required is CommitReady && (actual is Ready || actual is Running))
            || (required is CleanupReady
                && (actual is Ready || actual is Running || actual is CommitReady))
        ),
        (required is Running || required is CommitReady || required is CleanupReady)
            && actual.rank() > required.rank() ==> matches!(result, Err(Mismatch::Stale)),
))]
pub(super) fn check(actual: JobState, required: JobState) -> Result<(), Mismatch> {
    if actual == required {
        return Ok(());
    }
    Err(match required {
        JobState::Running if matches!(actual, JobState::Ready) => Mismatch::NotStarted,
        JobState::CommitReady
            if !actual.is_terminal()
                && !matches!(
                    actual,
                    JobState::CleanupReady | JobState::BlockingOnChildren
                ) =>
        {
            Mismatch::Unexpected
        }
        JobState::CleanupReady
            if !actual.is_terminal() && !matches!(actual, JobState::BlockingOnChildren) =>
        {
            Mismatch::Unexpected
        }
        _ => Mismatch::Stale,
    })
}
