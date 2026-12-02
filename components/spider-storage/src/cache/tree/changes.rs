//! Job updates and the work made ready by those updates.

use std::collections::HashMap;

use spider_core::job::JobState;
use spider_core::task::TaskIndex;
use spider_core::types::id::JobId;
use spider_core::types::io::TaskOutput;
use vstd::prelude::verus_spec;
use vstd::prelude::verus_verify;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::cache::error::StaleStateError;
use crate::cache::tree::Lane;
use crate::cache::tree::Publication;
use crate::cache::tree::StateRequirement;
use crate::cache::tree::TreeNode;
use crate::db::JobStateUpdate;
use crate::limits::MeasuredPayload;

/// The kind of a job-level event.
///
/// A variant may carry the inputs that planning the event needs, e.g., the outputs of a job whose
/// regular tasks are done.
///
/// # Type Parameters
///
/// * `ChildType` - The type of the child jobs that an event carries.
#[cfg_attr(not(verus_keep_ghost), derive(strum::IntoStaticStr))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub enum EventKind<ChildType> {
    /// The root is started. Carries the root's ready task indices.
    Start { ready_task_indices: Vec<TaskIndex> },

    /// The job's last regular task succeeded. Carries the job's outputs and the children that its
    /// tasks prepared, in task order.
    RegularTasksDone {
        outputs: Vec<TaskOutput>,
        children: Vec<ChildType>,
    },

    /// The job's commit task succeeded.
    CommitDone,

    /// The job's cleanup task succeeded.
    CleanupDone,

    /// A task of the job in the [`Lane`] `lane` failed with no retry left.
    TerminalFailure { lane: Lane, message: String },

    /// The root is cancelled.
    CancelRoot,
}

#[cfg(verus_keep_ghost)]
verus! {
impl<ChildType> EventKind<ChildType> {
    pub open spec fn required(&self) -> StateRequirement {
        match *self {
            Self::Start { .. } => StateRequirement::Ready,
            Self::RegularTasksDone { .. } => StateRequirement::Lane(Lane::Regular),
            Self::CommitDone => StateRequirement::Lane(Lane::Commit),
            Self::CleanupDone => StateRequirement::Lane(Lane::Cleanup),
            Self::TerminalFailure { lane, .. } => StateRequirement::Lane(lane),
            Self::CancelRoot => StateRequirement::Cancellable,
        }
    }
}
}

impl<ChildType> EventKind<ChildType> {
    /// # Returns
    ///
    /// Whether an event of this kind travels on its tree's fast-forward channel: a
    /// [`Self::CancelRoot`] or a [`Self::TerminalFailure`].
    #[must_use]
    pub const fn is_fast_forward(&self) -> bool {
        matches!(self, Self::CancelRoot | Self::TerminalFailure { .. })
    }

    /// # Returns
    ///
    /// The job state that an event of this kind requires.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.required()))]
    pub const fn state_requirement(&self) -> StateRequirement {
        match self {
            Self::Start { .. } => StateRequirement::Ready,
            Self::RegularTasksDone { .. } => StateRequirement::Lane(Lane::Regular),
            Self::CommitDone => StateRequirement::Lane(Lane::Commit),
            Self::CleanupDone => StateRequirement::Lane(Lane::Cleanup),
            Self::TerminalFailure { lane, .. } => StateRequirement::Lane(*lane),
            Self::CancelRoot => StateRequirement::Cancellable,
        }
    }

    /// Checks that a job in `state` accepts an event of this kind.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * Forwards [`StateRequirement::ensure_met`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures r.is_ok() == match self.required() {
        StateRequirement::Ready => state is Ready,
        StateRequirement::Lane(lane) => lane.runs_in(state),
        StateRequirement::Cancellable => !state.terminal() && !(state is CleanupReady),
    }))]
    pub const fn ensure_accepts(&self, state: JobState) -> Result<(), StaleStateError> {
        self.state_requirement().ensure_met(state)
    }
}

/// The outcome of an event.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug)]
pub enum TreeEventOutcome {
    /// The event was applied. Carries the job's new state.
    Applied(JobState),

    /// The job's state does not accept the event, so nothing was written for it.
    Stale(StaleStateError),

    /// The event's job is not in the tree, or the tree's committer no longer takes events.
    Untracked,
}

/// The number of child jobs and the total size of their compressed submission.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChildJobUsage {
    pub count: usize,
    pub size: u64,
}

/// The plan of a round of events.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, Default)]
pub struct Plan {
    /// The guarded row updates to write, at most one per job.
    pub updates: Vec<JobStateUpdate>,

