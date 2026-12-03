//! Cached and persisted job states and their legal transitions.

#[cfg(not(verus_keep_ghost))]
use spider_derive::MySqlEnum;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Enum for all possible states of a job.
#[cfg_attr(
    not(verus_keep_ghost),
    derive(strum::Display, strum::EnumIter, MySqlEnum)
)]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[cfg_attr(verus_keep_ghost, derive(StructuralEq))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Ready,
    Running,
    CommitReady,
    CleanupReady,
    Succeeded,
    Failed,
    Cancelled,
    BlockingOnChildren,
}

#[cfg(verus_keep_ghost)]
verus! {
impl JobState {
    pub open spec fn terminal(self) -> bool {
        self is Succeeded || self is Failed || self is Cancelled
    }

    pub open spec fn can_move_to(self, to: Self) -> bool {
        &&& self.rank() < to.rank()
        &&& (self is Ready ==> to is Running || to is Cancelled)
        &&& (self is CleanupReady ==> !(to is Succeeded))
    }

    pub open spec fn rank(self) -> nat {
        match self {
            Self::Ready => 0,
            Self::Running => 1,
            Self::BlockingOnChildren => 2,
            Self::CommitReady => 3,
            Self::CleanupReady => 4,
            Self::Succeeded | Self::Failed | Self::Cancelled => 5,
        }
    }
}
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl JobState {
    /// # Returns
    ///
    /// Whether the stat is a terminal state. Terminal states include:
    /// * [`JobState::Succeeded`]
    /// * [`JobState::Failed`]
    /// * [`JobState::Cancelled`]
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result == self.terminal()))]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }

    /// # Returns
    ///
    /// Whether the state transition `from` -> `to` is valid.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns from.can_move_to(to)))]
    pub const fn is_valid_transition(from: Self, to: Self) -> bool {
        match to {
            Self::Ready => false,
            Self::Running => matches!(from, Self::Ready),
            Self::BlockingOnChildren => matches!(from, Self::Running),
            Self::CommitReady => matches!(from, Self::Running | Self::BlockingOnChildren),
            Self::CleanupReady | Self::Succeeded => matches!(
                from,
                Self::Running | Self::CommitReady | Self::BlockingOnChildren
            ),
            Self::Failed => matches!(
                from,
                Self::Running | Self::CommitReady | Self::CleanupReady | Self::BlockingOnChildren
            ),
            Self::Cancelled => matches!(
                from,
                Self::Ready
                    | Self::Running
                    | Self::CommitReady
                    | Self::CleanupReady
                    | Self::BlockingOnChildren
            ),
        }
    }

    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}
