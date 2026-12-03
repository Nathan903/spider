//! Task nodes and the parent/child edges used to schedule them.

#[cfg(not(verus_keep_ghost))]
use serde::Deserialize;
#[cfg(not(verus_keep_ghost))]
use serde::Serialize;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A unique identifier for a task within a task graph, assigned based on insertion order.
///
/// The task graph maintains tasks in topologically sorted order according to their insertion
/// sequence, ensuring that dependencies are always inserted before their dependents.
///
/// # Note
///
/// This type differs from [`crate::types::id::TaskId`]:
///
/// * [`TaskIndex`]: Local to a specific task graph instance, zero-based sequential identifier.
/// * [`crate::types::id::TaskId`]: Globally unique identifier for persisted tasks in storage.
pub type TaskIndex = usize;

/// A unique identifier for a data-flow dependency within a task graph, assigned based on insertion
/// order.
pub type DataflowDependencyIndex = usize;

/// The TDL context for a task, containing the package name and task function name.
#[cfg_attr(not(verus_keep_ghost), derive(Clone, Serialize, Deserialize))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub struct TdlContext {
    /// The TDL package containing the task function to execute.
    pub package: String,

    /// The TDL function name to execute within the package.
    pub task_func: String,
}

/// Timeout policy for a task.
#[cfg_attr(not(verus_keep_ghost), derive(Clone, Serialize, Deserialize))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub struct TimeoutPolicy {
    /// The soft timeout for the task, in milliseconds. If the task's execution exceeds this
    /// duration, Spider may create a new task instance to mitigate potential blocking or stalled
    /// executions.
    ///
    /// Default to 150,000ms (2.5 minutes).
    ///
    /// Must be between [`super::MIN_TIMEOUT_MS`] and [`super::MAX_TIMEOUT_MS`], inclusive.
    pub soft_timeout_ms: u64,

    /// The hard timeout for the task, in milliseconds. If the task's execution exceeds this
    /// duration, the task will be terminated and considered failed.
    ///
    /// Default to 300,000ms (5 minutes).
    ///
    /// Must be greater than or equal to [`super::MIN_TIMEOUT_MS`].
    ///
    /// Must be greater than `soft_timeout_ms`.
    ///
    /// Must be smaller than or equal to [`super::MAX_TIMEOUT_MS`].
    pub hard_timeout_ms: u64,
}

/// Execution policy for a task.
#[cfg_attr(not(verus_keep_ghost), derive(Clone, Serialize, Deserialize))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub struct ExecutionPolicy {
    /// The maximum number of retry attempts for a task in case of failure.
    ///
    /// Default to 0.
    pub max_num_retry: u32,

    /// The maximum number of concurrent task instances allowed for a task.
    ///
    /// Default to 1.
    pub max_num_instances: u32,

    /// The timeout policy for task execution.
    #[cfg_attr(not(verus_keep_ghost), serde(default))]
    pub timeout_policy: TimeoutPolicy,
}

/// A self-contained descriptor of a termination task that captures all information needed for a
/// termination task creation.
#[cfg_attr(not(verus_keep_ghost), derive(Clone, Serialize, Deserialize))]
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
pub struct TerminationTaskDescriptor {
    /// The TDL context containing the package name and task function name.
    pub tdl_context: TdlContext,

    /// The execution policy for the task.
    ///
    /// Defaults to `None` for using the default execution policy.
    #[cfg_attr(
        not(verus_keep_ghost),
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub execution_policy: Option<ExecutionPolicy>,
}

/// An in-memory representation of a task within a task graph.
///
/// This structure maintains:
///
/// * TDL context (including package name and task function name).
/// * Execution policy (e.g., retry and concurrency settings).
/// * Task inputs and outputs, represented as data-flow dependencies (positionally).
/// * Parent and child tasks which imply control-flow dependencies.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(verus_keep_ghost), derive(Clone))]
pub struct Task {
    idx: TaskIndex,
    tdl_context: TdlContext,
    execution_policy: ExecutionPolicy,
    parent_indices: Vec<TaskIndex>,
    child_indices: Vec<TaskIndex>,
    input_dep_indices: Vec<DataflowDependencyIndex>,
    output_dep_indices: Vec<DataflowDependencyIndex>,
}