    /// The ready work to publish after the updates are applied.
    pub publications: Vec<Publication>,

    /// The new number of active children of each parent that the round's successes decrement.
    pub num_active_children: HashMap<JobId, usize>,

    /// The outcome of each event of the round, in the round's order.
    pub outcomes: Vec<RoundOutcome>,

    /// The number of bytes of job outputs and child payloads that the plan writes.
    pub(super) payload_size: u64,
}

impl Plan {
    /// Tests for conflicting writes before asking the storage adapter to measure the payload.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        requires forall|cost:u64, e:&EventPlan| account.requires((cost,e)),
        ensures
            (r.0 is JobConflict) == (exists|i:int,j:int| 0 <= i < self.updates.len()
                && 0 <= j < event.updates.len()
                && self.updates@[i].job_id == event.updates@[j].job_id),
            r.0 is PayloadBudgetExceeded ==> r.1 == self.payload_size,
            r.0 is Admitted ==> exists|cost: MeasuredPayload|
                account.ensures((self.payload_size, event),cost)
                    && cost.fits_spec() && cost.new_total() == r.1,
    ))]
    pub(super) fn admission(
        &self,
        event: &EventPlan,
        account: impl FnOnce(u64, &EventPlan) -> MeasuredPayload,
    ) -> (Admission, u64) {
        let mut i = 0;
        #[cfg_attr(verus_keep_ghost, verus_spec(
            invariant i <= event.updates.len(),
                forall|k:int,j:int| 0 <= k < i && 0 <= j < self.updates.len() ==>
                    event.updates@[k].job_id != self.updates@[j].job_id,
            decreases event.updates.len()-i,
        ))]
        while i < event.updates.len() {
            let id = event.updates[i].job_id;
            if contains_job(&self.updates, self.updates.len(), id) {
                return (Admission::JobConflict(id), self.payload_size);
            }
            i += 1;
        }
        let cost = account(self.payload_size, event);
        if cost.fits() {
            (Admission::Admitted, cost.total())
        } else {
            (Admission::PayloadBudgetExceeded, self.payload_size)
        }
    }

    /// Adds `event_plan`, the plan of the round's next event, to this plan, except for its numbers
    /// of active children: the overlay keeps them until the round's planning finishes.
    #[cfg_attr(verus_keep_ghost, verus_spec(
        requires sound(old(self).updates@, old(self).publications@), event_plan.safe(),

        ensures sound(final(self).updates@, final(self).publications@),
            final(self).updates@ == old(self).updates@ + event_plan.updates@,
            final(self).publications@ == old(self).publications@ + event_plan.publications@,))]
    pub(super) fn merge_payload(&mut self, mut event_plan: EventPlan, size: u64) {
        #[cfg(verus_keep_ghost)]
        proof! {
            joined(self.updates@, event_plan.updates@,
                self.publications@, event_plan.publications@);
        }
        self.payload_size = size;
        self.outcomes.push(RoundOutcome::Planned {
            outcome: event_plan.outcome,
            has_child_registration: event_plan.registration.is_some(),
        });
        self.updates.append(&mut event_plan.updates);
        self.publications.append(&mut event_plan.publications);
    }

    /// Defers the round's next event to a later round.
    #[cfg_attr(verus_keep_ghost, verus_spec(ensures final(self).updates@ == old(self).updates@,
            final(self).publications@ == old(self).publications@))]
    pub(super) fn defer(&mut self) {
        self.outcomes.push(RoundOutcome::Deferred);
    }
}

/// The outcome of an event in a round.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug)]
pub enum RoundOutcome {
    /// The round plans and answers the event with the carried outcome. If `has_child_registration`,
    /// the round also registers the children that the event carries.
    Planned {
        outcome: TreeEventOutcome,
        has_child_registration: bool,
    },

    /// The round defers the event to a later round.
    Deferred,
}

impl RoundOutcome {
    /// # Returns
    ///
    /// Whether the round registers the children that the event carries.
    #[must_use]
    pub const fn has_child_registration(&self) -> bool {
        match self {
            Self::Planned {
                has_child_registration,
                ..
            } => *has_child_registration,
            Self::Deferred => false,
        }
    }
}

