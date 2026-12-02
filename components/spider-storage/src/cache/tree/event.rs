//! The job-level events of a job tree and their outcomes.

use std::fmt;
use std::ops::Add;
use std::ops::Sub;

use spider_core::types::id::JobId;

use crate::cache::error::CacheError;
use crate::cache::task::PreparedChild;
use crate::cache::tree::changes::ChildJobUsage;
use crate::cache::tree::changes::EventKind;
use crate::cache::tree::changes::TreeEventOutcome;
use crate::limits::MAX_CHILDREN_PER_JOB;
use crate::limits::MAX_JOB_CHILDREN_SIZE;

/// A job-level event of one job of a tree.
#[derive(Debug)]
pub struct TreeEvent {
    pub job_id: JobId,
    pub kind: TreeEventKind,
}

/// The planner event carrying the production child submissions.
pub type TreeEventKind = EventKind<PreparedChild>;

impl fmt::Debug for TreeEventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name: &'static str = self.into();
        match self {
            Self::Start { ready_task_indices } => f
                .debug_struct(name)
                .field("num_ready_tasks", &ready_task_indices.len())
                .finish(),
            Self::RegularTasksDone { outputs, children } => f
                .debug_struct(name)
                .field("num_outputs", &outputs.len())
                .field("num_children", &children.len())
                .finish(),
            Self::TerminalFailure { lane, .. } => f
                .debug_struct(name)
                .field("lane", lane)
                .finish_non_exhaustive(),
            Self::CommitDone | Self::CleanupDone | Self::CancelRoot => f.write_str(name),
        }
    }
}

/// The reply to an event.
pub type TreeEventReply = Result<TreeEventOutcome, CacheError>;

impl ChildJobUsage {
    /// # Returns
    ///
    /// The usage of `children`.
    #[must_use]
    pub fn of(children: &[PreparedChild]) -> Self {
        Self {
            count: children.len(),
            size: children.iter().fold(0, |size, child| {
                size.saturating_add(child.submission().size())
            }),
        }
    }

    /// # Returns
    ///
    /// Whether the children fit within the limits of one job: at most [`MAX_CHILDREN_PER_JOB`]
    /// children of at most [`MAX_JOB_CHILDREN_SIZE`] bytes.
    #[must_use]
    pub const fn is_within_job_limits(self) -> bool {
        self.count <= MAX_CHILDREN_PER_JOB && self.size <= MAX_JOB_CHILDREN_SIZE
    }
}

impl Add for ChildJobUsage {
    type Output = Self;

    /// # Returns
    ///
    /// The usage of the union of the children of `self` and `other`, saturating at the numeric
    /// bounds.
    fn add(self, other: Self) -> Self {
        Self {
            count: self.count.saturating_add(other.count),
            size: self.size.saturating_add(other.size),
        }
    }
}

impl Sub for ChildJobUsage {
    type Output = Self;

    /// # Returns
    ///
    /// The usage of the children of `self` without those of `other`, saturating at zero.
    fn sub(self, other: Self) -> Self {
        Self {
            count: self.count.saturating_sub(other.count),
            size: self.size.saturating_sub(other.size),
        }
    }
}

#[cfg(test)]
mod tests {
    use spider_core::job::JobState;
    use strum::IntoEnumIterator;

    use super::ChildJobUsage;
    use crate::cache::error::StaleStateError;
    use crate::cache::task::PreparedChild;
    use crate::cache::tree::Lane;
    use crate::cache::tree::TreeEventKind;
    use crate::cache::tree::test_utils::failure;
    use crate::cache::tree::test_utils::start;
    use crate::state::test_utils::create_test_child_submission_with_independent_tasks;
    use crate::state::test_utils::create_test_prepared_child;

    #[test]
    fn start_is_accepted_only_by_a_ready_job() {
        for state in JobState::iter() {
            let result = start().ensure_accepts(state);
            let is_expected = if state == JobState::Ready {
                matches!(result, Ok(()))
            } else {
                matches!(result, Err(StaleStateError::JobAlreadyStarted))
            };
            assert!(is_expected, "a start in {state} gave {result:?}");
        }
    }