impl Task {
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result == self.index()))]
    pub const fn get_index(&self) -> TaskIndex {
        self.idx
    }

    #[must_use]
    pub const fn get_num_parents(&self) -> usize {
        self.parent_indices.len()
    }

    #[must_use]
    pub const fn get_num_children(&self) -> usize {
        self.child_indices.len()
    }

    /// # Returns
    ///
    /// Whether this task has no parent tasks. A task with no parent tasks is considered an input
    /// task.
    #[must_use]
    pub const fn is_input_task(&self) -> bool {
        self.parent_indices.is_empty()
    }

    /// # Returns
    ///
    /// Whether this task has no child tasks. A task with no child tasks is considered an output
    /// task.
    #[must_use]
    pub const fn is_output_task(&self) -> bool {
        self.child_indices.is_empty()
    }

    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result@ == self.parents()))]
    pub const fn get_parent_indices(&self) -> &Vec<TaskIndex> {
        &self.parent_indices
    }

    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result@ == self.children()))]
    pub const fn get_child_indices(&self) -> &Vec<TaskIndex> {
        &self.child_indices
    }

    #[must_use]
    pub const fn get_input_dep_indices(&self) -> &Vec<DataflowDependencyIndex> {
        &self.input_dep_indices
    }

    #[must_use]
    pub const fn get_output_dep_indices(&self) -> &Vec<DataflowDependencyIndex> {
        &self.output_dep_indices
    }

    #[must_use]
    pub const fn get_tdl_context(&self) -> &TdlContext {
        &self.tdl_context
    }

    #[must_use]
    pub const fn get_execution_policy(&self) -> &ExecutionPolicy {
        &self.execution_policy
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(task => ensures
    task.index() == idx, task.parents() == parent_indices@, task.children().len() == 0,
))]
pub(super) const fn new_task(
    idx: TaskIndex,
    tdl_context: TdlContext,
    execution_policy: ExecutionPolicy,
    input_dep_indices: Vec<DataflowDependencyIndex>,
    output_dep_indices: Vec<DataflowDependencyIndex>,
    parent_indices: Vec<TaskIndex>,
) -> Task {
    Task {
        idx,
        tdl_context,
        execution_policy,
        parent_indices,
        child_indices: Vec::new(),
        input_dep_indices,
        output_dep_indices,
    }
}