/// External inputs to an event decision. These methods return tree data or payload metadata, never
/// updates or publications. The planner checks its state guards for any returned data.
///
/// # Type Parameters
///
/// * `ChildType` - The type of the child jobs that the planning input registers.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) trait PlanningInput<ChildType> {
    fn account(&self, current: u64, event: &EventPlan) -> MeasuredPayload;
    fn apply(&mut self, event: &EventPlan);
    fn into_counts(self) -> HashMap<JobId, usize>;
    fn root_id(&self) -> JobId;
    fn node(&self, job_id: JobId) -> Option<TreeNode>;
    fn nodes(&self) -> Vec<(JobId, TreeNode)>;
    fn child_usage(
        &self,
        job_id: JobId,
        children: &[ChildType],
    ) -> Result<ChildJobUsage, PlanningError>;
    fn failure_message(&self, job_id: JobId, message: &str) -> String;
    fn propagated_message(&self, job_id: JobId, message: &str) -> String;
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum PlanningError {
    JobConflict(JobId),
    NonRootCancelled(JobId),
    JobNotFound(JobId),
    UnexpectedParentState {
        job_id: JobId,
        parent_id: JobId,
        state: JobState,
    },
    ChildrenOverJobLimits {
        job_id: JobId,
        count: usize,
        size: u64,
    },
    BlockingJobWithoutActiveChild(JobId),
}

/// How an event's plan is applied to the plan of a round's earlier events.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Admission {
    /// The event's plan is merged into the round's plan.
    Admitted,

    /// Nothing is applied: the event's plan changes the carried job, which the round also changes.
    JobConflict(JobId),

    /// The event is deferred to a later round: its outputs and children would push the round's
    /// payload over [`MAX_ROUND_PAYLOAD`](crate::limits::MAX_ROUND_PAYLOAD).
    PayloadBudgetExceeded,
}

/// The plan of one event of a round.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug)]
pub(super) struct EventPlan {
    pub(super) updates: Vec<JobStateUpdate>,
    pub(super) publications: Vec<Publication>,
    pub(super) num_active_children: HashMap<JobId, usize>,
    pub(super) outcome: TreeEventOutcome,
    pub(super) registration: Option<ChildJobUsage>,
}

#[cfg(verus_keep_ghost)]
verus! {
pub(crate) open spec fn supported(publication: Publication, updates: Seq<JobStateUpdate>) -> bool {
    exists|i: int| 0 <= i < updates.len() && #[trigger] updates[i].job_id == publication.owner()
        && updates[i].to == publication.announced()
}

pub(crate) open spec fn sound(updates: Seq<JobStateUpdate>,
    publications: Seq<Publication>) -> bool {
    &&& forall|i: int| 0 <= i < updates.len() ==> updates[i].from.can_move_to(updates[i].to)
    &&& forall|i: int| 0 <= i < publications.len() ==> supported(publications[i], updates)
}

impl EventPlan {
    pub(super) closed spec fn safe(&self) -> bool { sound(self.updates@, self.publications@) }
}

proof fn joined(a: Seq<JobStateUpdate>, b: Seq<JobStateUpdate>,
    p: Seq<Publication>, q: Seq<Publication>)
    requires sound(a,p), sound(b,q),
    ensures sound(a+b,p+q),
{
    assert forall|i: int| 0 <= i < (p+q).len() implies supported(#[trigger] (p+q)[i], a+b) by {
        if i < p.len() {
            let j = choose|j:int| 0 <= j < a.len() && #[trigger] a[j].job_id == p[i].owner()
                && a[j].to == p[i].announced();
            assert((a+b)[j] == a[j]);
        } else {
            let j = choose|j:int| 0 <= j < b.len() && #[trigger] b[j].job_id == q[i-p.len()].owner()
                && b[j].to == q[i-p.len()].announced();
            assert((a+b)[j+a.len()] == b[j]);
        }
    }
}
}

