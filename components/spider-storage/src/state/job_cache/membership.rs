//! Mutations of the job map while its caller holds the write lock.

use std::collections::HashMap;

use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

/// Inserts a job without replacing another handle to the same job.
///
/// # Errors
///
/// Returns the incoming key if it already has an entry.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires obeys_key_model::<JobId>(),
    ensures
        result.is_ok() == !old(jobs)@.contains_key(key),
        match result {
            Ok(()) => final(jobs)@ == old(jobs)@.insert(key, job),
            Err(duplicate) => duplicate == key && final(jobs)@ == old(jobs)@,
        },
))]
pub(super) fn insert_new<JobType>(
    jobs: &mut HashMap<JobId, JobType>,
    key: JobId,
    job: JobType,
) -> Result<(), JobId> {
    if jobs.contains_key(&key) {
        return Err(key);
    }
    jobs.insert(key, job);
    Ok(())
}

/// Removes only jobs named in the GC batch, including when it contains repeated IDs.
///
/// # Returns
///
/// The number of entries removed from the cache.
#[cfg_attr(verus_keep_ghost, verus_spec(count =>
    requires obeys_key_model::<JobId>(),
    ensures final(jobs)@ == old(jobs)@.remove_keys(ids@.to_set()),
        count == old(jobs)@.dom().len() - final(jobs)@.dom().len(),
))]
pub(super) fn remove_batch<JobType>(jobs: &mut HashMap<JobId, JobType>, ids: &[JobId]) -> usize {
    let before = jobs.len();
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant obeys_key_model::<JobId>(), i <= ids.len(),
            before == old(jobs)@.dom().len(),
            jobs@.dom().len() <= before,
            jobs@ == old(jobs)@.remove_keys(ids@.take(i as int).to_set()),
        decreases ids.len() - i,
    ))]
    while i < ids.len() {
        jobs.remove(&ids[i]);
        #[cfg(verus_keep_ghost)]
        proof! {
            ids@.lemma_take_succ_push(i as int);
            ids@.take(i as int).lemma_push_to_set_commute(ids@[i as int]);
            assert(jobs@ =~= old(jobs)@.remove_keys(ids@.take(i + 1).to_set()));
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! { assert(ids@.take(i as int) =~= ids@); }
    before - jobs.len()
}