#[cfg(verus_keep_ghost)]
verus! {
impl Task {
    pub closed spec fn index(&self) -> usize { self.idx }
    pub closed spec fn parents(&self) -> Seq<usize> { self.parent_indices@ }
    pub closed spec fn children(&self) -> Seq<usize> { self.child_indices@ }

    closed spec fn with_child(self, index: usize, after: Task) -> bool {
        &&& after.idx == self.idx
        &&& after.parents() == self.parents()
        &&& after.children() == self.children().push(index)
        &&& after.tdl_context == self.tdl_context
        &&& after.execution_policy == self.execution_policy
        &&& after.input_dep_indices == self.input_dep_indices
        &&& after.output_dep_indices == self.output_dep_indices
    }
}

pub(super) open spec fn indexed(node: Task, i: int, len: nat) -> bool {
    &&& node.index() == i
    &&& node.parents().no_duplicates()
    &&& node.children().no_duplicates()
    &&& forall|parent: usize| node.parents().contains(parent) ==> parent < i
    &&& forall|child: usize| node.children().contains(child) ==> i < child < len
}

/// Each edge occurs once in both directions and points from an earlier task to a later task.
pub(super) open spec fn consistent(tasks: Seq<Task>) -> bool {
    &&& forall|i: int| 0 <= i < tasks.len() ==> indexed(#[trigger] tasks[i], i, tasks.len())
    &&& forall|p: usize, c: usize| p < c < tasks.len() ==>
        (#[trigger] tasks[p as int].children().contains(c))
            == (#[trigger] tasks[c as int].parents().contains(p))
}

pub(super) closed spec fn linked(
    before: Seq<Task>, after: Seq<Task>, parents: Seq<usize>, id: usize,
) -> bool {
    &&& after.len() == before.len()
    &&& forall|i: int| 0 <= i < before.len() ==> {
        if parents.contains(i as usize) {
            before[i].with_child(id, #[trigger] after[i])
        } else { before[i] == after[i] }
    }
}

proof fn append_preserves_edges(before: Seq<Task>, updated: Seq<Task>, task: Task)
    requires
        consistent(before), task.index() == before.len(), task.children().len() == 0,
        task.parents().no_duplicates(),
        forall|p: usize| task.parents().contains(p) ==> p < before.len(),
        linked(before, updated, task.parents(), task.index()),
    ensures consistent(updated.push(task)),
{
    let result = updated.push(task);
    assert forall|i: int| 0 <= i < result.len() implies
        indexed(#[trigger] result[i], i, result.len()) by {
        if i < before.len() {
            let old_node = before[i];
            assert(indexed(old_node, i, before.len()));
            if task.parents().contains(i as usize) {
                assert(old_node.with_child(task.index(), updated[i]));
                let children = old_node.children();
                assert(!children.contains(task.index()));
                assert(children.push(task.index()).no_duplicates());
                assert forall|c: usize| result[i].children().contains(c) implies
                    i < c < result.len() by {
                    vstd::seq_lib::lemma_seq_contains_after_push(children, task.index(), c);
                }
            }
        }
    }
    assert forall|p: usize, c: usize| p < c < result.len() implies
        (#[trigger] result[p as int].children().contains(c)) ==
        (#[trigger] result[c as int].parents().contains(p)) by {
        let i = p as int;
        let j = c as int;
        assert(indexed(before[i], i, before.len()));
        assert(result[i] == updated[i]);
        if task.parents().contains(p) {
            vstd::seq_lib::lemma_seq_contains_after_push(before[i].children(), task.index(), c);
        }
        if j < before.len() { assert(result[j].parents() == before[j].parents()); }
    }
}

}

/// Inserts both ends of the control-flow edges after input validation has produced the distinct
/// parent indices. These are the same child lists that storage uses to wire its control blocks.
///
/// # Panics
///
/// Panics if a validated parent index is outside the graph.
#[cfg_attr(verus_keep_ghost, verus_spec(
    requires
        consistent(old(tasks)@), task.index() == old(tasks)@.len(), task.children().len() == 0,
        task.parents().no_duplicates(),
        forall|id: usize| task.parents().contains(id) ==> id < old(tasks)@.len(),
    ensures
        consistent(final(tasks)@), final(tasks)@.len() == old(tasks)@.len() + 1,
        final(tasks)@.last() == task,
        linked(old(tasks)@, final(tasks)@.drop_last(), task.parents(), task.index()),
))]
pub(super) fn append_task(tasks: &mut Vec<Task>, task: Task) {
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            i <= task.parents().len(), task.index() == old(tasks)@.len(),
            task.parents().no_duplicates(),
            forall|id: usize| task.parents().contains(id) ==> id < old(tasks)@.len(),
            linked(old(tasks)@, tasks@, task.parents().take(i as int), task.index()),
        decreases task.parents().len() - i,
    ))]
    while i < task.parent_indices.len() {
        let parent = task.parent_indices[i];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(task.parents().contains(parent));
            assert(!task.parents().take(i as int).contains(parent));
            task.parents().lemma_take_succ_push(i as int);
        }
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost before = tasks@; }
        let node = &mut tasks[parent];
        node.child_indices.push(task.idx);
        #[cfg(verus_keep_ghost)]
        proof! {
            let prefix = task.parents().take(i as int);
            assert forall|k: int| 0 <= k < before.len() implies {
                if task.parents().take(i + 1).contains(k as usize) {
                    old(tasks)@[k].with_child(task.idx, #[trigger] tasks@[k])
                } else { old(tasks)@[k] == tasks@[k] }
            } by {
                vstd::seq_lib::lemma_seq_contains_after_push(prefix, parent, k as usize);
                assert(k == parent || tasks@[k] == before[k]);
            }
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! { assert(task.parents().take(i as int) =~= task.parents()); }
    #[cfg(verus_keep_ghost)]
    proof! { append_preserves_edges(old(tasks)@, tasks@, task); }
    tasks.push(task);
}