    #[test]
    fn a_task_event_is_accepted_only_in_its_lanes_state() {
        use std::mem::discriminant;

        for (kind, lane_state, no_longer_error) in [
            (
                TreeEventKind::RegularTasksDone {
                    outputs: Vec::new(),
                    children: Vec::new(),
                },
                JobState::Running,
                StaleStateError::JobNoLongerRunning,
            ),
            (
                TreeEventKind::CommitDone,
                JobState::CommitReady,
                StaleStateError::JobNoLongerCommitReady,
            ),
            (
                TreeEventKind::CleanupDone,
                JobState::CleanupReady,
                StaleStateError::JobNoLongerCleanupReady,
            ),
            (
                failure(Lane::Regular, "boom"),
                JobState::Running,
                StaleStateError::JobNoLongerRunning,
            ),
            (
                failure(Lane::Commit, "boom"),
                JobState::CommitReady,
                StaleStateError::JobNoLongerCommitReady,
            ),
            (
                failure(Lane::Cleanup, "boom"),
                JobState::CleanupReady,
                StaleStateError::JobNoLongerCleanupReady,
            ),
        ] {
            for state in JobState::iter() {
                let result = kind.ensure_accepts(state);
                let is_expected = if state == lane_state {
                    matches!(result, Ok(()))
                } else if state.is_terminal() {
                    matches!(
                        result,
                        Err(StaleStateError::JobAlreadyTerminated(terminal_state))
                            if terminal_state == state
                    )
                } else {
                    result
                        .as_ref()
                        .is_err_and(|error| discriminant(error) == discriminant(&no_longer_error))
                };
                assert!(is_expected, "{kind:?} in {state} gave {result:?}");
            }
        }
    }

    #[test]
    fn cancel_root_is_accepted_until_the_root_is_cleanup_ready_or_terminal() {
        for state in [
            JobState::Ready,
            JobState::Running,
            JobState::BlockingOnChildren,
            JobState::CommitReady,
        ] {
            let result = TreeEventKind::CancelRoot.ensure_accepts(state);
            assert!(
                matches!(result, Ok(())),
                "a cancel in {state} gave {result:?}"
            );
        }

        let result = TreeEventKind::CancelRoot.ensure_accepts(JobState::CleanupReady);
        assert!(
            matches!(
                result,
                Err(StaleStateError::JobCancellationAlreadyRequested)
            ),
            "a cancel in CleanupReady gave {result:?}"
        );

        let result = TreeEventKind::CancelRoot.ensure_accepts(JobState::Cancelled);
        assert!(
            matches!(result, Err(StaleStateError::JobAlreadyCancelled)),
            "a cancel in Cancelled gave {result:?}"
        );

        for state in [JobState::Succeeded, JobState::Failed] {
            let result = TreeEventKind::CancelRoot.ensure_accepts(state);
            assert!(
                matches!(
                    result,
                    Err(StaleStateError::JobAlreadyTerminated(terminal_state))
                        if terminal_state == state
                ),
                "a cancel in {state} gave {result:?}"
            );
        }
    }

    #[tokio::test]
    async fn child_job_usage_of_children_counts_them_and_sums_their_submission_sizes()
    -> anyhow::Result<()> {
        let children = [
            create_test_prepared_child(0).await,
            PreparedChild::create(create_test_child_submission_with_independent_tasks(2)).await?,
        ];
        let usage = ChildJobUsage::of(&children);
        assert_eq!(
            usage,
            ChildJobUsage {
                count: 2,
                size: children[0].submission().size() + children[1].submission().size(),
            }
        );
        Ok(())
    }

    #[test]
    fn child_job_usage_addition_saturates_at_the_numeric_bounds() {
        let usage = ChildJobUsage {
            count: usize::MAX,
            size: u64::MAX,
        } + ChildJobUsage { count: 1, size: 1 };
        assert_eq!(
            usage,
            ChildJobUsage {
                count: usize::MAX,
                size: u64::MAX,
            }
        );
    }

    #[tokio::test]
    async fn debug_shows_the_number_of_outputs_and_children_but_not_their_content() {
        let kind = TreeEventKind::RegularTasksDone {
            outputs: vec![b"recognizable output".to_vec(); 2],
            children: vec![create_test_prepared_child(0).await],
        };
        assert_eq!(
            format!("{kind:?}"),
            "RegularTasksDone { num_outputs: 2, num_children: 1 }"
        );
    }
}
