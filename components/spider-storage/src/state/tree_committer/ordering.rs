//! Stable, deepest-first order of cache writes in a database round.

use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::written::Transition;
use crate::db::JobStateUpdate;

#[cfg(verus_keep_ghost)]
verus! {
    pub(super) open spec fn project(row: JobStateUpdate) -> Transition {
        Transition { job_id: row.job_id, from: row.from, to: row.to }
    }

    pub(super) open spec fn changes(rows: Seq<(u32, Transition)>) -> Seq<Transition> {
        rows.map_values(|row: (u32, Transition)| row.1)
    }

    pub(super) open spec fn at_depth(rows: Seq<(u32, Transition)>, d: u32)
        -> Seq<(u32, Transition)>
    {
        rows.filter(|r: (u32, Transition)| r.0 == d)
    }

    pub(super) open spec fn descending(rows: Seq<(u32, Transition)>) -> bool {
        forall|i: int, j: int| 0 <= i < j < rows.len() ==> rows[i].0 >= rows[j].0
    }
}

#[cfg(verus_keep_ghost)]
include!("ordering_proofs.rs");

/// Projects every database update, reading each job's immutable depth once.
#[cfg_attr(verus_keep_ghost, verus_spec(ranked =>
    requires forall|id: JobId| depth.requires((id,)),
    ensures changes(ranked@) == updates@.map_values(|u: JobStateUpdate| project(u)),
        forall|i: int| 0 <= i < updates.len() ==>
            depth.ensures((updates@[i].job_id,), #[trigger] ranked@[i].0),
))]
pub(super) fn rank(
    updates: &[JobStateUpdate],
    depth: impl Fn(JobId) -> u32,
) -> Vec<(u32, Transition)> {
    let mut ranked: Vec<(u32, Transition)> = Vec::with_capacity(updates.len());
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant
        i <= updates.len(), ranked.len() == i,
        forall|j: int| 0 <= j < i ==> ranked@[j].1 == project(updates@[j]),
        forall|j: int| 0 <= j < i ==> depth.ensures((updates@[j].job_id,), ranked@[j].0),
        forall|id: JobId| depth.requires((id,)),
        decreases updates.len() - i,
    ))]
    while i < updates.len() {
        let update = &updates[i];
        ranked.push((
            depth(update.job_id),
            Transition {
                job_id: update.job_id,
                from: update.from,
                to: update.to,
            },
        ));
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! { assert(changes(ranked@) =~= updates@.map_values(|u: JobStateUpdate| project(u))); }
    ranked
}

/// Keeps updates at the same depth in plan order. Each pass drains one occupied depth; the cost
/// depends on the number of distinct depths, not on the numeric value of the greatest depth.
#[cfg_attr(verus_keep_ghost, verus_spec(ordered =>
    ensures ordered@.to_multiset() == ranked@.to_multiset(), descending(ordered@),
        forall|d: u32| #[trigger] at_depth(ordered@, d)
            == at_depth(ranked@, d),
))]
pub(super) fn deepest_first(ranked: Vec<(u32, Transition)>) -> Vec<(u32, Transition)> {
    if ranked.len() <= 1 {
        return ranked;
    }
    let mut ordered = Vec::with_capacity(ranked.len());
    let mut pending = ranked;
    #[cfg(verus_keep_ghost)]
    proof! { assert(ordered@.to_multiset().add(pending@.to_multiset()) =~= ranked@.to_multiset()); }
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant
        ordered@.to_multiset().add(pending@.to_multiset()) == ranked@.to_multiset(),
        descending(ordered@),
        forall|i: int,j: int| 0 <= i < ordered.len() && 0 <= j < pending.len()
            ==> ordered@[i].0 > pending@[j].0,
        forall|d: u32| #[trigger] at_depth(ordered@, d)
            + at_depth(pending@, d)
            == at_depth(ranked@, d),
        decreases pending.len(),
    ))]
    while !pending.is_empty() {
        let mut greatest = pending[0].0;
        let mut i = 0;
        #[cfg_attr(verus_keep_ghost, verus_spec(invariant
            i <= pending.len(),
            pending.len() > 0,
            exists|j: int| 0 <= j < pending.len() && pending@[j].0 == greatest,
            forall|j: int| 0 <= j < i as int ==> pending@[j].0 <= greatest,
            decreases pending.len() - i,
        ))]
        while i < pending.len() {
            greatest = greatest.max(pending[i].0);
            i += 1;
        }
        let mut later = Vec::new();
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost prior = ordered@; }
        let mut i = 0;
        #[cfg_attr(verus_keep_ghost, verus_spec(invariant
            i <= pending.len(),
            forall|j: int| 0 <= j < pending.len() ==> pending@[j].0 <= greatest,
            ordered@ == prior
                + pending@.take(i as int).filter(|r: (u32, Transition)| r.0 == greatest),
            later@ == pending@.take(i as int).filter(|r: (u32, Transition)| r.0 != greatest),
            decreases pending.len() - i,
        ))]
        while i < pending.len() {
            let row = pending[i];
            if row.0 == greatest {
                ordered.push(row);
            } else {
                later.push(row);
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                pending@.lemma_take_succ_push(i as int);
                pending@.take(i as int)
                    .lemma_filter_push(row, |r: (u32, Transition)| r.0 == greatest);
                pending@.take(i as int)
                    .lemma_filter_push(row, |r: (u32, Transition)| r.0 != greatest);
            }
            i += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(pending@.take(pending.len() as int) =~= pending@);
            after_level(prior, pending@, greatest);
        }
        pending = later;
    }
    #[cfg(verus_keep_ghost)]
    proof! { assert(ordered@.to_multiset() =~= ranked@.to_multiset()); }
    ordered
}
