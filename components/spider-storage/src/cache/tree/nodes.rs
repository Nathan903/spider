//! Membership and state of the non-terminal jobs in a tree.

use std::collections::HashMap;
use std::collections::HashSet;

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
    pub(super) proof fn reveal_fields(&self)
        ensures self.table() == self.nodes@, self.root() == self.root_id,
    {}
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
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.root()))]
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

    /// Registers a batch without partially changing the tree when an ID is invalid.
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        requires obeys_key_model::<JobId>(),
        ensures final(self).root() == old(self).root(),
            r.is_ok() == (old(self).table().contains_key(parent_id)
                && fresh(old(self).table(), children@, children@.len() as int)),
            match r {
                Ok(()) => {
                    &&& installed(old(self).table(), final(self).table(), parent_id, children@)
                    &&& registered_under(old(self).table(), parent_id, children@) ==>
                        resident_children(final(self).table(), parent_id).len()
                            == final(self).table()[parent_id].num_active_children
                },
                Err(_) => final(self).table() == old(self).table(),
            },
    ))]
    pub(super) fn install_children(
        &mut self,
        parent_id: JobId,
        children: Vec<(JobId, TreeNode)>,
    ) -> Result<(), ChildInsertError> {
        let mut child_ids = HashSet::with_capacity(children.len());
        let mut i = 0;
        #[cfg_attr(verus_keep_ghost, verus_spec(
            invariant obeys_key_model::<JobId>(), self.table() == old(self).table(),
                self.root() == old(self).root(), i <= children.len(),
                fresh(old(self).table(), children@, i as int),
                forall|k: JobId| #![auto] child_ids@.contains(k) <==>
                    exists|j: int| #![auto] 0 <= j < i && children@[j].0 == k,
            decreases children.len() - i,
        ))]
        while i < children.len() {
            let child_id = children[i].0;
            if self.nodes.contains_key(&child_id) || !child_ids.insert(child_id) {
                return Err(ChildInsertError::Duplicate(child_id));
            }
            i += 1;
        }
        let Some(parent) = self.nodes.get(&parent_id) else {
            return Err(ChildInsertError::MissingParent);
        };
        self.nodes.insert(
            parent_id,
            TreeNode {
                num_active_children: children.len(),
                ..*parent
            },
        );
        #[cfg_attr(verus_keep_ghost, verus_spec(iter =>
            invariant obeys_key_model::<JobId>(), iter.elements == children@,
                self.root() == old(self).root(), old(self).table().contains_key(parent_id),
                fresh(old(self).table(), children@, children@.len() as int),
                self.table()[parent_id] == (TreeNode {
                    num_active_children: children.len(), ..old(self).table()[parent_id]
                }),
                forall|j: int| #![auto] 0 <= j < iter.pos
                    ==> self.table().contains_key(children@[j].0)
                    && self.table()[children@[j].0] == children@[j].1,
                forall|k: JobId| #![auto] self.table().contains_key(k)
                    == (old(self).table().contains_key(k)
                    || exists|j: int| #![auto] 0 <= j < iter.pos && children@[j].0 == k),
                forall|k: JobId| #![auto] k != parent_id && old(self).table().contains_key(k)
                    ==> self.table()[k] == old(self).table()[k],
        ))]
        for (id, node) in children {
            self.nodes.insert(id, node);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if registered_under(old(self).table(), parent_id, children@) {
                count_installed(old(self).table(), self.table(), parent_id, children@);
            }
        }
        Ok(())
    }

    /// # Returns
    ///
    /// Whether the resident parent's active-child count was set.
    #[cfg_attr(verus_keep_ghost, verus_spec(found =>
        requires obeys_key_model::<JobId>(),
        ensures found == old(self).table().contains_key(job_id),
            final(self).root() == old(self).root(),
            final(self).table() == if found { old(self).table().insert(job_id, TreeNode {
                num_active_children: count, ..old(self).table()[job_id]
            }) } else { old(self).table() },
    ))]
    pub(super) fn set_child_count(&mut self, job_id: JobId, count: usize) -> bool {
        let Some(node) = self.nodes.get(&job_id) else {
            return false;
        };
        self.nodes.insert(
            job_id,
            TreeNode {
                num_active_children: count,
                ..*node
            },
        );
        true
    }
}

/// A non-terminal job of a tree, as the planner sees it.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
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

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum ChildInsertError {
    Duplicate(JobId),
    MissingParent,
}

#[cfg(verus_keep_ghost)]
verus! {
pub(super) open spec fn resident_children(table: Map<JobId, TreeNode>,
    parent: JobId) -> Set<JobId> {
    table.dom().filter(|id: JobId| table[id].parent == Some(parent))
}

/// Registration adds all of the parent's resident children to a tree that had none for it yet.
pub(super) open spec fn registered_under(old: Map<JobId, TreeNode>, parent: JobId,
    children: Seq<(JobId, TreeNode)>) -> bool {
    &&& resident_children(old, parent).is_empty()
    &&& forall|i:int| 0 <= i < children.len() ==> children[i].1.parent == Some(parent)
}

proof fn count_installed(old: Map<JobId, TreeNode>, new: Map<JobId, TreeNode>,
    parent: JobId, children: Seq<(JobId, TreeNode)>)
    requires old.contains_key(parent), fresh(old,children,children.len() as int),
        installed(old,new,parent,children), registered_under(old,parent,children),
    ensures resident_children(new,parent).len() == children.len(),
{
    let ids = children.map_values(|c: (JobId, TreeNode)| c.0);
    assert forall|k: JobId| #![auto] resident_children(new,parent).contains(k)
        == ids.to_set().contains(k) by {
        if resident_children(new,parent).contains(k) && old.contains_key(k) {
            assert(k == parent || new[k] == old[k]);
            assert(old[k].parent == Some(parent));
            assert(resident_children(old,parent).contains(k));
        }
        if resident_children(new,parent).contains(k) {
            let j = choose|j:int| 0 <= j < children.len() && children[j].0 == k;
            assert(ids[j] == k);
        }
        if ids.to_set().contains(k) {
            let j = choose|j:int| 0 <= j < ids.len() && ids[j] == k;
            assert(new[k] == children[j].1);
        }
    }
    assert(resident_children(new,parent) =~= ids.to_set());
    assert(ids.no_duplicates());
    ids.unique_seq_to_set();
}

/// Every ID in the prefix is both new to the tree and unique within the batch.
pub(super) open spec fn fresh(old: Map<JobId, TreeNode>,
    children: Seq<(JobId, TreeNode)>, n: int) -> bool {
    &&& forall|i: int| #![auto] 0 <= i < n ==> !old.contains_key(children[i].0)
    &&& forall|i: int, j: int| #![auto] 0 <= i < j < n ==> children[i].0 != children[j].0
}

pub(super) open spec fn installed(old: Map<JobId, TreeNode>, new: Map<JobId, TreeNode>,
    parent: JobId, children: Seq<(JobId, TreeNode)>) -> bool {
    &&& new[parent] == TreeNode { num_active_children: children.len() as usize, ..old[parent] }
    &&& forall|j: int| #![auto] 0 <= j < children.len() ==> new.contains_key(children[j].0)
        && new[children[j].0] == children[j].1
    &&& forall|k: JobId| #![auto] new.contains_key(k) == (old.contains_key(k)
        || exists|j: int| #![auto] 0 <= j < children.len() && children[j].0 == k)
    &&& forall|k: JobId| #![auto] k != parent && old.contains_key(k) ==> new[k] == old[k]
}
}
