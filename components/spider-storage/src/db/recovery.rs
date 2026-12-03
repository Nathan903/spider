//! Validates the persisted lineage and state data used to rebuild a live job.

#[path = "recovery/decoding.rs"]
mod decoding;

pub(super) use decoding::RowFailure;
pub(super) use decoding::decode;
pub(super) use decoding::decode_all;
use spider_core::job::JobState;
use spider_core::task::TerminationTaskDescriptor;
use spider_core::types::id::JobId;
use spider_core::types::id::ResourceGroupId;
use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The parent of a child job and the root of its tree.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JobLineage {
    pub parent_id: JobId,
    pub root_id: JobId,
}

impl JobLineage {
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.parent_id))]
    pub(crate) const fn parent(self) -> JobId {
        self.parent_id
    }
}

/// The state of a recoverable job, with the data that the state needs.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub enum RecoverableJobState {
    Ready,
    Running,
    BlockingOnChildren {
        outputs: Vec<TaskOutput>,
    },
    CommitReady {
        commit_task: TerminationTaskDescriptor,
        outputs: Vec<TaskOutput>,
    },
    CleanupReady {
        cleanup_task: TerminationTaskDescriptor,
    },
}

impl RecoverableJobState {
    /// # Returns
    ///
    /// The persisted job state.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.tag()))]
    pub const fn job_state(&self) -> JobState {
        match self {
            Self::Ready => JobState::Ready,
            Self::Running => JobState::Running,
            Self::BlockingOnChildren { .. } => JobState::BlockingOnChildren,
            Self::CommitReady { .. } => JobState::CommitReady,
            Self::CleanupReady { .. } => JobState::CleanupReady,
        }
    }
}

/// A validated row ready for insertion into a recovered tree.
///
/// # Type Parameters
///
/// * `SubmissionType` - The decoded submission that supplied the job's termination tasks.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct RecoveryRow<SubmissionType> {
    id: JobId,
    resource_group_id: ResourceGroupId,
    state: RecoverableJobState,
    submission: SubmissionType,
    lineage: Option<JobLineage>,
}

impl<SubmissionType> RecoveryRow<SubmissionType> {
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.identity()))]
    pub const fn id(&self) -> JobId {
        self.id
    }

    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures *r == self.phase()))]
    pub const fn state(&self) -> &RecoverableJobState {
        &self.state
    }

    /// # Returns
    ///
    /// A tuple containing:
    ///
    /// * The job ID.
    /// * The resource group ID.
    /// * The state with its required data.
    /// * The original submission.
    /// * Both lineage IDs for a child, or `None` for a root.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns
        (self.identity(), self.owner(), self.phase(), self.source(), self.family()),
    ))]
    pub fn into_parts(
        self,
    ) -> (
        JobId,
        ResourceGroupId,
        RecoverableJobState,
        SubmissionType,
        Option<JobLineage>,
    ) {
        (
            self.id,
            self.resource_group_id,
            self.state,
            self.submission,
            self.lineage,
        )
    }

    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures *r == self.source()))]
    pub(crate) const fn submission(&self) -> &SubmissionType {
        &self.submission
    }

    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.family()))]
    pub(crate) const fn lineage(&self) -> Option<JobLineage> {
        self.lineage
    }
}

/// A raw row selected from the job table representing a recoverable job.
#[cfg_attr(not(verus_keep_ghost), derive(sqlx::FromRow))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct RecoverableJobRowProjection {
    pub(super) id: JobId,
    pub(super) resource_group_id: ResourceGroupId,
    pub(super) state: JobState,
    pub(super) compressed_serialized_task_graph: Vec<u8>,
    pub(super) compressed_serialized_job_inputs: Vec<u8>,
    pub(super) serialized_job_outputs: Option<Vec<u8>>,
    pub(super) parent_id: Option<JobId>,
    pub(super) root_id: Option<JobId>,
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum LineageError {
    MissingRoot(JobId),
    MissingParent(JobId),
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum StateError {
    BlockedWithoutOutputs,
    CommitWithoutTask,
    CommitWithoutOutputs,
    CleanupWithoutTask,
    Terminal,
}

#[cfg(verus_keep_ghost)]
verus! {
impl<SubmissionType> RecoveryRow<SubmissionType> {
    pub closed spec fn identity(&self) -> JobId { self.id }
    pub closed spec fn owner(&self) -> ResourceGroupId { self.resource_group_id }
    pub closed spec fn phase(&self) -> RecoverableJobState { self.state }
    pub closed spec fn source(&self) -> SubmissionType { self.submission }
    pub closed spec fn family(&self) -> Option<JobLineage> { self.lineage }
}
impl RecoverableJobState {
    pub open spec fn tag(&self) -> JobState {
        match self {
            Self::Ready => JobState::Ready,
            Self::Running => JobState::Running,
            Self::BlockingOnChildren { .. } => JobState::BlockingOnChildren,
            Self::CommitReady { .. } => JobState::CommitReady,
            Self::CleanupReady { .. } => JobState::CleanupReady,
        }
    }
}
}

/// # Returns
///
/// The parameters for the recovery SELECT's `IN` predicate, including every nonterminal state once.
#[cfg_attr(verus_keep_ghost, verus_spec(states => ensures
    states@.no_duplicates(), forall|s: JobState| states@.contains(s) == !s.terminal(),
))]
pub(super) const fn recovery_states() -> [JobState; 5] {
    [
        JobState::Ready,
        JobState::Running,
        JobState::BlockingOnChildren,
        JobState::CommitReady,
        JobState::CleanupReady,
    ]
}

