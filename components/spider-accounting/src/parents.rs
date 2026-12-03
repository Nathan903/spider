//! The pending parent identities under one child task's existing mutex.
use std::collections::BTreeSet;
use vstd::prelude::*;

verus! {

broadcast use vstd::std_specs::btree::group_btree_axioms;

pub struct ParentCounter {
    // If a child depends on A and B and A has reported twice, B must still
    // be pending. Removing IDs makes that distinction, and the set's length
    // supplies the numeric count directly.
    pending: BTreeSet<usize>,
}

impl ParentCounter {
    pub closed spec fn pending_spec(&self) -> Set<usize> { self.pending@ }

    #[must_use]
    pub fn new(parents: &[usize]) -> (result: Self)
        ensures result.pending_spec() =~= parents@.to_set(), result.pending_spec().finite(),
    {
        let mut pending = BTreeSet::new();
        let mut i = 0;
        while i < parents.len()
            invariant i <= parents.len(), pending@.finite(), pending@ =~= parents@.take(i as int).to_set(),
            decreases parents.len() - i,
        {
            let p = parents[i];
            pending.insert(p);
            proof {
                // Each iteration extends the processed prefix by one ID.
                // Inserting that ID into the set gives exactly the parents
                // in the longer prefix, including when an ID repeats.
                parents@.take(i as int).lemma_push_to_set_commute(p);
                assert(parents@.take(i + 1) =~= parents@.take(i as int).push(p));
                assert(parents@.take(i + 1).to_set() =~= parents@.take(i as int).to_set().insert(p));
            }
            i += 1;
        }
        assert(parents@.take(i as int) =~= parents@);
        Self { pending }
    }

    #[must_use]
    pub fn remaining(&self) -> (remaining: usize)
        ensures remaining == self.pending_spec().len(),
    {
        self.pending.len()
    }

    /// Consumes one known, outstanding parent. A repeated or unknown parent
    /// leaves the child unchanged, even if another parent is still outstanding.
    pub(super) fn finish(&mut self, parent: usize) -> (remaining: Option<usize>)
        requires old(self).pending_spec().finite(),
        ensures
            final(self).pending_spec().finite(),
            final(self).pending_spec() == old(self).pending_spec().remove(parent),
            remaining.is_some() <==> old(self).pending_spec().contains(parent),
            remaining.is_some() ==> crate::applied(old(self).pending_spec(), parent,
                final(self).pending_spec(), remaining.unwrap() as int),
    {
        if self.pending.remove(&parent) {
            Some(self.pending.len())
        } else { None }
    }
}

}

#[cfg(test)]
mod tests {
    use super::ParentCounter;

    #[test]
    fn each_declared_parent_contributes_once() {
        let mut parents = ParentCounter::new(&[4, 9]);
        assert_eq!(parents.finish(3), None);
        assert_eq!(parents.finish(4), Some(1));
        assert_eq!(parents.finish(4), None);
        assert_eq!(parents.remaining(), 1);
        assert_eq!(parents.finish(9), Some(0));
        assert_eq!(parents.finish(9), None);
    }
}
