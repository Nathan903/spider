//! Task execution states shared by storage and its clients.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Enum for all possible states of a task.
#[derive(Debug, Clone, Eq, PartialEq)]
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed(String),
    Cancelled,
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl TaskState {
    /// # Returns
    ///
    /// Whether the state is a terminal state. Terminal states include:
    ///
    /// * [`TaskState::Succeeded`]
    /// * [`TaskState::Failed`]
    /// * [`TaskState::Cancelled`]
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(terminal =>
        ensures terminal == matches!(self, Self::Succeeded | Self::Failed(_) | Self::Cancelled),
    ))]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed(..) | Self::Cancelled)
    }
}
