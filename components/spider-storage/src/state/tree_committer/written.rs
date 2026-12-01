//! Cache writes authorized by the database result for one committer round.

use spider_core::job::JobState;
use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct Transition {
    pub(crate) job_id: JobId,
    pub(crate) from: JobState,
    pub(crate) to: JobState,
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct WrittenRound {
    transitions: Vec<Transition>,
}

#[cfg(verus_keep_ghost)]
verus! {
    impl WrittenRound {
        pub(super) closed spec fn updates(self) -> Seq<Transition> { self.transitions@ }
    }
    impl CommittedTransition<'_> {
        pub(crate) closed spec fn update(self) -> Transition { *self.0 }
    }
}

/// Waits for the DB write before releasing its transitions for cache application.
///
/// # Returns
///
/// The unchanged transition list and the child IDs returned by the write on success.
///
/// # Errors
///
/// Forwards the database write's error without releasing a transition.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures write.awaited(),
        match (write@, result) {
            (Ok(ids), Ok((round, returned))) => {
                round.updates() == transitions@ && returned@ == ids@
            },
            (Err(error), Err(returned)) => error == returned,
            _ => false,
        },
))]
pub(super) async fn confirm<ErrorType>(
    write: impl Future<Output = Result<Vec<JobId>, ErrorType>>,
    transitions: Vec<Transition>,
) -> Result<(WrittenRound, Vec<JobId>), ErrorType> {
    let ids = write.await?;
    Ok((WrittenRound { transitions }, ids))
}

impl WrittenRound {
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result@ == self.updates()))]
    pub(super) fn transitions(&self) -> &[Transition] {
        &self.transitions
    }

    /// # Returns
    ///
    /// A cache write for the transition at `index` in this confirmed round.
    ///
    /// # Panics
    ///
    /// Panics if `index` is outside this round.
    #[cfg_attr(verus_keep_ghost, verus_spec(change =>
        requires index < self.updates().len(),
        ensures change.update() == self.updates()[index as int],
    ))]
    pub(super) fn change(&self, index: usize) -> CommittedTransition<'_> {
        CommittedTransition(&self.transitions[index])
    }
}

/// An immutable transition borrowed from a confirmed DB write.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct CommittedTransition<'round>(&'round Transition);

impl<'round> CommittedTransition<'round> {
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures *result == self.update()))]
    pub(crate) const fn transition(&self) -> &'round Transition {
        self.0
    }

    /// Applies the written state only if the cache still holds the expected source state.
    ///
    /// # Errors
    ///
    /// Returns the unchanged cache state on a mismatch.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        ensures
            result.is_ok() == (*old(state) == self.update().from),
            match result {
                Ok(()) => *final(state) == self.update().to,
                Err(actual) => actual == *old(state) && *final(state) == *old(state),
            },
    ))]
    pub(crate) fn apply(&self, state: &mut JobState) -> Result<(), JobState> {
        if *state != self.0.from {
            return Err(*state);
        }
        *state = self.0.to;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) const fn for_test(transition: &'round Transition) -> Self {
        Self(transition)
    }
}
