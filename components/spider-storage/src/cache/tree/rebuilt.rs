//! Reconstruction of cached nodes, parent links and active-child counts from loaded rows.

use std::collections::HashMap;

use spider_core::job::JobState;
use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

use crate::cache::tree::TreeNode;
use crate::cache::tree::TreeStructure;
use crate::db::JobLineage;
use crate::db::RecoveryRow;

/// A job row loaded at startup, as a tree's rebuild sees it.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct RecoveredRow {
    pub(super) id: JobId,
    pub(super) lineage: Option<JobLineage>,
    pub(super) state: JobState,
    pub(super) has_commit: bool,
    pub(super) has_cleanup: bool,
}

impl RecoveredRow {
    /// # Returns
    ///
    /// The ID of the tree, including when its root row is no longer present.
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.tree_root()))]
    pub(super) const fn tree_id(&self) -> JobId {
        match self.lineage {
            Some(lineage) => lineage.root_id,
            None => self.id,
        }
    }
}

/// The loaded rows of one job tree, each with its job.
///
/// # Type Parameters
///
/// * `JobType` - The type of the job of each row.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct RecoveredTree<JobType> {
    root_id: JobId,
    pub(super) rows: Vec<(RecoveredRow, JobType)>,
}

impl<JobType> RecoveredTree<JobType> {
    /// # Returns
    ///
    /// The ID of the tree's root.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.tree_root()))]
    pub const fn root_id(&self) -> JobId {
        self.root_id
    }

    /// # Returns
    ///
    /// The structure of the tree, rebuilt from its rows.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(tree =>
        requires obeys_key_model::<JobId>(),
        ensures built_from(tree, self.tree_root(), row_values(self.entries())),
    ))]
    pub fn rebuild_structure(&self) -> TreeStructure {
        from_rows(self.root_id, &self.rows)
    }

    /// # Returns
    ///
    /// The jobs of the tree's rows, in the order of the rows.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(jobs =>
        ensures jobs@ == self.entries().map_values(|p: (RecoveredRow, JobType)| p.1),
    ))]
    pub fn into_jobs(self) -> Vec<JobType> {
        let mut jobs = Vec::with_capacity(self.rows.len());
        #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
            iter.elements == self.entries(), jobs.len() == iter.pos,
            forall|j:int| 0 <= j < iter.pos ==> #[trigger] jobs@[j] == self.entries()[j].1,
        ))]
        for (_, job) in self.rows {
            jobs.push(job);
        }
        #[cfg(verus_keep_ghost)]
        proof! { assert(jobs@ =~= self.entries().map_values(|p: (RecoveredRow, JobType)| p.1)); }
        jobs
    }
}

impl TreeStructure {
    /// # Returns
    ///
    /// The depth in the loaded tree, or `None` for an absent job. The last link to an absent or
    /// non-decreasing parent contributes one, just as a link to a loaded root would.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(r =>
        requires obeys_key_model::<JobId>(),
            self.table().dom().len() <= u32::MAX || parent_depth(self.table(), job_id) <= u32::MAX,
        ensures r.is_some() == self.table().contains_key(job_id),
            r matches Some(d) ==> d == parent_depth(self.table(), job_id),
    ))]
    pub(crate) fn depth(&self, job_id: JobId) -> Option<u32> {
        #[cfg(verus_keep_ghost)]
        proof! {
            self.reveal_fields();
            depth_bound(self.table(), job_id);
        }
        let mut node = self.node(job_id)?;
        let mut node_id = job_id;
        let mut depth = 0;
        #[cfg_attr(verus_keep_ghost, verus_spec(
            invariant obeys_key_model::<JobId>(), self.table().contains_key(job_id),
                self.table().contains_key(node_id),
                *node == self.table()[node_id],
                depth as int + parent_depth(self.table(), node_id)
                    == parent_depth(self.table(), job_id),
                parent_depth(self.table(), job_id) <= u32::MAX,
            decreases node_id.number(),
        ))]
        loop {
            let Some(parent_id) = node.parent else {
                return Some(depth);
            };
            depth += 1;
            match self.node(parent_id) {
                Some(parent) if parent_id.get() < node_id.get() => {
                    node = parent;
                    node_id = parent_id;
                }
                _ => return Some(depth),
            }
        }
    }
}

