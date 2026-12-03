//! Ordered writes of regular-task output payloads under their individual locks.

use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::prophetic]
    pub(super) open spec fn stored<'a, Slot: 'a, StoreFuture, Store>(
        store: Store, slot: &'a Slot, payload: TaskOutput, ok: bool,
    ) -> bool where
        StoreFuture: Future<Output = bool>, Store: Fn(&'a Slot, TaskOutput) -> StoreFuture,
    {
        exists|f: StoreFuture| #[trigger] store.ensures((slot, payload), f)
            && f.awaited() && f@ == ok
    }

    #[verifier::prophetic]
    pub(super) open spec fn prefix<'a, Slot: 'a, StoreFuture, Store>(
        store: Store, slots: &'a [Slot], values: Seq<TaskOutput>, n: int,
    ) -> bool where
        StoreFuture: Future<Output = bool>, Store: Fn(&'a Slot, TaskOutput) -> StoreFuture,
    {
        &&& 0 <= n <= slots@.len() && n <= values.len()
        &&& forall|i:int| 0 <= i < n ==> stored(store, &slots@[i], #[trigger] values[i], true)
    }
}

/// Writes the payloads to their corresponding slots, stopping on the first occupied slot.
///
/// # Type Parameters
///
/// * `'a` - The lifetime of the writer handles.
/// * `Slot` - A writer handle to one output slot.
/// * `StoreFuture` - A write under the slot lock.
/// * `Store` - Starts a write for a handle and payload.
///
/// # Returns
///
/// Whether every paired write succeeded. The task's admission check requires equal input lengths.
#[cfg_attr(verus_keep_ghost, verus_spec(ok =>
    requires forall|i:int| 0 <= i < slots.len() && i < values.len()
        ==> store.requires((&slots@[i], #[trigger] values@[i])),
    ensures if ok {
        prefix(store, slots, values@, vstd::math::min(slots.len() as int, values.len() as int))
    } else {
        exists|i:int| #[trigger] prefix(store, slots, values@, i) && i < slots.len()
            && i < values.len() && stored(store, &slots@[i], values@[i], false)
    },
))]
pub(super) async fn write_all<'a, Slot: Sync + 'a, StoreFuture, Store>(
    slots: &'a [Slot],
    values: Vec<TaskOutput>,
    store: Store,
) -> bool
where
    StoreFuture: Future<Output = bool> + Send,
    Store: Fn(&'a Slot, TaskOutput) -> StoreFuture + Send, {
    let count = slots.len().min(values.len());
    let mut payloads = values.into_iter();
    let mut position = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant
        count == vstd::math::min(slots.len() as int, values.len() as int),
        position <= count, payloads@ == (position as int, values@),
        prefix(store, slots, values@, position as int),
        forall|i:int| 0 <= i < slots.len() && i < values.len()
            ==> store.requires((&slots@[i], #[trigger] values@[i])),
        decreases count - position,
    ))]
    while position < count {
        let Some(value) = payloads.next() else {
            return true;
        };
        let future = store(&slots[position], value);
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost observed = future; }
        let ok = future.await;
        #[cfg(verus_keep_ghost)]
        proof! { assert(stored(store, &slots@[position as int], value, ok)); }
        if !ok {
            return false;
        }
        position += 1;
    }
    true
}