#[cfg(verus_keep_ghost)]
verus! {
pub(super) open spec fn bound<QueryType, Bind>(
    initial: QueryType, result: QueryType, states: Seq<JobState>, calls: Seq<QueryType>, bind: Bind,
) -> bool where Bind: Fn(QueryType, JobState) -> QueryType {
    &&& states.len() == 5 && states.no_duplicates()
    &&& forall|s: JobState| states.contains(s) == !s.terminal()
    &&& calls.len() == states.len() + 1 && calls[0] == initial && calls.last() == result
    &&& forall|i: int| 0 <= i < states.len() ==>
        bind.ensures((calls[i], #[trigger] states[i]), calls[i + 1])
}
}

/// Binds exactly the five distinct nonterminal states to the recovery query's `IN` list.
///
/// # Type Parameters
///
/// * `QueryType` - The SQL query that accumulates the state parameters.
///
/// # Returns
///
/// The query after binding the recovery states.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires forall|q: QueryType, state: JobState| !state.terminal() ==> bind.requires((q,state)),
    ensures exists|states:Seq<JobState>, calls:Seq<QueryType>|
        #[trigger] bound(query,r,states,calls,bind),
))]
pub(super) fn bind_recovery_states<QueryType>(
    query: QueryType,
    bind: impl Fn(QueryType, JobState) -> QueryType,
) -> QueryType {
    let states = recovery_states();
    let mut current = query;
    #[cfg(verus_keep_ghost)]
    proof_decl! { let ghost mut calls = seq![query]; }
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant
        i <= states.len(), states@.no_duplicates(),
        forall|s: JobState| states@.contains(s) == !s.terminal(),
        forall|q: QueryType, s: JobState| !s.terminal() ==> bind.requires((q,s)),
        calls.len() == i + 1 && calls[0] == query && calls.last() == current,
        forall|j:int| 0 <= j < i ==> bind.ensures((calls[j], #[trigger] states@[j]), calls[j+1]),
        decreases states.len() - i,
    ))]
    while i < states.len() {
        #[cfg(verus_keep_ghost)]
        proof! {assert(states@.contains(states@[i as int]));}
        current = bind(current, states[i]);
        #[cfg(verus_keep_ghost)]
        proof! {calls = calls.push(current);}
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {assert(bound(query,current,states@,calls,bind));}
    current
}

/// # Returns
///
/// Both lineage IDs for a child, or `None` for a root.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`LineageError::MissingRoot`] if only the parent ID is present.
/// * [`LineageError::MissingParent`] if only the root ID is present.
#[cfg_attr(verus_keep_ghost, verus_spec(r => ensures r == match (parent, root) {
    (None, None) => Ok(None),
    (Some(p), Some(t)) => Ok(Some(JobLineage { parent_id: p, root_id: t })),
    (Some(p), None) => Err(LineageError::MissingRoot(p)),
    (None, Some(t)) => Err(LineageError::MissingParent(t)),
}))]
pub(super) const fn lineage(
    parent: Option<JobId>,
    root: Option<JobId>,
) -> Result<Option<JobLineage>, LineageError> {
    match (parent, root) {
        (None, None) => Ok(None),
        (Some(parent_id), Some(root_id)) => Ok(Some(JobLineage { parent_id, root_id })),
        (Some(parent_id), None) => Err(LineageError::MissingRoot(parent_id)),
        (None, Some(root_id)) => Err(LineageError::MissingParent(root_id)),
    }
}