/// Projects validated database fields without changing the job's identity or parentage.
///
/// # Type Parameters
///
/// * `SubmissionType` - The validated submission that supplies the termination-task flags.
///
/// # Returns
///
/// The tree-planning fields of the row.
#[cfg_attr(verus_keep_ghost, verus_spec(row =>
    requires flags.requires((&context.source(),)),
    ensures row.row_id() == context.identity(),
        row.tree_root() == match context.family() {
            Some(l) => l.root_id, None => context.identity()
        },
        row.base_node().state == context.phase().tag(),
        row.base_node().parent == match context.family() {
            Some(l) => Some(l.parent_id), None => None
        },
        flags.ensures((&context.source(),),
            (row.base_node().has_commit, row.base_node().has_cleanup)),
))]
pub(super) fn project<SubmissionType>(
    context: &RecoveryRow<SubmissionType>,
    flags: impl FnOnce(&SubmissionType) -> (bool, bool),
) -> RecoveredRow {
    let (has_commit, has_cleanup) = flags(context.submission());
    RecoveredRow {
        id: context.id(),
        state: context.state().job_state(),
        lineage: context.lineage(),
        has_commit,
        has_cleanup,
    }
}

/// Pairs each loaded job with the projection made from that job before the sort reorders them.
///
/// # Type Parameters
///
/// * `JobType` - The loaded job.
/// * `Project` - The projection of one job's tree-planning fields.
///
/// # Returns
///
/// Every job in input order, paired with its row.
#[cfg_attr(verus_keep_ghost, verus_spec(pairs =>
    requires forall|job: &JobType| #[trigger] project.requires((job,)),
    ensures pairs@.len() == jobs@.len(), forall|j: int| 0 <= j < jobs.len() ==> {
        let pair = #[trigger] pairs@[j];
        &&& pair.1 == jobs@[j]
        &&& project.ensures((&pair.1,), pair.0)
    },
))]
pub(super) fn attach_rows<JobType, Project: FnMut(&JobType) -> RecoveredRow>(
    jobs: Vec<JobType>,
    project: Project,
) -> Vec<(RecoveredRow, JobType)> {
    let mut row_of = project;
    let mut pairs: Vec<(RecoveredRow, JobType)> = Vec::with_capacity(jobs.len());
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == jobs@, pairs.len() == iter.pos,
        row_of == project,
        forall|job: &JobType| #[trigger] project.requires((job,)),
        forall|j: int| 0 <= j < iter.pos ==> {
            let pair = #[trigger] pairs@[j];
            &&& pair.1 == jobs@[j]
            &&& project.ensures((&pair.1,), pair.0)
        },
    ))]
    for job in jobs {
        let row = row_of(&job);
        #[cfg(verus_keep_ghost)]
        proof! { assert(project.ensures((&job,), row)); }
        pairs.push((row, job));
    }
    pairs
}

