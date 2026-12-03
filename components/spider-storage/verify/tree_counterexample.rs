//! A two-job witness to the unconditional child-count claim in C10.

use vstd::prelude::*;
use vstd::std_specs::hash::obeys_key_model;

use crate::job::JobState;
use crate::nodes::{TreeNode, TreeStructure, resident_children};
use crate::numeric::JobId;

verus! {
/// Applies the cancellation writes for a blocking root with cleanup and its only child without
/// cleanup. Both transitions are the production planner's abort targets.
fn cancel_last_child(root: JobId, child: JobId)
    requires obeys_key_model::<JobId>(), root != child,
{
    let parent = TreeNode {
        state: JobState::BlockingOnChildren,
        parent: None,
        num_active_children: 0,
        has_commit: false,
        has_cleanup: true,
    };
    let leaf = TreeNode {
        state: JobState::Running,
        parent: Some(root),
        num_active_children: 0,
        has_commit: false,
        has_cleanup: false,
    };
    let parent_target = parent.abort_target();
    let child_target = leaf.abort_target();
    let mut tree = TreeStructure::new_root(root, parent);
    let registered = tree.install_children(root, vec![(child, leaf)]);
    assert(registered.is_ok());
    assert(tree.table()[root].num_active_children == 1);
    tree.apply_state(child, child_target);
    tree.apply_state(root, parent_target);
    assert(tree.table()[root].state == JobState::CleanupReady);
    assert(tree.table()[root].num_active_children == 1);
    assert(resident_children(tree.table(), root) =~= Set::empty());
}
}
