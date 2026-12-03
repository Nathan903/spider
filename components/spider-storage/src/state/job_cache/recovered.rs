//! Job handles installed in the session cache for one recovered committer.

use std::collections::HashMap;

use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

use super::membership;

/// The original handles of a tree whose cache insertions all succeeded.
///
/// # Type Parameters
///
/// * `HandleType` - The shared control block of one recovered job.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct InstalledJobs<HandleType> {
    map: HashMap<JobId, HandleType>,
}

impl<HandleType> InstalledJobs<HandleType> {
    #[cfg_attr(verus_keep_ghost, verus_spec(map => ensures map@ == self.residents()))]
    pub(crate) fn into_map(self) -> HashMap<JobId, HandleType> {
        self.map
    }
}

#[cfg(verus_keep_ghost)]
verus! {
impl<HandleType> InstalledJobs<HandleType> {
    pub closed spec fn residents(self) -> Map<JobId, HandleType> { self.map@ }
}

/// The tree owns the original handles. The cache owns their clones under the same keys.
pub open spec fn installed<H: Clone>(
    before: Map<JobId, H>, global: Map<JobId, H>, tree: Map<JobId, H>,
    batch: Seq<(JobId, H)>, n: int,
) -> bool {
    let keys = batch.take(n).map_values(|p: (JobId,H)| p.0);
    &&& 0 <= n <= batch.len()
    &&& keys.no_duplicates()
    &&& tree.dom() =~= keys.to_set()
    &&& before.dom().disjoint(tree.dom())
    &&& global.dom() =~= before.dom().union(tree.dom())
    &&& before.submap_of(global)
    &&& forall|i: int| 0 <= i < n ==> {
        let p = #[trigger] batch[i];
        &&& tree.contains_key(p.0) && tree[p.0] == p.1
        &&& global.contains_key(p.0) && vstd::pervasive::cloned(p.1, global[p.0])
    }

}
}

/// Installs a tree under one cache write lock. A duplicate leaves the earlier insertions intact,
/// but no committer can start from a partially installed tree.
///
/// # Type Parameters
///
/// * `HandleType` - The shared control block cloned into the cache.
///
/// # Returns
///
/// The committer's map of the same jobs on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards [`membership::insert_new`]'s return values on failure.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires obeys_key_model::<JobId>(),
    ensures
        result matches Ok(jobs) ==> installed(old(global)@, final(global)@, jobs.residents(),
            batch@, batch.len() as int),
        result matches Err(duplicate) ==> exists|n: int, prefix: Map<JobId, HandleType>|
            #[trigger] installed(old(global)@, final(global)@, prefix, batch@, n)
            && n < batch.len() && batch@[n].0 == duplicate
            && final(global)@.contains_key(duplicate),
))]
pub fn install<HandleType: Clone>(
    global: &mut HashMap<JobId, HandleType>,
    batch: Vec<(JobId, HandleType)>,
) -> Result<InstalledJobs<HandleType>, JobId> {
    let mut local = HashMap::with_capacity(batch.len());
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == batch@, obeys_key_model::<JobId>(),
        installed(old(global)@, global@, local@, batch@, iter.pos),
    ))]
    for (id, job) in batch {
        let shared = job.clone();
        membership::insert_new(global, id, shared)?;
        local.insert(id, job);
        #[cfg(verus_keep_ghost)]
        proof! {
            let keys = batch@.take(iter.pos).map_values(|p: (JobId,HandleType)| p.0);
            assert(batch@.take(iter.pos+1).map_values(|p: (JobId,HandleType)| p.0)
                =~= keys.push(id));
            keys.lemma_push_to_set_commute(id);
            assert(!keys.contains(id));
            assert(keys.push(id).no_duplicates());
            assert(local@.dom() =~= keys.push(id).to_set());
            assert(old(global)@.dom().disjoint(local@.dom()));
            assert(global@.dom() =~= old(global)@.dom().union(local@.dom()));
            assert(installed(old(global)@, global@, local@, batch@, iter.pos + 1));
        }
    }
    Ok(InstalledJobs { map: local })
}