/// Coalesces consecutive rows with the same root without detaching a job from its row.
///
/// # Type Parameters
///
/// * `JobType` - The job paired with each sorted row.
///
/// # Returns
///
/// One tree per distinct root when the rows are ordered by root and then by row ID.
#[cfg_attr(verus_keep_ghost, verus_spec(trees =>
    ensures flattened(trees@) == rows@, homogeneous(trees@),
        ordered_rows(rows@) ==> ordered_trees(trees@),
))]
pub(super) fn from_sorted<JobType>(
    rows: Vec<(RecoveredRow, JobType)>,
) -> Vec<RecoveredTree<JobType>> {
    let mut done = Vec::new();
    let mut current: Option<RecoveredTree<JobType>> = None;
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == rows@,
        grouped_prefix(done@, current, rows@.take(iter.pos)),
        ordered_rows(rows@) ==> ordered_prefix(done@, current),
    ))]
    for pair in rows {
        let root_id = pair.0.tree_id();
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost old_done = done@; let ghost before = current; }
        #[cfg(verus_keep_ghost)]
        proof! { if let Some(t) = before { t.tree_root().same_number_iff_equal(root_id); } }
        current = Some(match current {
            Some(mut tree) if tree.root_id.get() == root_id.get() => {
                #[cfg(verus_keep_ghost)]
                proof! { tree.root_id.same_number_iff_equal(root_id); }
                tree.rows.push(pair);
                tree
            }
            other => {
                if let Some(tree) = other {
                    done.push(tree);
                }
                RecoveredTree {
                    root_id,
                    rows: vec![pair],
                }
            }
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            rows@.lemma_take_succ_push(iter.pos);
            if let Some(t) = before {
                if t.tree_root() == pair.0.tree_root() {
                    assert(done@ == old_done);
                    assert(current->Some_0.entries() == t.entries().push(pair));
                } else {
                    assert(done@ == old_done.push(t));
                    assert(current->Some_0.entries() =~= seq![pair]);
                }
            } else {
                assert(done@ == old_done);
                assert(current->Some_0.entries() =~= seq![pair]);
            }
            group_step(old_done, before, done@, current, rows@.take(iter.pos), pair);
        }
    }
    if let Some(tree) = current {
        #[cfg(verus_keep_ghost)]
        proof! { flatten_push(done@, tree); }
        done.push(tree);
    } else {
        #[cfg(verus_keep_ghost)]
        proof! { assert(flattened(done@) =~= Seq::empty()); }
    }
    done
}

/// # Type Parameters
///
/// * `JobType` - The job paired with each row at grouping.
///
/// # Returns
///
/// A node for each loaded ID. Each node counts its loaded children except those in cleanup.
#[must_use]
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires obeys_key_model::<JobId>(),
    ensures built_from(result, root_id, row_values(rows@)),
))]
pub(super) fn from_rows<JobType>(
    root_id: JobId,
    rows: &[(RecoveredRow, JobType)],
) -> TreeStructure {
    let mut nodes = HashMap::with_capacity(rows.len());
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant i <= rows.len(), obeys_key_model::<JobId>(),
        nodes@ == descriptions(row_values(rows@).take(i as int)),
        decreases rows.len() - i,
    ))]
    while i < rows.len() {
        let row = &rows[i].0;
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost before = nodes@; }
        let node = TreeNode {
            state: row.state,
            parent: row.lineage.map(JobLineage::parent),
            has_commit: row.has_commit,
            has_cleanup: row.has_cleanup,
            num_active_children: 0,
        };
        #[cfg(verus_keep_ghost)]
        proof! { assert(node == row.base_node()); }
        nodes.insert(row.id, node);
        #[cfg(verus_keep_ghost)]
        proof! {
            let all = row_values(rows@);
            all.lemma_take_succ_push(i as int);
            assert(all.take(i+1).drop_last() =~= all.take(i as int));
            assert(all.take(i+1).last() == *row);
            assert(nodes@ == before.insert(row.row_id(),row.base_node()));
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        let all = row_values(rows@);
        assert(all.take(i as int) =~= all);
        descriptions_are_zero(all);
    }
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant i <= rows.len(), obeys_key_model::<JobId>(),
        counted(nodes@, row_values(rows@), i as int),
        decreases rows.len() - i,
    ))]
    while i < rows.len() {
        let row = &rows[i].0;
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost before = nodes@; }
        if let (false, Some(lineage)) = (row.state == JobState::CleanupReady, row.lineage) {
            let parent_id = lineage.parent_id;
            if let Some(parent) = nodes.get(&parent_id) {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(before.contains_key(parent_id));
                    assert(parent.num_active_children ==
                        active_count(row_values(rows@), parent_id, i as int));
                    assert(parent.num_active_children <= i);
                }
                nodes.insert(
                    parent_id,
                    TreeNode {
                        num_active_children: parent.num_active_children + 1,
                        ..*parent
                    },
                );
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! { count_step(before, nodes@, row_values(rows@), i as int); }
        i += 1;
    }
    let tree = TreeStructure { root_id, nodes };
    #[cfg(verus_keep_ghost)]
    proof! {
        tree.reveal_fields();
        let all = row_values(rows@);
        recover_cardinality(tree.table(), all);
    }
    tree
}

#[cfg(verus_keep_ghost)]
include!("rebuilt_proofs.rs");
