//! Installation and startup order of recovered job trees.

use std::collections::HashMap;

use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

use crate::cache::tree::RecoveredTree;
use crate::cache::tree::TreeStructure;
#[cfg(verus_keep_ghost)]
use crate::cache::tree::parent_depth;
use crate::db::RecoveryRow;
use crate::state::job_cache::InstalledJobs;
use crate::state::job_cache::recovered;

/// A rebuilt structure with its job handles and event receivers.
///
/// # Type Parameters
///
/// * `Handles` - The newly built handles or the installed map.
/// * `Receivers` - The receivers paired with this tree's control block.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct TreeJobs<Handles, Receivers> {
    structure: TreeStructure,
    jobs: Handles,
    receivers: Receivers,
}

impl<Handles, Receivers> TreeJobs<Handles, Receivers> {
    /// # Returns
    ///
    /// A tuple containing:
    ///
    /// * The rebuilt tree structure.
    /// * Its job handles.
    /// * The receivers paired with its tree control block.
    #[cfg_attr(verus_keep_ghost, verus_spec(parts => ensures
        parts.0 == self.tree(), parts.1 == self.handles(), parts.2 == self.channels(),
    ))]
    pub(crate) fn into_parts(self) -> (TreeStructure, Handles, Receivers) {
        (self.structure, self.jobs, self.receivers)
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(id => ensures id == self.tree().root()))]
    pub(crate) const fn root_id(&self) -> JobId {
        self.structure.root_id()
    }
}

/// Rows and structure obtained from the same recovered tree. The job builder cannot receive one
/// root's rows with another root's depths.
///
/// # Type Parameters
///
/// * `Submission` - The decoded submission associated with a job row.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct JobsToBuild<Submission> {
    structure: TreeStructure,
    rows: Vec<RecoveryRow<Submission>>,
}

/// A missing rebuilt node or a failed job constructor, with the offending row's ID.
///
/// # Type Parameters
///
/// * `ErrorType` - The error returned by the constructor.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub enum Failure<ErrorType> {
    Missing(JobId),
    Build(JobId, ErrorType),
}

#[cfg(verus_keep_ghost)]
include!("startup_specs.rs");

/// Rebuilds the structure before releasing the job contexts from the same group.
///
/// # Type Parameters
///
/// * `Submission` - The decoded submission associated with a job row.
///
/// # Returns
///
/// The structure and contexts of the group, in job order.
#[cfg_attr(verus_keep_ghost, verus_spec(plan =>
    requires obeys_key_model::<JobId>(),
    ensures crate::cache::tree::built_from(plan.tree(), tree.tree_root(),
            crate::cache::tree::row_values(tree.entries())),
        plan.input() == contexts(tree),
        aligned(tree) ==> plan.tree().table().dom()
            == plan.input().map_values(|r: RecoveryRow<Submission>| r.identity()).to_set(),
))]
pub fn prepare_tree<Submission>(
    tree: RecoveredTree<RecoveryRow<Submission>>,
) -> JobsToBuild<Submission> {
    let structure = tree.rebuild_structure();
    let rows = tree.into_jobs();
    #[cfg(verus_keep_ghost)]
    proof! {
        if aligned(tree) {
            assert(crate::cache::tree::row_ids(crate::cache::tree::row_values(tree.entries()))
                =~= rows@.map_values(|r: RecoveryRow<Submission>| r.identity()));
        }
    }
    JobsToBuild { structure, rows }
}

