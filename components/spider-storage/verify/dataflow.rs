verus! {

/// Identifies the last reporter from the values returned by the atomic decrements in modification
/// order. The caller must establish that all tasks reported and that no other operation changed
/// the counter.
proof fn last_reporter(previous: Seq<usize>, has_ready_tasks: Seq<bool>)
    requires
        previous.len() > 0,
        previous.len() == has_ready_tasks.len(),
        previous[0] == previous.len(),
        forall|i: int| 0 < i < previous.len() ==> #[trigger] previous[i] + 1 == previous[i - 1],
    ensures
        forall|i: int| 0 <= i < previous.len() ==> {
            let action = after_task_success(#[trigger] previous[i], has_ready_tasks[i]);
            &&& (action is CollectOutputs) == (i == previous.len() - 1 && !has_ready_tasks[i])
            &&& (action is ReadyTasksAfterCompletion)
                == (i == previous.len() - 1 && has_ready_tasks[i])
        },
{
    assert forall|i: int| 0 <= i < previous.len() implies
        #[trigger] previous[i] == previous.len() - i by {
        remaining_at(previous, i);
    }
}

/// Relates the observed counter value to the number of preceding decrements.
proof fn remaining_at(previous: Seq<usize>, i: int)
    requires
        0 <= i < previous.len(),
        previous[0] == previous.len(),
        forall|j: int| 0 < j < previous.len() ==> #[trigger] previous[j] + 1 == previous[j - 1],
    ensures previous[i] == previous.len() - i,
    decreases i,
{
    if i > 0 {
        remaining_at(previous, i - 1);
    }
}

}
