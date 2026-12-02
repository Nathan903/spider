//! The plan of a round of job-tree events.

use std::collections::HashMap;

use spider_core::job::JobState;
use spider_core::types::id::JobId;

use crate::cache::error::InternalError;
use crate::cache::task::PreparedChild;
use crate::cache::tree::ChildJobUsage;
use crate::cache::tree::TreeNode;
use crate::cache::tree::TreeStructure;
use crate::cache::tree::changes::EventPlan;
use crate::cache::tree::changes::PlanningError;
use crate::cache::tree::changes::PlanningInput;
use crate::limits::MAX_ERROR_MESSAGE_CHARS;
use crate::limits::MAX_PROPAGATED_MESSAGE_CHARS;
use crate::limits::round::MeasuredPayload;

/// The tree as the planner reads it: the tree's structure with the plan of the round's earlier
/// events applied.
///
/// # Type Parameters
///
/// * `'structure_lifetime` - The lifetime of the [`TreeStructure`] that the overlay reads.
pub(super) struct Overlay<'structure_lifetime> {
    structure: &'structure_lifetime TreeStructure,
    planned_states: HashMap<JobId, JobState>,
    planned_num_active_children: HashMap<JobId, usize>,
}

impl<'structure_lifetime> Overlay<'structure_lifetime> {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// The overlay of `structure` with nothing planned yet.
    pub(super) fn new(structure: &'structure_lifetime TreeStructure) -> Self {
        Self {
            structure,
            planned_states: HashMap::new(),
            planned_num_active_children: HashMap::new(),
        }
    }

    /// Records an admitted event's plan in the overlay, so that the round's later events read its
    /// result.
    fn merge(&mut self, event_plan: &EventPlan) {
        for update in &event_plan.updates {
            self.planned_states.insert(update.job_id, update.to);
        }
        self.planned_num_active_children
            .extend(&event_plan.num_active_children);
    }

    /// # Returns
    ///
    /// The node of the tree's job `job_id`, with the state and the number of active children that
    /// the round's earlier events plan for it, or [`None`] if the job is not in the tree.
    fn node(&self, job_id: JobId) -> Option<TreeNode> {
        let node = self.structure.node(job_id)?;
        Some(self.planned(job_id, node))
    }

    /// # Returns
    ///
    /// The structure's node `node` of the tree's job `job_id`, with the state and the number of
    /// active children that the round's earlier events plan for it.
    fn planned(&self, job_id: JobId, node: &TreeNode) -> TreeNode {
        TreeNode {
            state: self
                .planned_states
                .get(&job_id)
                .copied()
                .unwrap_or(node.state),
            num_active_children: self
                .planned_num_active_children
                .get(&job_id)
                .copied()
                .unwrap_or(node.num_active_children),
            ..*node
        }
    }
}

impl PlanningInput<PreparedChild> for Overlay<'_> {
    fn account(&self, current: u64, event: &EventPlan) -> MeasuredPayload {
        measured_payload(current, event)
    }

    fn apply(&mut self, event: &EventPlan) {
        self.merge(event);
    }

    fn into_counts(self) -> HashMap<JobId, usize> {
        self.planned_num_active_children
    }

    fn root_id(&self) -> JobId {
        self.structure.root_id()
    }

    fn node(&self, job_id: JobId) -> Option<TreeNode> {
        self.node(job_id)
    }

    fn nodes(&self) -> Vec<(JobId, TreeNode)> {
        let mut nodes: Vec<_> = self
            .structure
            .nodes
            .iter()
            .map(|(id, node)| (*id, self.planned(*id, node)))
            .collect();
        nodes.sort_unstable_by_key(|(id, _)| id.get());
        nodes
    }

    fn child_usage(
        &self,
        job_id: JobId,
        children: &[PreparedChild],
    ) -> Result<ChildJobUsage, PlanningError> {
        let children = ChildJobUsage::of(children);
        if !children.is_within_job_limits() {
            return Err(PlanningError::ChildrenOverJobLimits {
                job_id,
                count: children.count,
                size: children.size,
            });
        }
        Ok(children)
    }

    fn failure_message(&self, job_id: JobId, message: &str) -> String {
        let stored_message = truncate_chars(message, MAX_ERROR_MESSAGE_CHARS);
        if stored_message.len() < message.len() {
            tracing::warn!(
                job_id = job_id.get(),
                message_bytes = message.len(),
                max_chars = MAX_ERROR_MESSAGE_CHARS,
                "A job's failure message exceeds the maximum length and is truncated."
            );
        }
        stored_message.to_owned()
    }

    fn propagated_message(&self, job_id: JobId, message: &str) -> String {
        let mut propagated_message = format!("descendant job {job_id} failed: {message}");
        let propagated_message_len =
            truncate_chars(&propagated_message, MAX_PROPAGATED_MESSAGE_CHARS).len();
        propagated_message.truncate(propagated_message_len);
        propagated_message
    }
}

impl From<PlanningError> for InternalError {
    fn from(error: PlanningError) -> Self {
        match error {
            PlanningError::JobConflict(id) => Self::JobChangedTwiceInRound(id),
            PlanningError::NonRootCancelled(id) => Self::NonRootCancelled(id),
            PlanningError::JobNotFound(id) => Self::JobNotFound(id),
            PlanningError::BlockingJobWithoutActiveChild(id) => {
                Self::BlockingJobWithoutActiveChild(id)
            }
            PlanningError::UnexpectedParentState {
                job_id,
                parent_id,
                state,
            } => Self::UnexpectedParentState {
                job_id,
                parent_id,
                state,
            },
            PlanningError::ChildrenOverJobLimits {
                job_id,
                count,
                size,
            } => Self::ChildrenOverJobLimits {
                job_id,
                count,
                size,
            },
        }
    }
}

