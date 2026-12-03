//! Mutations of the job map while its caller holds the write lock.

use std::collections::HashMap;

use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

/// Inserts a job without replacing another handle to the same job.
///
/// # Type Parameters
///
/// * `JobType` - The type of the job handle stored in the cache.
///
/// # Errors
///
/// Returns an error if:
///
/// * The incoming key already has an entry.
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

#[cfg(verus_keep_ghost)]
verus! {
/// The old cache plus exactly the fresh prefix of the submitted batch, under the observed IDs.
pub(super) open spec fn inserted_prefix<JobType, Key: Fn(&JobType) -> JobId>(
    before: Map<JobId, JobType>, after: Map<JobId, JobType>, batch: Seq<JobType>,
    keys: Seq<JobId>, key: Key,
) -> bool {
    &&& keys.len() <= batch.len()
    &&& keys.no_duplicates()
    &&& before.submap_of(after)
    &&& after.dom() =~= before.dom().union(keys.to_set())
    &&& forall|i: int| 0 <= i < keys.len() ==> {
        let k = #[trigger] keys[i];
        &&& key.ensures((&batch[i],), k)
        &&& !before.contains_key(k)
        &&& after[k] == batch[i]
    }
}
}

/// Inserts up to the first duplicate without replacing any existing handle.
///
/// # Type Parameters
///
/// * `JobType` - The type of the job handle stored in the cache.
/// * `Key` - The type of the function that keys a job handle by its ID.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards [`insert_new`]'s return values on failure, which are the first duplicate ID. Earlier
///   jobs in the batch remain in the cache.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires obeys_key_model::<JobId>(), forall|job: &JobType| key.requires((job,)),
    ensures exists|keys: Seq<JobId>| {
        &&& #[trigger] inserted_prefix(old(jobs)@, final(jobs)@, batch@, keys, key)
        &&& match result {
            Ok(()) => keys.len() == batch.len(),
            Err(duplicate) => {
                &&& keys.len() < batch.len()
                &&& key.ensures((&batch@[keys.len() as int],), duplicate)
                &&& final(jobs)@.contains_key(duplicate)
            },
        }
    },
))]
pub(super) fn insert_many<JobType, Key: Fn(&JobType) -> JobId>(
    jobs: &mut HashMap<JobId, JobType>,
    batch: Vec<JobType>,
    key: Key,
) -> Result<(), JobId> {
    #[cfg(verus_keep_ghost)]
    proof_decl! { let ghost mut keys: Seq<JobId> = Seq::empty(); }
    #[cfg_attr(verus_keep_ghost, verus_spec(iter =>
        invariant
            obeys_key_model::<JobId>(),
            forall|job: &JobType| key.requires((job,)),
            iter.elements == batch@, keys.len() == iter.pos,
            inserted_prefix(old(jobs)@, jobs@, batch@, keys, key),
    ))]
    for job in batch {
        let id = key(&job);
        insert_new(jobs, id, job)?;
        #[cfg(verus_keep_ghost)]
        proof! {
            keys.lemma_push_to_set_commute(id);
            keys = keys.push(id);
            assert(inserted_prefix(old(jobs)@, jobs@, batch@, keys, key));
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! { assert(inserted_prefix(old(jobs)@, jobs@, batch@, keys, key)); }
    Ok(())
}

/// Removes only jobs named in the GC batch, including when it contains repeated IDs.
///
/// # Type Parameters
///
/// * `JobType` - The type of the job handle stored in the cache.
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
