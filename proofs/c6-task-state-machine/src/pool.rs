use vstd::hash_set::HashSetWithView;
use vstd::prelude::*;

verus! {

broadcast use vstd::set::group_set_axioms;

/// The live task instances of a task, mirroring the membership part of `InstancePool` in
/// `cache/task.rs`.
///
/// Production uses `std::collections::HashSet<TaskInstanceId>`. The model uses vstd's trusted
/// `HashSetWithView` wrapper, whose view is the set of live IDs. The instance limit and its
/// `is_full` check are invariant C9's business, not C6's, and are omitted; the check only
/// rejects registrations, so omitting it cannot produce a transition that C6 forbids.
pub struct InstancePool {
    pub instance_ids: HashSetWithView<u64>,
}

impl InstancePool {
    /// Creates an empty pool.
    pub fn new() -> (result: Self)
        ensures
            result.instance_ids@ == Set::<u64>::empty(),
    {
        Self { instance_ids: HashSetWithView::new() }
    }

    /// Adds a live instance.
    pub fn add(&mut self, instance_id: u64)
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.insert(instance_id),
    {
        let _ = self.instance_ids.insert(instance_id);
    }

    /// Removes an instance.
    pub fn remove(&mut self, instance_id: u64) -> (result: bool)
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.remove(instance_id),
            result == old(self).instance_ids@.contains(instance_id),
    {
        self.instance_ids.remove(&instance_id)
    }

    /// Whether the instance is live.
    pub fn contains(&self, instance_id: u64) -> (result: bool)
        ensures
            result == self.instance_ids@.contains(instance_id),
    {
        self.instance_ids.contains(&instance_id)
    }

    /// Whether the pool has no live instance.
    pub fn is_empty(&self) -> (result: bool)
        ensures
            result == self.instance_ids@.is_empty(),
    {
        self.instance_ids.is_empty()
    }
}

}
