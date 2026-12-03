//! Restart witnesses on the production tree constructor, table and depth walk.

use vstd::prelude::*;
use vstd::std_specs::hash::obeys_key_model;

use crate::db::JobLineage;
use crate::job::JobState;
use crate::numeric::JobId;
use crate::rebuilt::*;

verus! {

/// Two blocked ancestors and a running grandchild recover with the exact counts and depths.
fn active_chain(root: JobId, child: JobId, grandchild: JobId)
    requires obeys_key_model::<JobId>(), root.number() < child.number() < grandchild.number(),
{
    let root_row = RecoveredRow { id: root, lineage: None, state: JobState::BlockingOnChildren,
        has_commit: true, has_cleanup: false };
    let child_row = RecoveredRow { id: child,
        lineage: Some(JobLineage { parent_id: root, root_id: root }),
        state: JobState::BlockingOnChildren, has_commit: false, has_cleanup: true };
    let leaf_row = RecoveredRow { id: grandchild,
        lineage: Some(JobLineage { parent_id: child, root_id: root }),
        state: JobState::Running, has_commit: false, has_cleanup: false };
    proof { root_row.expose(); child_row.expose(); leaf_row.expose(); }
    let pairs = vec![(root_row, ()), (child_row, ()), (leaf_row, ())];
    let tree = from_rows(root, &pairs);
    proof {
        let rows = row_values(pairs@);
        assert(row_ids(rows) =~= seq![root, child, grandchild]);
        assert(row_ids(rows).no_duplicates());
        assert(tree.table()[root].state == JobState::BlockingOnChildren);
        assert(tree.table()[root].has_commit);
        assert(tree.table()[child].state == JobState::BlockingOnChildren);
        assert(tree.table()[child].has_cleanup);
        assert(tree.table()[grandchild].state == JobState::Running);
        assert(active_children(tree.table(),root) =~= set![child]);
        assert(active_children(tree.table(),child) =~= set![grandchild]);
        assert(tree.table().contains_key(root));
        assert(tree.table()[root].num_active_children == 1);
        assert(tree.table().contains_key(child));
        assert(tree.table()[child].num_active_children == 1);
        depth_on_path(tree.table(), seq![root,child,grandchild]);
    }
    let depth = tree.depth(grandchild);
    assert(depth == Some(2u32));
}

/// A cleanup under a terminal, unloaded parent keeps its lineage but its stored depth is truncated.
fn cleanup_without_ancestors(root: JobId, parent: JobId, child: JobId)
    requires obeys_key_model::<JobId>(), root.number() < parent.number() < child.number(),
{
    let row = RecoveredRow { id: child,
        lineage: Some(JobLineage { parent_id: parent, root_id: root }),
        state: JobState::CleanupReady, has_commit: true, has_cleanup: true };
    proof { row.expose(); }
    let pairs = vec![(row, ())];
    let tree = from_rows(root, &pairs);
    proof {
        let rows = row_values(pairs@);
        assert(row_ids(rows) =~= seq![child]);
        assert(row_ids(rows).no_duplicates());
        assert(tree.table().dom() =~= set![child]);
        assert(!tree.table().contains_key(root) && !tree.table().contains_key(parent));
        assert(tree.table()[child].parent == Some(parent));
    }
    let depth = tree.depth(child);
    assert(depth == Some(1u32));
}

/// A well-typed blocked row need not form a live tree: recovery accepts the row with count zero.
fn blocked_without_children(root: JobId)
    requires obeys_key_model::<JobId>(),
{
    let row = RecoveredRow { id: root, lineage: None, state: JobState::BlockingOnChildren,
        has_commit: false, has_cleanup: false };
    proof { row.expose(); }
    let pairs = vec![(row, ())];
    let tree = from_rows(root, &pairs);
    proof {
        let rows = row_values(pairs@);
        assert(row_ids(rows) =~= seq![root]);
        assert(row_ids(rows).no_duplicates());
        assert(active_children(tree.table(),root) =~= Set::empty());
        assert(tree.table()[root].state == JobState::BlockingOnChildren);
        assert(tree.table().contains_key(root));
        assert(tree.table()[root].num_active_children == 0);
    }
}
}
