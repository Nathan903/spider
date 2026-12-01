//! Membership and state of the non-terminal jobs in a tree.

use std::collections::HashMap;

use spider_core::job::JobState;
use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

/// The structure of a tree: its root's ID, and its non-terminal jobs and their states.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug)]
pub struct TreeStructure {
    pub(super) root_id: JobId,
    pub(super) nodes: HashMap<JobId, TreeNode>,
}

#[cfg(verus_keep_ghost)]
verus! {
impl TreeStructure {
    pub closed spec fn table(&self) -> Map<JobId, TreeNode> { self.nodes@ }
    pub closed spec fn root(&self) -> JobId { self.root_id }
}
}

impl TreeStructure {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// The structure of a tree that holds only its root.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(requires obeys_key_model::<JobId>()))]
    pub fn new_root(root_id: JobId, root: TreeNode) -> Self {
        #[cfg(verus_keep_ghost)]
        ensures(|tree: Self| {
            equal(tree.root(), root_id)
                && equal(tree.table().dom(), Set::empty().insert(root_id))
                && equal(&tree.table().index(root_id), &root)
        });
        let mut nodes = HashMap::new();
        nodes.insert(root_id, root);
        Self { root_id, nodes }
    }

    /// # Returns
    ///
    /// The ID of the tree's root.
    #[must_use]
    pub const fn root_id(&self) -> JobId {
        self.root_id
    }

    /// # Returns
    ///
    /// The node of the tree's job `job_id`, or [`None`] if the job is not in the tree.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(node =>
        requires obeys_key_model::<JobId>(),
        ensures (node is Some) == self.table().contains_key(job_id),
            node is Some ==> *node->Some_0 == self.table()[job_id],
    ))]
    pub fn node(&self, job_id: JobId) -> Option<&TreeNode> {
        self.nodes.get(&job_id)
    }

    /// Sets the state of the tree's job `job_id` to `state`. A terminal state drops the job from
    /// the structure.
    ///
    /// # Panics
    ///
    /// Panics if `job_id` is not in the tree.
    #[cfg_attr(verus_keep_ghost, verus_spec(
        requires obeys_key_model::<JobId>(), old(self).table().contains_key(job_id),
        ensures final(self).root() == old(self).root(),
            final(self).table() == if state.terminal() {
                old(self).table().remove(job_id)
            } else {
                old(self).table().insert(job_id, TreeNode { state, ..old(self).table()[job_id] })
            },
    ))]
    pub fn apply_state(&mut self, job_id: JobId, state: JobState) {
        if state.is_terminal() {
            self.nodes
                .remove(&job_id)
                .expect("a job whose state is applied should be in the tree");
        } else {
            let node = self
                .nodes
                .get(&job_id)
                .expect("a job whose state is applied should be in the tree");
            self.nodes.insert(job_id, TreeNode { state, ..*node });
        }
    }

    /// # Returns
    ///
    /// Whether the tree has no job left.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures r == self.table().is_empty()))]
    pub fn is_quiescent(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// A non-terminal job of a tree, as the planner sees it.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug)]
pub struct TreeNode {
    pub state: JobState,
    pub parent: Option<JobId>,
    pub has_commit: bool,
    pub has_cleanup: bool,
    pub num_active_children: usize,
}

impl TreeNode {
    /// # Returns
    ///
    /// The state that the job moves to once its regular tasks and its children are done:
    /// [`JobState::CommitReady`] if the job has a commit task, otherwise [`JobState::Succeeded`].
    #[cfg_attr(verus_keep_ghost, verus_spec(to => ensures
        to == (if self.has_commit { JobState::CommitReady } else { JobState::Succeeded }),
        JobState::Running.can_move_to(to), JobState::BlockingOnChildren.can_move_to(to),
    ))]
    pub(super) const fn completion_target(&self) -> JobState {
        if self.has_commit {
            JobState::CommitReady
        } else {
            JobState::Succeeded
        }
    }

    /// # Returns
    ///
    /// Whether an abort of the tree deactivates the job in its walk over the jobs that it has not
    /// already planned to change (see `EventPlan::deactivate_rest`): whether it is
    /// [`JobState::Running`], [`JobState::BlockingOnChildren`] or [`JobState::CommitReady`].
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures
        result == (self.state is Running || self.state is BlockingOnChildren
            || self.state is CommitReady),
    ))]
    pub(super) const fn is_abortable(&self) -> bool {
        match self.state {
            JobState::Running | JobState::BlockingOnChildren | JobState::CommitReady => true,
            JobState::Ready
            | JobState::CleanupReady
            | JobState::Succeeded
            | JobState::Failed
            | JobState::Cancelled => false,
        }
    }

    /// # Returns
    ///
    /// The state that an abort moves the job to: [`JobState::Cancelled`] if the job is
    /// [`JobState::Ready`] or has no cleanup task, otherwise [`JobState::CleanupReady`]. A
    /// [`JobState::Ready`] job never moves to [`JobState::CleanupReady`]: none of its tasks ran,
    /// and the edge is not a valid job state transition.
    #[cfg_attr(verus_keep_ghost, verus_spec(to => ensures
        to == (if self.state is Ready || !self.has_cleanup {
            JobState::Cancelled
        } else { JobState::CleanupReady }),
        (!self.state.terminal() && !(self.state is CleanupReady)) ==> self.state.can_move_to(to),
    ))]
    pub(super) const fn abort_target(&self) -> JobState {
        if matches!(self.state, JobState::Ready) || !self.has_cleanup {
            JobState::Cancelled
        } else {
            JobState::CleanupReady
        }
    }
}