#[verus_verify]
impl EventPlan {
    /// Plans `event` against `overlay`.
    ///
    /// # Type Parameters
    ///
    /// * `ChildType` - The type of the child jobs that the planning input registers.
    /// * `InputType` - The type of the planning input that the planner reads the tree from.
    ///
    /// # Returns
    ///
    /// The plan of `event` on success:
    ///
    /// * [`TreeEventOutcome::Untracked`] if the event's job is not in the tree.
    /// * [`TreeEventOutcome::Stale`] if the job's state does not accept the event (see
    ///   [`EventKind::ensure_accepts`]).
    /// * Otherwise, the event is applied:
    ///   * [`EventKind::Start`]: the root moves from [`JobState::Ready`] to [`JobState::Running`],
    ///     and its ready tasks are published.
    ///   * [`EventKind::RegularTasksDone`] without children: the job stores its outputs and leaves
    ///     [`JobState::Running`]:
    ///     * With a commit task, it moves to [`JobState::CommitReady`] with its commit task
    ///       published.
    ///     * Without one, it moves to [`JobState::Succeeded`], and its success climbs (see
    ///       [`Self::climb_after_success`]).
    ///   * [`EventKind::RegularTasksDone`] with children: the job stores its outputs, moves from
    ///     [`JobState::Running`] to [`JobState::BlockingOnChildren`] and registers its children.
    ///   * [`EventKind::CommitDone`]: the job moves from [`JobState::CommitReady`] to
    ///     [`JobState::Succeeded`], and its success climbs (see [`Self::climb_after_success`]).
    ///   * [`EventKind::CleanupDone`]: the job moves from [`JobState::CleanupReady`] to
    ///     [`JobState::Cancelled`].
    ///   * [`EventKind::TerminalFailure`]: the job fails from its lane's state with the failure's
    ///     message (see [`Self::fail_and_abort`]).
    ///   * [`EventKind::CancelRoot`]: the root's tree is cancelled (see [`Self::abort_from_root`]).
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`PlanningError::NonRootCancelled`] if the event is an [`EventKind::CancelRoot`] of a job
    ///   in the tree other than its root, whatever the job's state.
    /// * Forwards [`child_usage`]'s return values on failure.
    /// * Forwards [`Self::climb_after_success`]'s return values on failure.
    /// * Forwards [`Self::fail_and_abort`]'s return values on failure.
    #[verus_spec(r => ensures r matches Ok(plan) ==> plan.safe())]
    pub(super) fn of<ChildType, InputType: PlanningInput<ChildType>>(
        job_id: JobId,
        kind: &EventKind<ChildType>,
        overlay: &InputType,
    ) -> Result<Self, PlanningError> {
        let Some(node) = overlay.node(job_id) else {
            return Ok(Self::untracked());
        };
        if matches!(kind, EventKind::CancelRoot) && job_id.get() != overlay.root_id().get() {
            return Err(PlanningError::NonRootCancelled(job_id));
        }
        if let Err(error) = kind.ensure_accepts(node.state) {
            return Ok(Self::stale(error));
        }
        let event_plan = match kind {
            EventKind::Start { ready_task_indices } => {
                Self::start_root(job_id, ready_task_indices.clone())
            }
            EventKind::RegularTasksDone { outputs, children } if children.is_empty() => {
                let mut event_plan = Self::complete_regular_tasks(job_id, &node, outputs.clone());
                if node.completion_target() == JobState::Succeeded {
                    event_plan.climb_after_success(overlay, job_id)?;
                }
                event_plan
            }
            EventKind::RegularTasksDone { outputs, children } => {
                let children = overlay.child_usage(job_id, children)?;
                Self::register_children(job_id, outputs.clone(), children)
            }
            EventKind::CommitDone => {
                let mut event_plan = Self::complete_commit(job_id);
                event_plan.climb_after_success(overlay, job_id)?;
                event_plan
            }
            EventKind::CleanupDone => Self::complete_cleanup(job_id),
            EventKind::TerminalFailure { message, .. } => {
                Self::fail_and_abort(job_id, &node, message, overlay)?
            }
            EventKind::CancelRoot => Self::abort_from_root(job_id, &node, overlay),
        };
        Ok(event_plan)
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of the regular tasks of `job_id` being done: the job stores `outputs` and moves
    /// from [`JobState::Running`] to the completion target of `node` (see
    /// [`TreeNode::completion_target`]), with its commit task published if that is
    /// [`JobState::CommitReady`].
    #[verus_spec(r => ensures r.safe())]
    pub(super) fn complete_regular_tasks(
        job_id: JobId,
        node: &TreeNode,
        outputs: Vec<TaskOutput>,
    ) -> Self {
        let to = node.completion_target();
        let publications = if to == JobState::CommitReady {
            vec![Publication::Commit(job_id)]
        } else {
            Vec::new()
        };
        Self::applying_and_publishing(
            JobStateUpdate {
                outputs: Some(outputs),
                ..JobStateUpdate::new(job_id, JobState::Running, to)
            },
            publications,
        )
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of the regular tasks of `job_id` being done with `children` to register: the job
    /// stores `outputs` and moves from [`JobState::Running`] to [`JobState::BlockingOnChildren`].
    #[verus_spec(r => ensures r.safe())]
    pub(super) fn register_children(
        job_id: JobId,
        outputs: Vec<TaskOutput>,
        children: ChildJobUsage,
    ) -> Self {
        Self {
            registration: Some(children),
            ..Self::applying(JobStateUpdate {
                outputs: Some(outputs),
                ..JobStateUpdate::new(job_id, JobState::Running, JobState::BlockingOnChildren)
            })
        }
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of the commit task of `job_id` being done: [`JobState::CommitReady`] to
    /// [`JobState::Succeeded`].
    #[verus_spec(r => ensures r.safe())]
    pub(super) fn complete_commit(job_id: JobId) -> Self {
        Self::applying(JobStateUpdate::new(
            job_id,
            JobState::CommitReady,
            JobState::Succeeded,
        ))
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// Extends the event's writes without invalidating work justified by an earlier write.
    #[verus_spec(
        requires old(self).safe(), update.from.can_move_to(update.to),
        ensures final(self).safe(), final(self).updates@ == old(self).updates@.push(update),
            final(self).publications@ == old(self).publications@,
    )]
    fn push_update(&mut self, update: JobStateUpdate) {
        self.updates.push(update);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.updates@ =~= old(self).updates@ + seq![update]);
            assert(self.publications@ =~= old(self).publications@ + Seq::empty());
            joined(old(self).updates@, seq![update], old(self).publications@, Seq::empty());
        }
    }

    /// Adds work justified by the state change just appended for the job.
    #[verus_spec(
        requires old(self).safe(), old(self).updates.len() > 0,
            publication.owner() == old(self).updates@.last().job_id,
            publication.announced() == old(self).updates@.last().to,
        ensures final(self).safe(),
            final(self).publications@ == old(self).publications@.push(publication),
            final(self).updates@ == old(self).updates@,
    )]
    fn publish_change(&mut self, publication: Publication) {
        self.publications.push(publication);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(supported(publication, self.updates@)) by {
                let i = self.updates.len() - 1;
                assert(self.updates@[i] == self.updates@.last());
            }
        }
    }

    /// Factory function.
    ///
    /// The plan of starting the root `root_id`: [`JobState::Ready`] to [`JobState::Running`], with
    /// the tasks of `ready_task_indices` published.
    #[verus_spec(r => ensures r.safe())]
    fn start_root(root_id: JobId, ready_task_indices: Vec<TaskIndex>) -> Self {
        Self::applying_and_publishing(
            JobStateUpdate::new(root_id, JobState::Ready, JobState::Running),
            vec![Publication::Ready {
                job_id: root_id,
                task_indices: ready_task_indices,
            }],
        )
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of the cleanup task of `job_id` being done: [`JobState::CleanupReady`] to
    /// [`JobState::Cancelled`].
    #[verus_spec(r => ensures r.safe())]
    fn complete_cleanup(job_id: JobId) -> Self {
        Self::applying(JobStateUpdate::new(
            job_id,
            JobState::CleanupReady,
            JobState::Cancelled,
        ))
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of failing `job_id` alone from `from`: the job moves to [`JobState::Failed`] and
    /// stores `message`, cut to [`MAX_ERROR_MESSAGE_CHARS`] characters.
    #[verus_spec(r => requires from.can_move_to(JobState::Failed), ensures r.safe())]
    fn fail_job(job_id: JobId, from: JobState, stored_message: String) -> Self {
        Self::applying(JobStateUpdate {
            error_message: Some(stored_message),
            ..JobStateUpdate::new(job_id, from, JobState::Failed)
        })
    }

    /// Factory function.
    ///
    /// # Type Parameters
    ///
    /// * `ChildType` - The type of the child jobs that the planning input registers.
    /// * `InputType` - The type of the planning input that the planner reads the tree from.
    ///
    /// # Returns
    ///
    /// The plan of failing the tree's job `job_id`, whose node is `node`, with `message`, read
    /// against `overlay`, on success:
    ///
    /// * The job fails from the node's state (see [`Self::fail_job`]).
    /// * If the job has no parent that blocks on its children, nothing else changes. That is the
    ///   case if:
    ///   * The job is the root.
    ///   * A cancel or a failure has already deactivated its parent (see [`blocking_parent`]), as
    ///     it has for every non-root [`JobState::CleanupReady`] job.
    /// * Otherwise, every ancestor moves from [`JobState::BlockingOnChildren`] to
    ///   [`JobState::Failed`] with the message `descendant job {job_id} failed: {message}`, cut to
    ///   [`MAX_PROPAGATED_MESSAGE_CHARS`] characters.
    /// * Then, every other abortable job of the tree is deactivated (see
    ///   [`Self::deactivate_rest`]).
    ///
    /// No cleanup task of a failed job is published.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`PlanningError::JobNotFound`] if an ancestor above the job's parent is not in the tree.
    /// * [`PlanningError::UnexpectedParentState`] if an ancestor above the job's parent does not
    ///   block on its children.
    /// * Forwards [`blocking_parent`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verifier::exec_allows_no_decreases_clause)]
    #[verus_spec(r => requires node.state.can_move_to(JobState::Failed),
        ensures r matches Ok(plan) ==> plan.safe(),)]
    fn fail_and_abort<ChildType, InputType: PlanningInput<ChildType>>(
        job_id: JobId,
        node: &TreeNode,
        message: &str,
        overlay: &InputType,
    ) -> Result<Self, PlanningError> {
        let mut event_plan =
            Self::fail_job(job_id, node.state, overlay.failure_message(job_id, message));
        let Some(BlockingParent {
            id: mut ancestor_id,
            node: mut ancestor,
        }) = blocking_parent(overlay, job_id)?
        else {
            // The job is the root, or a cancel or a failure has already deactivated its tree, as it
            // has for every cleanup failure.
            return Ok(event_plan);
        };
        let propagated_message = overlay.propagated_message(job_id, message);
        // The climb ends only at the root: every ancestor of a job under a blocking parent blocks
        // on its children too, so an ancestor in any other state, or a missing one, is a broken
        // invariant.
        #[cfg_attr(verus_keep_ghost, verus_spec(invariant event_plan.safe()))]
        loop {
            event_plan.push_update(JobStateUpdate {
                error_message: Some(propagated_message.clone()),
                ..JobStateUpdate::new(ancestor_id, JobState::BlockingOnChildren, JobState::Failed)
            });
            let Some(parent_id) = ancestor.parent else {
                break;
            };
            let parent = overlay
                .node(parent_id)
                .ok_or(PlanningError::JobNotFound(parent_id))?;
            if parent.state != JobState::BlockingOnChildren {
                return Err(PlanningError::UnexpectedParentState {
                    job_id: ancestor_id,
                    parent_id,
                    state: parent.state,
                });
            }
            ancestor_id = parent_id;
            ancestor = parent;
        }
        event_plan.deactivate_rest(overlay);
        Ok(event_plan)
    }

    /// Factory function.
    ///
    /// # Type Parameters
    ///
    /// * `ChildType` - The type of the child jobs that the planning input registers.
    /// * `InputType` - The type of the planning input that the planner reads the tree from.
    ///
    /// # Returns
    ///
    /// The plan of aborting the tree from its root `root_id`, whose node is `root`, read against
    /// `overlay`:
    ///
    /// * The root is deactivated (see [`Self::deactivate`]).
    /// * Every other abortable job of the tree is deactivated too (see [`Self::deactivate_rest`]).
    #[verus_spec(r => requires !root.state.terminal(), !(root.state is CleanupReady),
        ensures r.safe(),
    )]
    fn abort_from_root<ChildType, InputType: PlanningInput<ChildType>>(
        root_id: JobId,
        root: &TreeNode,
        overlay: &InputType,
    ) -> Self {
        let mut event_plan = Self {
            outcome: TreeEventOutcome::Applied(root.abort_target()),
            updates: Vec::new(),
            publications: Vec::new(),
            num_active_children: HashMap::new(),
            registration: None,
        };
        event_plan.deactivate(root_id, root);
        event_plan.deactivate_rest(overlay);
        event_plan
    }

    /// Adds to this plan the deactivation (see [`Self::deactivate`]) of every abortable job of the
    /// tree (see [`TreeNode::is_abortable`]) that the plan does not change yet, in ascending ID
    /// order, reading the jobs from `overlay`.
    ///
    /// # Type Parameters
    ///
    /// * `ChildType` - The type of the child jobs that the planning input registers.
    /// * `InputType` - The type of the planning input that the planner reads the tree from.
    #[verus_spec(requires old(self).safe(), ensures final(self).safe())]
    fn deactivate_rest<ChildType, InputType: PlanningInput<ChildType>>(
        &mut self,
        overlay: &InputType,
    ) {
        // The walk meets each job once, so only the updates planned before it can name a job that
        // it meets.
        let num_changed_jobs = self.updates.len();
        let nodes = overlay.nodes();
        #[cfg_attr(verus_keep_ghost, verus_spec(invariant self.safe(),
            num_changed_jobs <= self.updates.len(),
        ))]
        for (job_id, node) in nodes {
            if node.is_abortable() && !contains_job(&self.updates, num_changed_jobs, job_id) {
                self.deactivate(job_id, &node);
            }
        }
    }

    /// Adds to this plan the move of `job_id`, whose node is `node`, from the node's state to its
    /// abort target (see [`TreeNode::abort_target`]), with its cleanup task published if that is
    /// [`JobState::CleanupReady`].
    #[verus_spec(requires old(self).safe(), !node.state.terminal(), !(node.state is CleanupReady),
        ensures final(self).safe(), final(self).updates.len() == old(self).updates.len() + 1,)]
    fn deactivate(&mut self, job_id: JobId, node: &TreeNode) {
        let to = node.abort_target();
        self.push_update(JobStateUpdate::new(job_id, node.state, to));
        if to == JobState::CleanupReady {
            self.publish_change(Publication::Cleanup(job_id));
        }
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of an event that its job's state does not accept: it writes nothing, and its event
    /// is answered with `error`.
    #[verus_spec(r => ensures r.safe())]
    fn stale(error: StaleStateError) -> Self {
        Self {
            updates: Vec::new(),
            publications: Vec::new(),
            num_active_children: HashMap::new(),
            outcome: TreeEventOutcome::Stale(error),
            registration: None,
        }
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The plan of an event whose job is not in the tree: it writes nothing, and its event is
    /// answered [`TreeEventOutcome::Untracked`].
    #[verus_spec(r => ensures r.safe())]
    fn untracked() -> Self {
        Self {
            updates: Vec::new(),
            publications: Vec::new(),
            num_active_children: HashMap::new(),
            outcome: TreeEventOutcome::Untracked,
            registration: None,
        }
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// A plan that writes `update` alone, publishes nothing, and whose event's job moves to the
    /// state that `update` moves it to.
    #[verus_spec(r => requires update.from.can_move_to(update.to), ensures r.safe())]
    fn applying(update: JobStateUpdate) -> Self {
        Self::applying_and_publishing(update, Vec::new())
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// A plan that writes `update` alone, then publishes `publications`, and whose event's job
    /// moves to the state that `update` moves it to.
    #[verus_spec(r =>
        requires update.from.can_move_to(update.to),
            forall|i:int| 0 <= i < publications.len() ==> publications@[i].owner() == update.job_id
                && publications@[i].announced() == update.to,
        ensures r.safe(),)]
    fn applying_and_publishing(update: JobStateUpdate, publications: Vec<Publication>) -> Self {
        Self {
            outcome: TreeEventOutcome::Applied(update.to),
            updates: vec![update],
            publications,
            num_active_children: HashMap::new(),
            registration: None,
        }
    }

    /// Plans how the success of the job `job_id` climbs up its ancestors, reading them from
    /// `overlay` and adding the changes to this plan.
    ///
    /// For each parent on the way up:
    ///
    /// 1. The parent's number of active children goes down by one.
    /// 2. If the parent still has active children, the climb stops.
    /// 3. Otherwise, the parent leaves [`JobState::BlockingOnChildren`]:
    ///    * With a commit task, it moves to [`JobState::CommitReady`] with the commit task
    ///      published, and the climb stops.
    ///    * Without one, it moves to [`JobState::Succeeded`], and the climb goes on to its parent.
    ///
    /// The climb also stops at the root, and at a parent that a cancel or a failure has already
    /// moved out of [`JobState::BlockingOnChildren`] (see [`blocking_parent`]).
    ///
    /// # Type Parameters
    ///
    /// * `ChildType` - The type of the child jobs that the planning input registers.
    /// * `InputType` - The type of the planning input that the planner reads the tree from.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`PlanningError::BlockingJobWithoutActiveChild`] if a parent that blocks on its children
    ///   counts no active child.
    /// * Forwards [`blocking_parent`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verifier::exec_allows_no_decreases_clause)]
    #[verus_spec(r => requires old(self).safe(), ensures final(self).safe())]
    fn climb_after_success<ChildType, InputType: PlanningInput<ChildType>>(
        &mut self,
        overlay: &InputType,
        job_id: JobId,
    ) -> Result<(), PlanningError> {
        let mut succeeded_job_id = job_id;
        #[cfg_attr(verus_keep_ghost, verus_spec(invariant self.safe()))]
        loop {
            let Some(BlockingParent {
                id: parent_id,
                node: parent,
            }) = blocking_parent(overlay, succeeded_job_id)?
            else {
                return Ok(());
            };
            let num_active_children = parent
                .num_active_children
                .checked_sub(1)
                .ok_or(PlanningError::BlockingJobWithoutActiveChild(parent_id))?;
            self.num_active_children
                .insert(parent_id, num_active_children);
            if num_active_children > 0 {
                return Ok(());
            }
            let to = parent.completion_target();
            self.push_update(JobStateUpdate::new(
                parent_id,
                JobState::BlockingOnChildren,
                to,
            ));
            if to == JobState::CommitReady {
                self.publish_change(Publication::Commit(parent_id));
                return Ok(());
            }
            succeeded_job_id = parent_id;
        }
    }
}

/// Builds a round over the actual input iterator. Tree reads, diagnostic rendering, and payload
/// measurements cannot add to the returned writes or publications.
///
/// # Type Parameters
///
/// * `'a` - The lifetime of the borrowed events of the round.
/// * `ChildType` - The type of the child jobs that the planning input registers.
/// * `InputType` - The type of the planning input that the planner reads the tree from.
#[cfg_attr(verus_keep_ghost, verifier::exec_allows_no_decreases_clause)]
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r matches Ok(plan) ==> sound(plan.updates@, plan.publications@),
))]
pub(super) fn build_round<'a, ChildType: 'a, InputType: PlanningInput<ChildType>>(
    mut input: InputType,
    mut events: impl Iterator<Item = (JobId, &'a EventKind<ChildType>)>,
) -> Result<Plan, PlanningError> {
    let mut plan = Plan {
        updates: Vec::new(),
        publications: Vec::new(),
        payload_size: 0,
        num_active_children: HashMap::new(),
        outcomes: Vec::new(),
    };
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant sound(plan.updates@, plan.publications@)))]
    loop {
        let Some((job_id, kind)) = events.next() else {
            plan.num_active_children = input.into_counts();
            return Ok(plan);
        };
        let event = EventPlan::of(job_id, kind, &input)?;
        let (admission, total) = plan.admission(&event, |current, e| input.account(current, e));
        match admission {
            Admission::Admitted => {
                input.apply(&event);
                plan.merge_payload(event, total);
            }
            Admission::PayloadBudgetExceeded => plan.defer(),
            Admission::JobConflict(id) => return Err(PlanningError::JobConflict(id)),
        }
    }
}

