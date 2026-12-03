use vstd::prelude::*;

use crate::error::CacheError;
use crate::pool::InstancePool;
use crate::retry::RetryCounter;
use crate::task_state::{allowed_transition, is_terminal, TaskState};

verus! {

broadcast use vstd::set::group_set_axioms;

/// The per-task bookkeeping that C6 constrains, mirroring `TaskControlBlockBase` in
/// `cache/task.rs`.
pub struct TaskControlBlockBase {
    pub state: TaskState,
    pub instance_pool: InstancePool,
    pub retry_counter: RetryCounter,
}

impl TaskControlBlockBase {
    /// The invariant that every reachable base state satisfies.
    ///
    /// * A running task has a live instance.
    /// * A pending or ready task has no live instance.
    pub open spec fn inv(&self) -> bool {
        &&& (self.state == TaskState::Running ==> !self.instance_pool.instance_ids@.is_empty())
        &&& (self.state == TaskState::Pending ==> self.instance_pool.instance_ids@.is_empty())
        &&& (self.state == TaskState::Ready ==> self.instance_pool.instance_ids@.is_empty())
    }

    /// Whether `self` has the same state, live instances and retry count as `before`.
    pub open spec fn unchanged_from(&self, before: &Self) -> bool {
        &&& self.state == before.state
        &&& self.instance_pool.instance_ids@ =~= before.instance_pool.instance_ids@
        &&& self.retry_counter.retry_count == before.retry_counter.retry_count
    }

    /// Ensures that a new task instance can be registered.
    ///
    /// This mirrors `TaskControlBlockBase::ensure_registrable` and keeps its check order:
    /// terminal, then not ready. The instance-limit check between them is invariant C9's, not
    /// C6's, and is omitted.
    pub fn ensure_registrable(&self) -> (result: Result<(), CacheError>)
        ensures
            match result {
                Ok(()) => {
                    &&& !is_terminal(self.state)
                    &&& (self.state == TaskState::Ready || self.state == TaskState::Running)
                },
                Err(CacheError::TaskAlreadyTerminated) => is_terminal(self.state),
                Err(CacheError::TaskNotReady) => {
                    &&& !is_terminal(self.state)
                    &&& self.state == TaskState::Pending
                },
                Err(_) => false,
            },
    {
        if self.state.is_terminal() {
            return Err(CacheError::TaskAlreadyTerminated);
        }
        if !matches!(self.state, TaskState::Ready | TaskState::Running) {
            return Err(CacheError::TaskNotReady);
        }
        Ok(())
    }

    /// Adds an instance that `ensure_registrable` admitted and moves the task to `Running`.
    fn add_task_instance(&mut self, instance_id: u64)
        ensures
            final(self).state == TaskState::Running,
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.insert(
                instance_id,
            ),
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
    {
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
    }

    /// Registers a new task instance.
    ///
    /// This mirrors `SharedTaskControlBlock::register_task_instance`. The input-slot read locks
    /// that production's `fetch_inputs` takes do not change the base state and are omitted.
    pub fn register_task_instance(&mut self, instance_id: u64) -> (result: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            allowed_transition(old(self).state, final(self).state),
            // A terminal task accepts no new instance and is left unchanged; the match below
            // names the error that says so.
            match result {
                Ok(()) => {
                    &&& (old(self).state == TaskState::Ready || old(self).state
                        == TaskState::Running)
                    &&& final(self).state == TaskState::Running
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.insert(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(CacheError::TaskAlreadyTerminated) => {
                    &&& is_terminal(old(self).state)
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(CacheError::TaskNotReady) => {
                    &&& old(self).state == TaskState::Pending
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(_) => false,
            },
    {
        match self.ensure_registrable() {
            Ok(()) => {
                self.add_task_instance(instance_id);
                Ok(())
            },
            Err(e) => Err(e),
        }
    }

    /// Checks that a success report can still be admitted, and removes the instance if the task
    /// has already terminated.
    ///
    /// This mirrors `TaskControlBlockBase::admit_success` and keeps its check order: unknown
    /// instance, then terminal, then not running. Only the terminal check removes the instance.
    pub fn admit_success(&mut self, instance_id: u64) -> (result: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            match result {
                Ok(()) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !is_terminal(old(self).state)
                    &&& old(self).state == TaskState::Running
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(CacheError::InvalidTaskInstanceId) => {
                    &&& !old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(CacheError::TaskAlreadyTerminated) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& is_terminal(old(self).state)
                    &&& final(self).state == old(self).state
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(CacheError::TaskNotRunning) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !is_terminal(old(self).state)
                    &&& old(self).state != TaskState::Running
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(_) => false,
            },
    {
        if !self.instance_pool.contains(instance_id) {
            return Err(CacheError::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            self.instance_pool.remove(instance_id);
            return Err(CacheError::TaskAlreadyTerminated);
        }
        if self.state != TaskState::Running {
            return Err(CacheError::TaskNotRunning);
        }
        Ok(())
    }

    /// Marks an instance as succeeded.
    ///
    /// This mirrors `TaskControlBlockBase::succeed_task_instance` and keeps its check order:
    /// unknown instance (removed here), then terminal, then not running.
    pub fn succeed_task_instance(&mut self, instance_id: u64) -> (result: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            allowed_transition(old(self).state, final(self).state),
            match result {
                Ok(()) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !is_terminal(old(self).state)
                    &&& old(self).state == TaskState::Running
                    &&& final(self).state == TaskState::Succeeded
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(CacheError::InvalidTaskInstanceId) => {
                    &&& !old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(CacheError::TaskAlreadyTerminated) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& is_terminal(old(self).state)
                    &&& final(self).state == old(self).state
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(CacheError::TaskNotRunning) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !is_terminal(old(self).state)
                    &&& old(self).state != TaskState::Running
                    &&& final(self).state == old(self).state
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(_) => false,
            },
    {
        if !self.instance_pool.remove(instance_id) {
            return Err(CacheError::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            return Err(CacheError::TaskAlreadyTerminated);
        }
        if self.state != TaskState::Running {
            return Err(CacheError::TaskNotRunning);
        }
        self.state = TaskState::Succeeded;
        Ok(())
    }

    /// Marks an instance as failed and applies the retry policy.
    ///
    /// This mirrors `TaskControlBlockBase::fail_task_instance` and keeps its check order:
    /// unknown instance (removed here), then terminal, then not running. The failure message is
    /// dropped: it is the payload of `TaskState::Failed` and does not affect any C6 transition.
    ///
    /// # Returns
    ///
    /// The task state after the failure: `Ready` when a retry is left and no instance is live,
    /// `Running` when a retry is left and another instance is live, and `Failed` otherwise.
    pub fn fail_task_instance(
        &mut self,
        instance_id: u64,
    ) -> (result: Result<TaskState, CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            allowed_transition(old(self).state, final(self).state),
            match result {
                Ok(new_state) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !is_terminal(old(self).state)
                    &&& old(self).state == TaskState::Running
                    &&& final(self).state == new_state
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == (if old(self).retry_counter.retry_count > 0 {
                        old(self).retry_counter.retry_count - 1
                    } else {
                        0
                    })
                    &&& (old(self).retry_counter.retry_count > 0 ==> {
                        &&& (new_state == TaskState::Ready) == final(self).instance_pool.instance_ids@.is_empty()
                        &&& (new_state == TaskState::Ready || new_state == TaskState::Running)
                    })
                    &&& (old(self).retry_counter.retry_count == 0
                        ==> new_state == TaskState::Failed)
                },
                Err(CacheError::InvalidTaskInstanceId) => {
                    &&& !old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& final(self).unchanged_from(&old(self))
                },
                Err(CacheError::TaskAlreadyTerminated) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& is_terminal(old(self).state)
                    &&& final(self).state == old(self).state
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(CacheError::TaskNotRunning) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !is_terminal(old(self).state)
                    &&& old(self).state != TaskState::Running
                    &&& final(self).state == old(self).state
                    &&& final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id)
                    &&& final(self).retry_counter.retry_count == old(self).retry_counter.retry_count
                },
                Err(_) => false,
            },
    {
        if !self.instance_pool.remove(instance_id) {
            return Err(CacheError::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            return Err(CacheError::TaskAlreadyTerminated);
        }
        if self.state != TaskState::Running {
            return Err(CacheError::TaskNotRunning);
        }
        if self.retry_counter.retry() != 0 {
            self.state = if self.instance_pool.is_empty() {
                TaskState::Ready
            } else {
                TaskState::Running
            };
        } else {
            self.state = TaskState::Failed;
        }
        Ok(self.state)
    }

    /// Removes an instance that the instance pool found timed out or orphaned.
    ///
    /// This mirrors `TaskControlBlockBase::force_remove_task_instance`. When the removed
    /// instance was the last live instance of a running task, the task moves back to `Ready`.
    ///
    /// # Returns
    ///
    /// Whether the instance was live.
    pub fn force_remove_task_instance(&mut self, instance_id: u64) -> (result: bool)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            allowed_transition(old(self).state, final(self).state),
            result == old(self).instance_pool.instance_ids@.contains(instance_id),
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(
                instance_id,
            ),
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).state == if result && old(self).state == TaskState::Running && old(self).instance_pool.instance_ids@.remove(instance_id).is_empty() {
                TaskState::Ready
            } else {
                old(self).state
            },
    {
        let existed = self.instance_pool.remove(instance_id);
        if existed && self.state == TaskState::Running && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
        }
        existed
    }

    /// Cancels the task unless it is already terminal.
    pub fn cancel_non_terminal(&mut self)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            allowed_transition(old(self).state, final(self).state),
            final(self).state == if is_terminal(old(self).state) {
                old(self).state
            } else {
                TaskState::Cancelled
            },
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
    {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }
}

/// The control block of a regular task, adding the parent bookkeeping that C6's `Pending ->
/// Ready` edge depends on. This mirrors `TaskControlBlock` in `cache/task.rs`.
pub struct TaskControlBlock {
    pub base: TaskControlBlockBase,
    pub num_unfinished_parents: usize,
}

impl TaskControlBlock {
    /// The invariant that every reachable task state satisfies.
    ///
    /// Besides the base invariant: a pending task has unfinished parents, and a ready or
    /// running task has none.
    pub open spec fn inv(&self) -> bool {
        &&& self.base.inv()
        &&& (self.base.state == TaskState::Pending ==> self.num_unfinished_parents > 0)
        &&& (self.base.state == TaskState::Ready ==> self.num_unfinished_parents == 0)
        &&& (self.base.state == TaskState::Running ==> self.num_unfinished_parents == 0)
    }

    /// Creates a regular task.
    ///
    /// A regular task starts `Pending` when it has parents and `Ready` otherwise, as
    /// `TaskControlBlock::create` does.
    pub fn new_regular(num_parents: usize, max_num_retries: usize) -> (result: Self)
        ensures
            result.inv(),
            result.num_unfinished_parents == num_parents,
            result.base.state == if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            },
            result.base.instance_pool.instance_ids@ == Set::<u64>::empty(),
            result.base.retry_counter.retry_count == max_num_retries,
    {
        let state = if num_parents == 0 {
            TaskState::Ready
        } else {
            TaskState::Pending
        };
        Self {
            base: TaskControlBlockBase {
                state,
                instance_pool: InstancePool::new(),
                retry_counter: RetryCounter::new(max_num_retries),
            },
            num_unfinished_parents: num_parents,
        }
    }

    /// Creates a commit or cleanup task.
    ///
    /// Such a task starts `Ready` and has no parents, so its C6 behavior is the regular task's
    /// with `num_parents == 0`.
    pub fn new_termination(max_num_retries: usize) -> (result: Self)
        ensures
            result.inv(),
            result.base.state == TaskState::Ready,
            result.num_unfinished_parents == 0,
    {
        Self::new_regular(0, max_num_retries)
    }

    /// Records that one parent of this task succeeded.
    ///
    /// This is one iteration of the successor loop in
    /// `SharedTaskControlBlock::succeed_task_instance`: it decrements the count, and turns the
    /// task `Ready` when the count reaches 0. A count of 0 before the call, or a terminal task
    /// whose count reaches 0, is the internal error that production reports.
    pub fn parent_completed(&mut self) -> (result: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            allowed_transition(old(self).base.state, final(self).base.state),
            match result {
                Ok(()) => {
                    &&& old(self).num_unfinished_parents > 0
                    &&& final(self).num_unfinished_parents == old(self).num_unfinished_parents - 1
                    &&& (final(self).num_unfinished_parents > 0 ==> final(self).base.state == old(self).base.state)
                    &&& (final(self).num_unfinished_parents == 0 ==> {
                        &&& old(self).base.state == TaskState::Pending
                        &&& final(self).base.state == TaskState::Ready
                    })
                },
                Err(CacheError::TaskGraphCorrupted) => {
                    &&& final(self).base.state == old(self).base.state
                    &&& final(self).base.instance_pool.instance_ids@ == old(self).base.instance_pool.instance_ids@
                    &&& final(self).num_unfinished_parents <= old(self).num_unfinished_parents
                    &&& (old(self).num_unfinished_parents == 0
                        ==> final(self).num_unfinished_parents == 0)
                    &&& (old(self).num_unfinished_parents > 0 ==> {
                        &&& is_terminal(old(self).base.state)
                        &&& final(self).num_unfinished_parents == 0
                    })
                },
                Err(_) => false,
            },
    {
        if self.num_unfinished_parents == 0 {
            return Err(CacheError::TaskGraphCorrupted);
        }
        self.num_unfinished_parents = self.num_unfinished_parents - 1;
        if self.num_unfinished_parents != 0 {
            return Ok(());
        }
        if self.base.state.is_terminal() {
            return Err(CacheError::TaskGraphCorrupted);
        }
        self.base.state = TaskState::Ready;
        Ok(())
    }
}

}
