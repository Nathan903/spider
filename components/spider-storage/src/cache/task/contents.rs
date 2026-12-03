//! The task graph's stored handles and output slots.

use spider_core::task::TerminationTaskDescriptor;
use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Handles retained by a cached job throughout its regular, commit and cleanup phases.
///
/// # Type Parameters
///
/// * `RegularType` - A regular task control block.
/// * `OutputType` - A readable output slot.
/// * `TerminationType` - A commit or cleanup task control block.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct Contents<RegularType, OutputType, TerminationType> {
    pub(super) tasks: Vec<RegularType>,
    pub(super) outputs: Vec<OutputType>,
    pub(super) commit_task: Option<TerminationType>,
    pub(super) cleanup_task: Option<TerminationType>,
}

/// Rebuilds only the handles needed after the regular tasks complete. Every output slot starts
/// filled with the corresponding persisted payload.
///
/// # Type Parameters
///
/// * `RegularType` - The regular task control block type.
/// * `OutputType` - The output reader installed by `slot`.
/// * `TerminationType` - The termination task control block built by `termination`.
///
/// # Returns
///
/// A graph without regular tasks, with the supplied outputs and termination tasks.
#[cfg_attr(verus_keep_ghost, verus_spec(graph =>
    requires
        forall|i:int| 0 <= i < outputs.len() ==> slot.requires((Some(#[trigger] outputs@[i]),)),
        commit matches Some(task) ==> termination.requires((task,)),
        cleanup matches Some(task) ==> termination.requires((task,)),
    ensures
        graph.tasks.len() == 0, graph.outputs.len() == outputs.len(),
        forall|i:int| 0 <= i < outputs.len() ==>
            slot.ensures((Some(outputs@[i]),), #[trigger] graph.outputs@[i]),
        match (commit, graph.commit_task) {
            (Some(task), Some(tcb)) => termination.ensures((task,), tcb),
            (None, None) => true, _ => false,
        },
        match (cleanup, graph.cleanup_task) {
            (Some(task), Some(tcb)) => termination.ensures((task,), tcb),
            (None, None) => true, _ => false,
        },
))]
pub(super) fn finished<RegularType, OutputType, TerminationType>(
    commit: Option<TerminationTaskDescriptor>,
    cleanup: Option<TerminationTaskDescriptor>,
    outputs: Vec<TaskOutput>,
    slot: impl Fn(Option<TaskOutput>) -> OutputType,
    termination: impl Fn(TerminationTaskDescriptor) -> TerminationType,
) -> Contents<RegularType, OutputType, TerminationType> {
    let mut readers = Vec::with_capacity(outputs.len());
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == outputs@, readers.len() == iter.pos,
        forall|i:int| 0 <= i < iter.pos ==>
            slot.ensures((Some(outputs@[i]),), #[trigger] readers@[i]),
        forall|i:int| 0 <= i < outputs.len() ==> slot.requires((Some(#[trigger] outputs@[i]),)),
    ))]
    for value in outputs {
        readers.push(slot(Some(value)));
    }
    let commit_task = commit.map(&termination);
    let cleanup_task = cleanup.map(termination);
    Contents {
        tasks: Vec::new(),
        outputs: readers,
        commit_task,
        cleanup_task,
    }
}