/// Counts the output and registered-child bytes the database will receive.
fn measured_payload(current: u64, event: &EventPlan) -> MeasuredPayload {
    let outputs_size: u64 = event
        .updates
        .iter()
        .filter_map(|update| update.outputs.as_ref())
        .flatten()
        .map(|output| output.len() as u64)
        .sum();
    let incoming = outputs_size + event.registration.map_or(0, |children| children.size);
    crate::limits::round::measure(current, incoming)
}

/// # Returns
///
/// The first `max_chars` characters of `message`.
fn truncate_chars(message: &str, max_chars: usize) -> &str {
    message
        .char_indices()
        .nth(max_chars)
        .map_or(message, |(end, _)| &message[..end])
}

#[cfg(test)]
mod tests {
    use spider_core::job::JobState;
    use spider_core::types::id::JobId;

    use super::measured_payload;
    use crate::cache::tree::ChildJobUsage;
    use crate::cache::tree::Plan;
    use crate::cache::tree::RoundOutcome;
    use crate::cache::tree::TreeNode;
    use crate::cache::tree::changes::Admission;
    use crate::cache::tree::changes::EventPlan;
    use crate::limits::MAX_ROUND_PAYLOAD;

    fn admission(plan: &Plan, event: &EventPlan) -> Admission {
        plan.admission(event, measured_payload).0
    }

    fn merge(plan: &mut Plan, event: EventPlan) {
        let total = measured_payload(plan.payload_size, &event).total();
        plan.merge_payload(event, total);
    }

    /// # Returns
    ///
    /// The plan of the regular tasks of the job `job_id` being done with two outputs of
    /// `payload_size` bytes in all.
    ///
    /// # Panics
    ///
    /// Panics if `payload_size` does not fit in a `usize`.
    fn completion(job_id: u64, payload_size: u64) -> EventPlan {
        let payload_size = usize::try_from(payload_size).expect("the payload should fit a usize");
        let first_output_size = payload_size / 2;
        EventPlan::complete_regular_tasks(
            JobId::from(job_id),
            &TreeNode {
                state: JobState::Running,
                parent: None,
                has_commit: false,
                has_cleanup: false,
                num_active_children: 0,
            },
            vec![
                vec![0; first_output_size],
                vec![0; payload_size - first_output_size],
            ],
        )
    }

    /// # Returns
    ///
    /// The plan of the regular tasks of the job `job_id` being done with no output and `children`.
    fn registration(job_id: u64, children: ChildJobUsage) -> EventPlan {
        EventPlan::register_children(JobId::from(job_id), Vec::new(), children)
    }

    #[test]
    fn the_payload_budget_defers_only_an_event_that_would_exceed_it_after_other_payload() {
        let mut plan = Plan::default();
        assert_eq!(
            admission(&plan, &completion(2, MAX_ROUND_PAYLOAD + 1)),
            Admission::Admitted,
            "a round without payload should admit any payload"
        );

        merge(&mut plan, completion(2, MAX_ROUND_PAYLOAD + 1));
        assert_eq!(
            admission(&plan, &completion(3, 1)),
            Admission::PayloadBudgetExceeded
        );
        assert_eq!(
            admission(&plan, &EventPlan::complete_commit(JobId::from(3))),
            Admission::Admitted,
            "a round over its payload budget should admit an event without payload"
        );

        let mut plan = Plan::default();
        merge(&mut plan, completion(2, MAX_ROUND_PAYLOAD - 2));
        assert_eq!(admission(&plan, &completion(3, 2)), Admission::Admitted);
        assert_eq!(
            admission(&plan, &completion(3, 3)),
            Admission::PayloadBudgetExceeded
        );
    }

    #[test]
    fn a_child_set_counts_toward_the_round_payload() {
        let children = ChildJobUsage {
            count: 1,
            size: MAX_ROUND_PAYLOAD,
        };
        let mut plan = Plan::default();
        let registration = registration(2, children);
        assert_eq!(admission(&plan, &registration), Admission::Admitted);

        merge(&mut plan, registration);
        assert_eq!(
            admission(&plan, &completion(3, 1)),
            Admission::PayloadBudgetExceeded
        );
    }

    #[test]
    fn every_child_set_of_a_round_is_planned_in_order_within_the_payload_budget() {
        let children = ChildJobUsage { count: 1, size: 1 };
        let mut plan = Plan::default();
        merge(&mut plan, completion(2, 1));
        merge(&mut plan, registration(3, children));
        assert_eq!(
            admission(&plan, &registration(4, children)),
            Admission::Admitted
        );

        merge(&mut plan, registration(4, children));
        assert!(
            matches!(
                plan.outcomes.as_slice(),
                [
                    RoundOutcome::Planned {
                        has_child_registration: false,
                        ..
                    },
                    RoundOutcome::Planned {
                        has_child_registration: true,
                        ..
                    },
                    RoundOutcome::Planned {
                        has_child_registration: true,
                        ..
                    },
                ]
            ),
            "a round with two child sets gave {:?}",
            plan.outcomes
        );
        assert_eq!(
            admission(
                &plan,
                &registration(
                    5,
                    ChildJobUsage {
                        count: 1,
                        size: MAX_ROUND_PAYLOAD,
                    }
                )
            ),
            Admission::PayloadBudgetExceeded
        );
    }
}
