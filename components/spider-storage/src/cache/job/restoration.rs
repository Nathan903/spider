//! Restores a job's identity and task graph from the validated recovery row.

use spider_core::job::JobState;
use spider_core::task::TerminationTaskDescriptor;
use spider_core::types::id::JobId;
use spider_core::types::id::ResourceGroupId;
use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::db::recovery::JobLineage;
use crate::db::recovery::RecoverableJobState;
use crate::db::recovery::RecoveryRow;

/// Immutable identity stored in a job control block.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct JobIdentity {
    pub(super) id: JobId,
    pub(super) owner_id: ResourceGroupId,
    pub(super) parent_id: Option<JobId>,
    pub(super) depth: u32,
}

/// Task graph data selected for a recovered job.
///
/// # Type Parameters
///
/// * `SubmissionType` - The decoded submission used to rebuild regular tasks.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum Tasks<SubmissionType> {
    Regular(SubmissionType),
    Finished {
        commit: Option<TerminationTaskDescriptor>,
        cleanup: Option<TerminationTaskDescriptor>,
        outputs: Vec<TaskOutput>,
    },
    Cleanup(TerminationTaskDescriptor),
}

/// Selects the graph constructor and the immutable identity for a validated database row.
///
/// # Type Parameters
///
/// * `SubmissionType` - The submission validated while reading the job row.
///
/// # Returns
///
/// A tuple containing:
///
/// * The immutable identity stored in the JCB.
/// * The cached job state.
/// * The data for rebuilding the task graph.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires row.phase() is BlockingOnChildren ==> commit_of.requires((&row.source(),)),
        matches!(row.phase(), RecoverableJobState::BlockingOnChildren { .. }
            | RecoverableJobState::CommitReady { .. }) ==> cleanup_of.requires((&row.source(),)),
    ensures r.0.id == row.identity(), r.0.owner_id == row.owner(), r.0.depth == depth,
        r.0.parent_id == match row.family() { Some(l) => Some(l.parent_id), None => None },
        r.1 == row.phase().tag(),
        match (row.phase(), r.2) {
            (RecoverableJobState::Ready | RecoverableJobState::Running, Tasks::Regular(s)) =>
                s == row.source(),
            (RecoverableJobState::BlockingOnChildren { outputs }, Tasks::Finished {
                commit: c, cleanup: k, outputs: values,
            }) => values == outputs && commit_of.ensures((&row.source(),), c)
                && cleanup_of.ensures((&row.source(),), k),
            (RecoverableJobState::CommitReady { commit_task, outputs }, Tasks::Finished {
                commit: c, cleanup: k, outputs: values,
            }) => values == outputs && c == Some(commit_task)
                && cleanup_of.ensures((&row.source(),), k),
            (RecoverableJobState::CleanupReady { cleanup_task }, Tasks::Cleanup(t)) =>
                t == cleanup_task,
            _ => false,
        },
))]
pub(super) fn restore<SubmissionType>(
    row: RecoveryRow<SubmissionType>,
    depth: u32,
    commit_of: impl FnOnce(&SubmissionType) -> Option<TerminationTaskDescriptor>,
    cleanup_of: impl FnOnce(&SubmissionType) -> Option<TerminationTaskDescriptor>,
) -> (JobIdentity, JobState, Tasks<SubmissionType>) {
    let (id, owner_id, recoverable, submission, lineage) = row.into_parts();
    let parent_id = lineage.map(JobLineage::parent);
    let identity = JobIdentity {
        id,
        owner_id,
        parent_id,
        depth,
    };
    let state = recoverable.job_state();
    let tasks = match recoverable {
        RecoverableJobState::Ready | RecoverableJobState::Running => Tasks::Regular(submission),
        RecoverableJobState::BlockingOnChildren { outputs } => Tasks::Finished {
            commit: commit_of(&submission),
            cleanup: cleanup_of(&submission),
            outputs,
        },
        RecoverableJobState::CommitReady {
            commit_task,
            outputs,
        } => Tasks::Finished {
            commit: Some(commit_task),
            cleanup: cleanup_of(&submission),
            outputs,
        },
        RecoverableJobState::CleanupReady { cleanup_task } => Tasks::Cleanup(cleanup_task),
    };
    (identity, state, tasks)
}

/// Restores regular tasks only for a ready or running job. Other recoverable jobs take their
/// termination descriptors and any stored outputs directly from the validated row.
///
/// # Type Parameters
///
/// * `SubmissionType` - The job submission.
/// * `GraphType` - The graph held by the JCB.
/// * `ErrorType` - The regular graph construction error.
/// * `BuildFuture` - The asynchronous regular graph build.
///
/// # Returns
///
/// The graph produced by the row's selected constructor on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards [`regular`]'s return values on failure.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires match tasks {
        Tasks::Regular(s) => regular.requires((s,)),
        Tasks::Finished { commit, cleanup, outputs } =>
            completed.requires((commit, cleanup, outputs)),
        Tasks::Cleanup(t) => cleanup_only.requires((t,)),
    },
    ensures match tasks {
        Tasks::Regular(s) => exists|f: BuildFuture| #[trigger] regular.ensures((s,),f)
            && f.awaited() && f@ == result,
        Tasks::Finished { commit, cleanup, outputs } => result matches Ok(g)
            && completed.ensures((commit,cleanup,outputs),g),
        Tasks::Cleanup(t) => result matches Ok(g) && cleanup_only.ensures((t,),g),
    },
))]
pub(super) async fn build<
    SubmissionType,
    GraphType,
    ErrorType,
    BuildFuture: Future<Output = Result<GraphType, ErrorType>>,
>(
    tasks: Tasks<SubmissionType>,
    regular: impl FnOnce(SubmissionType) -> BuildFuture,
    completed: impl FnOnce(
        Option<TerminationTaskDescriptor>,
        Option<TerminationTaskDescriptor>,
        Vec<TaskOutput>,
    ) -> GraphType,
    cleanup_only: impl FnOnce(TerminationTaskDescriptor) -> GraphType,
) -> Result<GraphType, ErrorType> {
    match tasks {
        Tasks::Regular(submission) => regular(submission).await,
        Tasks::Finished {
            commit,
            cleanup,
            outputs,
        } => Ok(completed(commit, cleanup, outputs)),
        Tasks::Cleanup(task) => Ok(cleanup_only(task)),
    }
}
