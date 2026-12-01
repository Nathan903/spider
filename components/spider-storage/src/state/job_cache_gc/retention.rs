//! Selection of terminated jobs whose cache retention has expired.

use std::collections::VecDeque;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// # Returns
///
/// The oldest entry if its measured age is at least `retention_ns`.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires forall|entry: &EntryType| age_ns.requires((entry,)),
    ensures match result {
        Some(entry) => {
            &&& old(queue)@.len() > 0
            &&& entry == old(queue)@[0]
            &&& exists|age: u128| age_ns.ensures((&entry,), age) && age >= retention_ns
            &&& final(queue)@ == old(queue)@.skip(1)
        },
        None => {
            &&& final(queue)@ == old(queue)@
            &&& final(queue)@.len() > 0 ==> exists|age: u128|
                age_ns.ensures((&final(queue)@[0],), age) && age < retention_ns
        },
    },
))]
pub(super) fn pop_expired<EntryType>(
    queue: &mut VecDeque<EntryType>,
    retention_ns: u128,
    age_ns: impl FnOnce(&EntryType) -> u128,
) -> Option<EntryType> {
    let count = queue.len();
    if count == 0 || age_ns(&queue[0]) < retention_ns {
        return None;
    }
    queue.pop_front()
}
