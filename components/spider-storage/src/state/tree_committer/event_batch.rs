//! Selection of a bounded round from the committer's priority queues.

use std::collections::VecDeque;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::limits::MAX_EVENTS_PER_ROUND;

/// # Returns
///
/// Up to [`MAX_EVENTS_PER_ROUND`] events, prioritizing cancellations, then failures.
///
/// # Type Parameters
///
/// * `EventType` - The pending event held in each queue.
#[cfg_attr(verus_keep_ghost, verus_spec(batch =>
    ensures
        batch.len() <= MAX_EVENTS_PER_ROUND, batch.len() <= 256,
        batch.len() == MAX_EVENTS_PER_ROUND ||
            final(cancels).len() + final(failures).len() + final(regular).len() == 0,
        batch@ + final(cancels)@ + final(failures)@ + final(regular)@
            == old(cancels)@ + old(failures)@ + old(regular)@,
        final(cancels).len() > 0 ==> final(failures)@ == old(failures)@,
        final(cancels).len() + final(failures).len() > 0 ==> final(regular)@ == old(regular)@,
))]
pub(super) fn take_round<EventType>(
    cancels: &mut VecDeque<EventType>,
    failures: &mut VecDeque<EventType>,
    regular: &mut VecDeque<EventType>,
) -> Vec<EventType> {
    let mut batch = Vec::new();
    take_prefix(cancels, &mut batch, MAX_EVENTS_PER_ROUND);
    take_prefix(failures, &mut batch, MAX_EVENTS_PER_ROUND);
    take_prefix(regular, &mut batch, MAX_EVENTS_PER_ROUND);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(batch@ + cancels@ + failures@ + regular@
            =~= old(cancels)@ + old(failures)@ + old(regular)@);
    }
    batch
}

/// Moves the longest queued prefix that fits in the round.
///
/// # Type Parameters
///
/// * `EventType` - The pending event moved into the batch.
#[cfg_attr(verus_keep_ghost, verus_spec(
    requires old(batch).len() <= limit,
    ensures
        old(batch).len() <= final(batch).len() <= limit,
        old(batch).len() == limit ==> final(batch)@ == old(batch)@ && final(queue)@ == old(queue)@,
        final(batch).len() == limit || final(queue).len() == 0,
        final(batch)@ + final(queue)@ == old(batch)@ + old(queue)@,
))]
fn take_prefix<EventType>(
    queue: &mut VecDeque<EventType>,
    batch: &mut Vec<EventType>,
    limit: usize,
) {
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            old(batch).len() <= batch.len() <= limit,
            old(batch).len() == limit ==> batch@ == old(batch)@ && queue@ == old(queue)@,
            batch@ + queue@ == old(batch)@ + old(queue)@,
        decreases queue.len(),
    ))]
    while batch.len() < limit {
        let Some(event) = queue.pop_front() else {
            return;
        };
        batch.push(event);
        #[cfg(verus_keep_ghost)]
        proof! { assert(batch@ + queue@ =~= old(batch)@ + old(queue)@); }
    }
}
