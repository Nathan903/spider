//! Selects the expired prefix of the job cache GC queue in one pass.

use std::collections::VecDeque;

use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct TerminatedJob<TimeType> {
    pub(super) job_id: JobId,
    pub(super) enqueued_at: TimeType,
}

#[cfg(verus_keep_ghost)]
verus! {
pub(super) open spec fn expired_prefix<TimeType, Age: Fn(&TimeType) -> u128>(
    entries: Seq<TerminatedJob<TimeType>>, ids: Seq<JobId>, retention_ns: u128, age_ns: Age,
) -> bool {
    &&& ids.len() <= entries.len()
    &&& forall|i: int| 0 <= i < ids.len() ==> {
        let entry = entries[i];
        &&& #[trigger] ids[i] == entry.job_id
        &&& exists|age: u128| age_ns.ensures((&entry.enqueued_at,), age) && age >= retention_ns
    }
}
}

/// Removes the longest expired prefix without skipping a younger job at the front.
///
/// # Type Parameters
///
/// * `TimeType` - The type of the enqueue timestamps stored in the queue.
///
/// # Returns
///
/// The IDs removed from `queue`, in enqueue order. Repeated IDs are preserved.
#[cfg_attr(verus_keep_ghost, verus_spec(ids =>
    requires
        forall|time: &TimeType| age_ns.requires((time,)),
        forall|id: JobId| on_expired.requires((id,)),
    ensures
        expired_prefix(old(queue)@, ids@, retention_ns, age_ns),
        final(queue)@ == old(queue)@.skip(ids.len() as int),
        final(queue)@.len() > 0 ==> exists|age: u128|
            age_ns.ensures((&final(queue)@[0].enqueued_at,), age) && age < retention_ns,
))]
pub(super) fn take_expired<TimeType>(
    queue: &mut VecDeque<TerminatedJob<TimeType>>,
    retention_ns: u128,
    age_ns: impl Fn(&TimeType) -> u128,
    on_expired: impl Fn(JobId),
) -> Vec<JobId> {
    let mut ids = Vec::new();
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            expired_prefix(old(queue)@, ids@, retention_ns, age_ns),
            queue@ == old(queue)@.skip(ids.len() as int),
            forall|time: &TimeType| age_ns.requires((time,)),
            forall|id: JobId| on_expired.requires((id,)),
        decreases queue.len(),
    ))]
    loop {
        let count = queue.len();
        if count == 0 || age_ns(&queue[0].enqueued_at) < retention_ns {
            return ids;
        }
        let entry = queue
            .pop_front()
            .expect("the expired front entry must be present");
        on_expired(entry.job_id);
        ids.push(entry.job_id);
        #[cfg(verus_keep_ghost)]
        proof! { assert(queue@ =~= old(queue)@.skip(ids.len() as int)); }
    }
}
