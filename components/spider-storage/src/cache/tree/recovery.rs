//! The rows of job trees loaded at startup, and the rebuild of the trees' structures.

use crate::cache::tree::RecoveredRow;
use crate::cache::tree::RecoveredTree;
use crate::db::RecoverableJobContext;

impl From<&RecoverableJobContext> for RecoveredRow {
    fn from(context: &RecoverableJobContext) -> Self {
        super::rebuilt::project(context, |submission| {
            let graph = submission.task_graph();
            (
                graph.get_commit_task_descriptor().is_some(),
                graph.get_cleanup_task_descriptor().is_some(),
            )
        })
    }
}

impl<JobType> RecoveredTree<JobType> {
    /// Groups `jobs` into trees, each job with its row that `row_of` builds, by the root of each
    /// row's tree: the row's root, or the row's own ID if it has none. A tree's root row is absent
    /// if the root is terminal.
    ///
    /// # Type Parameters
    ///
    /// * `RowOfType` - The type of the closure that builds the row of each job.
    ///
    /// # Returns
    ///
    /// The trees, by ascending root ID, each with its rows by ascending ID.
    #[must_use]
    pub fn group<RowOfType: FnMut(&JobType) -> RecoveredRow>(
        jobs: Vec<JobType>,
        row_of: RowOfType,
    ) -> Vec<Self> {
        let mut rows = super::rebuilt::attach_rows(jobs, row_of);
        rows.sort_unstable_by_key(|(row, _)| row.id.get());
        // Group by root without disturbing the established order of rows within each tree.
        rows.sort_by_key(|(row, _)| row.tree_id().get());
        super::rebuilt::from_sorted(rows)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use spider_core::job::JobState;
    use spider_core::types::id::JobId;

    use crate::cache::tree::RecoveredRow;
    use crate::cache::tree::RecoveredTree;
    use crate::cache::tree::test_utils::ROOT_ROW;
    use crate::cache::tree::test_utils::lineage;
    use crate::cache::tree::test_utils::row;

    #[test]
    fn rows_are_grouped_by_the_root_of_their_tree_in_ascending_id_order() {
        let other_root = RecoveredRow {
            id: JobId::from(4),
            state: JobState::Running,
            ..ROOT_ROW
        };
        let row_of_a_terminal_root = RecoveredRow {
            lineage: Some(lineage(6, 5)),
            ..row(7, 6, JobState::CleanupReady)
        };
        let rows = [
            row(3, 2, JobState::Running),
            row_of_a_terminal_root,
            other_root,
            row(2, 1, JobState::BlockingOnChildren),
            ROOT_ROW,
        ];
        let job_ids: Vec<JobId> = rows.iter().map(|row| row.id).collect();
        let mut rows_by_job_id: HashMap<JobId, RecoveredRow> =
            rows.into_iter().map(|row| (row.id, row)).collect();
        let trees = RecoveredTree::group(job_ids, |job_id| {
            rows_by_job_id
                .remove(job_id)
                .expect("each job should have one row")
        });
        let groups: Vec<(JobId, Vec<JobId>, Vec<JobId>)> = trees
            .into_iter()
            .map(|tree| {
                let row_ids = tree.rows.iter().map(|(row, _)| row.id).collect();
                (tree.root_id(), row_ids, tree.into_jobs())
            })
            .collect();
        let job_ids =
            |ids: &[u64]| -> Vec<JobId> { ids.iter().copied().map(JobId::from).collect() };
        assert_eq!(
            groups,
            [
                (JobId::from(1), job_ids(&[1, 2, 3]), job_ids(&[1, 2, 3])),
                (JobId::from(4), job_ids(&[4]), job_ids(&[4])),
                (JobId::from(5), job_ids(&[7]), job_ids(&[7])),
            ]
        );
    }
}