/// Builds one handle per context at the depth in the rebuilt structure. A construction failure
/// returns no installable tree, even if earlier jobs were already built.
///
/// # Type Parameters
///
/// * `Submission` - The decoded submission in a loaded row.
/// * `Handle` - The job control block produced by recovery.
/// * `Receivers` - The receivers for the recovered tree's committer.
/// * `ErrorType` - The constructor's error.
/// * `BuildFuture` - The recovery of one job.
/// * `Build` - Builds a control block from its original row and recovered depth.
///
/// # Returns
///
/// The complete tree, ready for cache insertion, on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`Failure::Missing`] if a context's ID is absent from the rebuilt structure.
/// * [`Failure::Build`] if constructing that job fails.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires obeys_key_model::<JobId>(),
        buildable(plan.tree(), plan.input(), build),
    ensures result matches Err(Failure::Missing(id)) ==> !plan.tree().table().contains_key(id)
            && plan.input().map_values(|r:RecoveryRow<Submission>| r.identity()).contains(id),
        match result {
        Ok(group) => group.tree() == plan.tree() && group.channels() == receivers
            && group.handles()@.len() == plan.input().len()
            && built_prefix(plan.tree(), plan.input(), build, group.handles()@)
            && ids(group.handles()@)
                == plan.input().map_values(|r:RecoveryRow<Submission>| r.identity()),
        Err(error) => exists|prefix: Seq<(JobId,Handle)>|
            #[trigger] built_prefix(plan.tree(), plan.input(), build, prefix)
            && prefix.len() < plan.input().len()
            && failed_at(plan.tree(), plan.input()[prefix.len() as int], build, error),
    },
))]
pub async fn build_jobs<Submission, Handle, Receivers, ErrorType, BuildFuture, Build>(
    plan: JobsToBuild<Submission>,
    receivers: Receivers,
    build: Build,
) -> Result<TreeJobs<Vec<(JobId, Handle)>, Receivers>, Failure<ErrorType>>
where
    BuildFuture: Future<Output = Result<Handle, ErrorType>>,
    Build: Fn(RecoveryRow<Submission>, u32) -> BuildFuture, {
    let JobsToBuild { structure, rows } = plan;
    #[cfg(verus_keep_ghost)]
    proof! { assert(structure == plan.tree() && rows@ == plan.input()); }
    let mut jobs = Vec::with_capacity(rows.len());
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == rows@, jobs.len() == iter.pos, obeys_key_model::<JobId>(),
        built_prefix(structure, rows@, build, jobs@),
        structure == plan.tree(), rows@ == plan.input(), buildable(structure, rows@, build),
    ))]
    for row in rows {
        #[cfg(verus_keep_ghost)]
        proof! { assert(rows@[iter.pos] == row); }
        let id = row.id();
        let Some(depth) = structure.depth(id) else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(failed_at(structure, row, build, Failure::Missing(id)));
                let ids = plan.input().map_values(|r:RecoveryRow<Submission>| r.identity());
                assert(ids[iter.pos] == id);
                assert(ids.contains(id));
            }
            return Err(Failure::Missing(id));
        };
        let future = build(row, depth);
        let result = future.await;
        #[cfg(verus_keep_ghost)]
        proof! { assert(observed_job(structure, row, build, result)); }
        match result {
            Ok(job) => jobs.push((id, job)),
            Err(error) => {
                #[cfg(verus_keep_ghost)]
                proof! { assert(failed_at(structure, row, build, Failure::Build(id, error))); }
                return Err(Failure::Build(id, error));
            }
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(ids(jobs@) =~= plan.input().map_values(|r:RecoveryRow<Submission>| r.identity()));
    }
    Ok(TreeJobs {
        structure,
        jobs,
        receivers,
    })
}

/// Starts each committer only after every handle for its tree is cached.
///
/// # Type Parameters
///
/// * `Handle` - A shared job control block.
/// * `Receivers` - The receivers belonging to one tree.
/// * `Start` - Spawns a committer from its installed tree.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards [`recovered::install`]'s return values on failure.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires obeys_key_model::<JobId>(),
        forall|g:TreeJobs<InstalledJobs<Handle>, Receivers>| start.requires((g,)),
    ensures result.is_ok() == fresh_forest(old(global)@, trees@),
        result.is_ok() ==> final(global)@.dom() == old(global)@.dom().union(forest_ids(trees@)),
        match result {
        Ok(()) => exists|done: Seq<InstalledJobs<Handle>>| done.len() == trees.len()
            && #[trigger] started(old(global)@, final(global)@, trees@, done, start),
        Err(id) => exists|done: Seq<InstalledJobs<Handle>>, middle: Map<JobId, Handle>|
            #[trigger] started(old(global)@, middle, trees@, done, start)
            && done.len() < trees.len() && collision(middle, final(global)@,
                trees@[done.len() as int].handles()@, id),
    },
))]
pub fn install_forest<Handle: Clone, Receivers, Start>(
    global: &mut HashMap<JobId, Handle>,
    trees: Vec<TreeJobs<Vec<(JobId, Handle)>, Receivers>>,
    start: Start,
) -> Result<(), JobId>
where
    Start: Fn(TreeJobs<InstalledJobs<Handle>, Receivers>), {
    #[cfg(verus_keep_ghost)]
    proof_decl! { let ghost mut done = Seq::<InstalledJobs<Handle>>::empty(); }
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == trees@, done.len() == iter.pos,
        obeys_key_model::<JobId>(),
        forall|g:TreeJobs<InstalledJobs<Handle>, Receivers>| start.requires((g,)),
        started(old(global)@, global@, trees@, done, start),
    ))]
    for tree in trees {
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost middle = global@; }
        let jobs = match recovered::install(global, tree.jobs) {
            Ok(jobs) => jobs,
            Err(id) => {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(collision(middle, global@, tree.handles()@, id));
                    not_fresh(old(global)@, middle, global@, trees@, done, start, id);
                }
                return Err(id);
            }
        };
        start(TreeJobs {
            structure: tree.structure,
            jobs,
            receivers: tree.receivers,
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            add_started(old(global)@, middle, global@, trees@, done, jobs, start);
            done = done.push(jobs);
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! { whole_cache(old(global)@, global@, trees@, done, start); }
    Ok(())
}