#[cfg(verus_keep_ghost)]
verus! {
pub(super) open spec fn admitted<SubmissionType, Descriptor>(
    id: JobId, owner: ResourceGroupId, state: JobState, submission: SubmissionType,
    outputs: Option<Vec<TaskOutput>>, lineage: Option<JobLineage>, descriptor: Descriptor,
    r: Result<RecoveryRow<SubmissionType>, StateError>,
) -> bool where Descriptor: FnOnce(&SubmissionType, bool) -> Option<TerminationTaskDescriptor>
{
    &&& (r matches Ok(row) ==> row.identity() == id && row.owner() == owner
        && row.source() == submission && row.family() == lineage && row.phase().tag() == state)
    &&& match state {
        JobState::Ready | JobState::Running => r.is_ok(),
        JobState::BlockingOnChildren => match (outputs, r) {
            (Some(payload), Ok(row)) => row.phase() == RecoverableJobState::BlockingOnChildren {
                outputs: payload },
            (None, Err(StateError::BlockedWithoutOutputs)) => true,
            _ => false,
        },
        JobState::CommitReady => exists|d: Option<TerminationTaskDescriptor>|
            #[trigger] descriptor.ensures((&submission, true), d) && match (d, outputs, r) {
                (None, _, Err(StateError::CommitWithoutTask)) => true,
                (Some(_), None, Err(StateError::CommitWithoutOutputs)) => true,
                (Some(task), Some(payload), Ok(row)) => row.phase()
                    == RecoverableJobState::CommitReady {
                    commit_task: task, outputs: payload },
                _ => false,
            },
        JobState::CleanupReady => exists|d: Option<TerminationTaskDescriptor>|
            #[trigger] descriptor.ensures((&submission, false), d) && match (d, r) {
                (None, Err(StateError::CleanupWithoutTask)) => true,
                (Some(task), Ok(row)) => row.phase() == RecoverableJobState::CleanupReady {
                    cleanup_task: task },
                _ => false,
            },
        _ => r == Err::<RecoveryRow<SubmissionType>, _>(StateError::Terminal),
    }
}
}

/// Binds a decoded submission to its stored state and rejects rows missing data for that state.
///
/// # Type Parameters
///
/// * `SubmissionType` - The decoded submission retained in the result.
///
/// # Returns
///
/// The original identifiers and submission with the state-specific payload on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`StateError::Terminal`] if the job is terminal.
/// * [`StateError::BlockedWithoutOutputs`] if a blocked job lacks outputs.
/// * [`StateError::CommitWithoutTask`] if a commit-ready job lacks a commit task.
/// * [`StateError::CommitWithoutOutputs`] if a commit-ready job lacks outputs.
/// * [`StateError::CleanupWithoutTask`] if a cleanup-ready job lacks a cleanup task.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires state is CommitReady ==> descriptor.requires((&submission, true)),
        state is CleanupReady ==> descriptor.requires((&submission, false)),
    ensures admitted(id, owner, state, submission, outputs, lineage, descriptor, r),

))]
pub(super) fn assemble<SubmissionType>(
    id: JobId,
    owner: ResourceGroupId,
    state: JobState,
    submission: SubmissionType,
    outputs: Option<Vec<TaskOutput>>,
    lineage: Option<JobLineage>,
    descriptor: impl FnOnce(&SubmissionType, bool) -> Option<TerminationTaskDescriptor>,
) -> Result<RecoveryRow<SubmissionType>, StateError> {
    let state = match state {
        JobState::Ready => RecoverableJobState::Ready,
        JobState::Running => RecoverableJobState::Running,
        JobState::BlockingOnChildren => RecoverableJobState::BlockingOnChildren {
            outputs: outputs.ok_or(StateError::BlockedWithoutOutputs)?,
        },
        JobState::CommitReady => RecoverableJobState::CommitReady {
            commit_task: descriptor(&submission, true).ok_or(StateError::CommitWithoutTask)?,
            outputs: outputs.ok_or(StateError::CommitWithoutOutputs)?,
        },
        JobState::CleanupReady => RecoverableJobState::CleanupReady {
            cleanup_task: descriptor(&submission, false).ok_or(StateError::CleanupWithoutTask)?,
        },
        JobState::Succeeded | JobState::Failed | JobState::Cancelled => {
            return Err(StateError::Terminal);
        }
    };
    Ok(RecoveryRow {
        id,
        resource_group_id: owner,
        state,
        submission,
        lineage,
    })
}
