//! Resolves the submitted graph's actual edges against the control blocks already built.

use std::collections::HashMap;
use std::sync::Arc;

use spider_core::task::Task;
use spider_core::task::TaskIndex;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Resolves a task's child handles from the control blocks already built.
///
/// # Type Parameters
///
/// * `BlockType` - The control block type stored for each task.
///
/// # Returns
///
/// The child handles in the declared edge order, or `None` if any child is absent.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        result.is_some() == (forall|i: int| 0 <= i < task.children().len() ==>
            handles@.contains_key(#[trigger] task.children()[i])),
        result matches Some(children) ==> {
            &&& children@.len() == task.children().len()
            &&& forall|i: int| 0 <= i < children@.len() ==>
                #[trigger] children@[i] == (task.children()[i], handles@[task.children()[i]])
        },
))]
pub(super) fn child_handles<BlockType>(
    task: &Task,
    handles: &HashMap<TaskIndex, Arc<BlockType>>,
) -> Option<Vec<(TaskIndex, Arc<BlockType>)>> {
    let indices = task.get_child_indices();
    let mut children = Vec::new();
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            indices@ == task.children(), i <= indices.len(), children.len() == i,
            forall|j: int| 0 <= j < i ==> handles@.contains_key(#[trigger] indices@[j]),
            forall|j: int| 0 <= j < i ==>
                #[trigger] children@[j] == (indices@[j], handles@[indices@[j]]),
        decreases indices.len() - i,
    ))]
    while i < indices.len() {
        let handle = handles.get(&indices[i])?;
        children.push((indices[i], Arc::clone(handle)));
        i += 1;
    }
    Some(children)
}