/// A parent that blocks on its children, as the overlay reads it.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
struct BlockingParent {
    id: JobId,
    node: TreeNode,
}

/// # Type Parameters
///
/// * `ChildType` - The type of the child jobs that the planning input registers.
/// * `InputType` - The type of the planning input that the planner reads the tree from.
///
/// # Returns
///
/// The parent of the tree's active job `job_id` that blocks on its children, on success:
///
/// * [`None`] if `job_id` has no such parent:
///   * `job_id` is the root.
///   * The parent is no longer in the tree, because it is terminal.
///   * A cancel or a failure has moved the parent to [`JobState::CleanupReady`],
///     [`JobState::Failed`] or [`JobState::Cancelled`].
/// * Otherwise, the parent's ID and node.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`PlanningError::JobNotFound`] if `job_id` is not in the tree.
/// * [`PlanningError::UnexpectedParentState`] if the parent is [`JobState::Ready`],
///   [`JobState::Running`], [`JobState::CommitReady`] or [`JobState::Succeeded`].
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
    r matches Ok(Some(parent)) ==> parent.node.state is BlockingOnChildren,
))]
fn blocking_parent<ChildType, InputType: PlanningInput<ChildType>>(
    overlay: &InputType,
    job_id: JobId,
) -> Result<Option<BlockingParent>, PlanningError> {
    let Some(parent_id) = overlay
        .node(job_id)
        .ok_or(PlanningError::JobNotFound(job_id))?
        .parent
    else {
        return Ok(None);
    };
    let Some(parent) = overlay.node(parent_id) else {
        return Ok(None);
    };
    match parent.state {
        JobState::BlockingOnChildren => Ok(Some(BlockingParent {
            id: parent_id,
            node: parent,
        })),
        JobState::CleanupReady | JobState::Failed | JobState::Cancelled => Ok(None),
        JobState::Ready | JobState::Running | JobState::CommitReady | JobState::Succeeded => {
            Err(PlanningError::UnexpectedParentState {
                job_id,
                parent_id,
                state: parent.state,
            })
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires n <= updates.len(),
    ensures result == exists|i:int| 0 <= i < n && updates@[i].job_id == id,
))]
const fn contains_job(updates: &[JobStateUpdate], n: usize, id: JobId) -> bool {
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant i <= n, n <= updates.len(),
            forall|j:int| 0 <= j < i ==> updates@[j].job_id != id,
        decreases n-i,
    ))]
    while i < n {
        let candidate = updates[i].job_id;
        #[cfg(verus_keep_ghost)]
        proof! { candidate.same_number_iff_equal(id); }
        if candidate.get() == id.get() {
            return true;
        }
        i += 1;
    }
    false
}
