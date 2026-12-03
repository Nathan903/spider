//! The recovery of job trees at startup.

pub(super) mod groups;
pub(super) mod startup;
use spider_utils::shutdown::ShutdownHandle;

use crate::cache::error::CacheError;
use crate::cache::error::InternalError;
use crate::cache::job::SharedJobControlBlock;
use crate::cache::tree::EventReceivers;
use crate::cache::tree::RecoveredRow;
use crate::cache::tree::RecoveredTree;
use crate::cache::tree::TreeControlBlock;
use crate::db::InternalJobOrchestration;
use crate::db::RecoverableJobContext;
use crate::inbound_queue::InboundQueueSender;
use crate::state::StorageServerError;
use crate::state::job_cache::InstalledJobs;
use crate::task_instance_pool::TaskInstancePoolConnector;
use crate::test_hooks::TestHooks;

/// Reconstructed job handles awaiting installation in the session cache.
///
/// # Type Parameters
///
/// * `InboundQueueSenderType` - The inbound queue used by the recovered jobs.
/// * `TaskInstancePoolConnectorType` - Their task instance pool connector.
pub(super) type RecoveredJobTree<InboundQueueSenderType, TaskInstancePoolConnectorType> =
    startup::TreeJobs<
        Vec<(
            spider_core::types::id::JobId,
            SharedJobControlBlock<InboundQueueSenderType, TaskInstancePoolConnectorType>,
        )>,
        EventReceivers,
    >;

/// A recovered committer can only be started with successfully installed handles.
///
/// # Type Parameters
///
/// * `InboundQueueSenderType` - The inbound queue used by the recovered jobs.
/// * `TaskInstancePoolConnectorType` - Their task instance pool connector.
pub(super) type InstalledJobTree<InboundQueueSenderType, TaskInstancePoolConnectorType> =
    startup::TreeJobs<
        InstalledJobs<SharedJobControlBlock<InboundQueueSenderType, TaskInstancePoolConnectorType>>,
        EventReceivers,
    >;

/// Recovers every job tree that has a recoverable job from the database, with `hooks` as the test
/// hooks of their jobs:
///
/// 1. Loads every recoverable job.
/// 2. Groups the jobs into trees by their roots.
/// 3. Recovers each tree (see [`recover_tree`]).
///
/// The recovery is fail-fast: an error of any tree fails the whole recovery, and so the startup.
///
/// # Type Parameters
///
/// * `InboundQueueSenderType` - The inbound queue sender type.
/// * `DbConnectorType` - The database connector type.
/// * `TaskInstancePoolConnectorType` - The task instance pool connector type.
///
/// # Returns
///
/// The recovered trees, by ascending root ID, on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards [`InternalJobOrchestration::get_recoverable_jobs`]'s return values on failure.
/// * Forwards [`recover_tree`]'s return values on failure.
pub(super) async fn recover_trees<
    InboundQueueSenderType: InboundQueueSender,
    DbConnectorType: InternalJobOrchestration,
    TaskInstancePoolConnectorType: TaskInstancePoolConnector,
>(
    db: &DbConnectorType,
    shutdown_handle: &ShutdownHandle,
    inbound_queue_sender: &InboundQueueSenderType,
    task_instance_pool_connector: &TaskInstancePoolConnectorType,
    hooks: &TestHooks,
) -> Result<
    Vec<RecoveredJobTree<InboundQueueSenderType, TaskInstancePoolConnectorType>>,
    StorageServerError,
> {
    let contexts = db.get_recoverable_jobs().await?;
    let trees = RecoveredTree::group(contexts, |context| RecoveredRow::from(context));
    groups::in_order(trees, |tree| {
        recover_tree(
            tree,
            shutdown_handle,
            inbound_queue_sender,
            task_instance_pool_connector,
            hooks,
        )
    })
    .await
}

/// Recovers `tree`, whose rows carry the contexts of their loaded jobs:
///
/// 1. Rebuilds the tree's structure from its rows (see [`RecoveredTree::rebuild_structure`]).
/// 2. Recovers the control block of each loaded job, under the job's parent at its depth in the
///    structure (see [`TreeStructure::depth`](crate::cache::tree::TreeStructure::depth)), with its
///    job-level events going to a new control block of the tree.
///
/// # Type Parameters
///
/// * `InboundQueueSenderType` - The inbound queue sender type.
/// * `TaskInstancePoolConnectorType` - The task instance pool connector type.
///
/// # Returns
///
/// The recovered tree, with the control blocks of its jobs, on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`InternalError::JobNotFound`] if a loaded job is not in the tree's rebuilt structure.
/// * [`InternalError::JobRecoveryFailure`] if [`SharedJobControlBlock::recover`] fails to recover a
///   job's control block.
async fn recover_tree<
    InboundQueueSenderType: InboundQueueSender,
    TaskInstancePoolConnectorType: TaskInstancePoolConnector,
>(
    tree: RecoveredTree<RecoverableJobContext>,
    shutdown_handle: &ShutdownHandle,
    inbound_queue_sender: &InboundQueueSenderType,
    task_instance_pool_connector: &TaskInstancePoolConnectorType,
    hooks: &TestHooks,
) -> Result<
    RecoveredJobTree<InboundQueueSenderType, TaskInstancePoolConnectorType>,
    StorageServerError,
> {
    let root_id = tree.root_id();
    let plan = startup::prepare_tree(tree);
    let (tree_control_block, receivers) = TreeControlBlock::new(shutdown_handle.clone());
    startup::build_jobs(plan, receivers, |context, depth| {
        let tree_handle = tree_control_block.clone();
        async move {
            let (job_id, state, parent_id) = (
                context.id(),
                context.state().job_state(),
                context.lineage().map(|lineage| lineage.parent_id),
            );
            let jcb = SharedJobControlBlock::recover(
                context,
                depth,
                inbound_queue_sender.clone(),
                task_instance_pool_connector.clone(),
                hooks.clone(),
                tree_handle,
            )
            .await?;
            tracing::info!(job_id = ? job_id, job_state = ? state, parent_id = ? parent_id,
                depth, "Job recovered.");
            Ok(jcb)
        }
    })
    .await
    .map_err(|error| {
        CacheError::Internal(match error {
            startup::Failure::Missing(job_id) => InternalError::JobNotFound(job_id),
            startup::Failure::Build(job_id, source) => InternalError::JobRecoveryFailure {
                job_id,
                root_id,
                source: Box::new(source),
            },
        })
        .into()
    })
}
