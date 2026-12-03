//! The bookkeeping of one task that the task's lock protects: its state, its live instances, its
//! retries and its unfinished parents.
//!
//! The fields that decide a task's state are private to this module, so that every change to a
//! task's state is made by a function defined here.
//!
//! The `verus_only` items are the contracts and the abstract view that the Verus crate in
//! `components/spider-storage/verus` checks against these function bodies. A normal build ignores
//! them.
//!
//! `allow(verus_impl_method_marker)` tells `verus_spec` that a function without `self` is inside an
//! `impl` block. `verus_verify` adds that marker only to a `verus_spec` written outside `cfg_attr`.

use std::cmp::max;
use std::collections::HashSet;

use spider_core::task::TaskState;
use spider_core::task::TdlContext;
use spider_core::task::TimeoutPolicy;
use spider_core::types::id::TaskInstanceId;
#[cfg(verus_only)]
use vstd::prelude::*;

use crate::cache::error::CacheError;
use crate::cache::error::InternalError;
use crate::cache::error::StaleStateError;
#[cfg(verus_only)]
use crate::task_model;

/// The basic control block for a task in the task graph.
///
/// Operations defined in this struct are not thread-safe. It requires upper-level synchronization
/// to ensure that concurrent operations on the same task are properly serialized.
#[cfg_attr(verus_only, verus_verify)]
pub(super) struct TaskControlBlockBase {
    pub(super) tdl_context: TdlContext,
    pub(super) timeout_policy: TimeoutPolicy,
    state: TaskState,
    instance_pool: InstancePool,
    retry_counter: RetryCounter,
    num_unfinished_parents: usize,
}

#[cfg_attr(verus_only, verus_verify)]
impl TaskControlBlockBase {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// A newly created control block with no live instance, in [`TaskState::Ready`] if
    /// `num_parents` is 0, and in [`TaskState::Pending`] otherwise.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret@ == task_model::new(num_parents, max_num_instances, max_num_retries),
    ), allow(verus_impl_method_marker))]
    pub(super) fn new(
        num_parents: usize,
        tdl_context: TdlContext,
        max_num_instances: usize,
        max_num_retries: usize,
        timeout_policy: TimeoutPolicy,
    ) -> Self {
        Self {
            tdl_context,
            timeout_policy,
            state: if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            },
            instance_pool: InstancePool::create(max_num_instances),
            retry_counter: RetryCounter::new(max_num_retries),
            num_unfinished_parents: num_parents,
        }
    }

    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            *ret == self@.state,
    ))]
    pub(super) const fn state(&self) -> &TaskState {
        &self.state
    }

    /// Registers a new task instance to the control block.
    ///
    /// On success, the task instance ID will be added to the instance pool, and the task will be in
    /// [`TaskState::Running`] state on return.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * Forwards [`Self::ensure_registrable`]'s return values on failure.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            (final(self)@, ret) == task_model::register(old(self)@, instance_id),
    ))]
    pub(super) fn register_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
    ) -> Result<(), CacheError> {
        self.ensure_registrable()?;
        self.add_task_instance(instance_id);
        Ok(())
    }

    /// Ensures that a new task instance can be registered to the control block.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is already in a terminal state.
    /// * [`InternalError::TaskNotReady`] if the task is not yet ready.
    /// * [`StaleStateError::TaskInstanceLimitExceeded`] if the number of living task instances has
    ///   reached the upper limit.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret == task_model::ensure_registrable(self@),
    ))]
    pub(super) fn ensure_registrable(&self) -> Result<(), CacheError> {
        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if !matches!(self.state, TaskState::Ready | TaskState::Running) {
            return Err(InternalError::TaskNotReady.into());
        }
        if self.instance_pool.is_full() {
            return Err(StaleStateError::TaskInstanceLimitExceeded.into());
        }
        Ok(())
    }

    /// Adds a task instance that [`Self::ensure_registrable`] admitted to the instance pool, and
    /// moves the task to [`TaskState::Running`].
    #[cfg_attr(verus_only, verus_spec(
        requires
            task_model::ensure_registrable(old(self)@) is Ok,
        ensures
            final(self)@ == task_model::add_instance(old(self)@, instance_id),
    ))]
    pub(super) fn add_task_instance(&mut self, instance_id: TaskInstanceId) {
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
    }

    /// Ensures that a task instance can succeed, and removes it from the instance pool if the task
    /// has already terminated, as [`Self::succeed_task_instance`] does.
    ///
    /// The control block is otherwise left unchanged.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::InvalidTaskInstanceId`] if the task instance ID is not found in the
    ///   instance pool.
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is already in a terminal state.
    /// * [`InternalError::TaskNotRunning`] if the task is not in the running state.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            (final(self)@, ret) == task_model::admit_success(old(self)@, instance_id),
    ))]
    pub(super) fn admit_success(&mut self, instance_id: TaskInstanceId) -> Result<(), CacheError> {
        if !self.instance_pool.contains(instance_id) {
            return Err(StaleStateError::InvalidTaskInstanceId.into());
        }
        if self.state.is_terminal() {
            self.instance_pool.remove(instance_id);
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if self.state != TaskState::Running {
            return Err(InternalError::TaskNotRunning.into());
        }
        Ok(())
    }

    /// Marks a task instance as succeeded.
    ///
    /// On success, the task instance ID will be removed from the instance pool, and the task will
    /// be in [`TaskState::Succeeded`] state on return.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::InvalidTaskInstanceId`] if the task instance ID is not found in the
    ///   instance pool. This can happen if the task instance has already been removed due to
    ///   timeout.
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is already in a terminal state.
    /// * [`InternalError::TaskNotRunning`] if the task is not in the running state.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            (final(self)@, ret) == task_model::succeed(old(self)@, instance_id),
    ))]
    pub(super) fn succeed_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
    ) -> Result<(), CacheError> {
        if !self.instance_pool.remove(instance_id) {
            return Err(StaleStateError::InvalidTaskInstanceId.into());
        }
        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if self.state != TaskState::Running {
            return Err(InternalError::TaskNotRunning.into());
        }
        self.state = TaskState::Succeeded;
        Ok(())
    }

    /// Marks a task instance as failed.
    ///
    /// On success, the task instance ID will be removed from the instance pool.
    ///
    /// # Returns
    ///
    /// The new state of the task after the failure is processed. The state can be either:
    ///
    /// * [`TaskState::Ready`] if the task is still eligible for retry, and there is no other living
    ///   task instance.
    /// * [`TaskState::Running`] if the task is still eligible for retry, and there are still other
    ///   living task instances.
    /// * [`TaskState::Failed`] if the task is no longer eligible for retry.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::InvalidTaskInstanceId`] if the task instance ID is not found in the
    ///   instance pool. This can happen if the task instance has already been removed due to
    ///   timeout.
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is already in a terminal state.
    /// * [`InternalError::TaskNotRunning`] if the task is not in the running state.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            (final(self)@, ret) == task_model::fail(old(self)@, task_instance_id, error_message),
    ))]
    pub(super) fn fail_task_instance(
        &mut self,
        task_instance_id: TaskInstanceId,
        error_message: String,
    ) -> Result<TaskState, CacheError> {
        if !self.instance_pool.remove(task_instance_id) {
            return Err(StaleStateError::InvalidTaskInstanceId.into());
        }
        if self.state.is_terminal() {
            return Err(StaleStateError::TaskAlreadyTerminated(self.state.clone()).into());
        }
        if self.state != TaskState::Running {
            return Err(InternalError::TaskNotRunning.into());
        }

        if self.retry_counter.retry() != 0 {
            self.state = if self.instance_pool.is_empty() {
                TaskState::Ready
            } else {
                TaskState::Running
            };
        } else {
            self.state = TaskState::Failed(error_message);
        }
        Ok(self.state.clone())
    }

    /// Forcefully removes a task instance from the instance pool.
    ///
    /// This method is for the background GC to clean up timed-out task instances (running in a
    /// disconnected execution environment).
    ///
    /// # Returns
    ///
    /// Whether the task instance was found and removed from the instance pool.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            (final(self)@, ret) == task_model::force_remove(old(self)@, instance_id),
    ))]
    pub(super) fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> bool {
        let existed = self.instance_pool.remove(instance_id);
        if existed && self.state == TaskState::Running && self.instance_pool.is_empty() {
            // NOTE: We should not reset the task state to [`TaskState::Ready`] if:
            // * The task instance is not found in the instance pool, meaning that it may have
            //   already been removed.
            // * The task is not in the running state, meaning that it may already terminate.
            // * The instance pool is not empty, meaning that there are still other living task
            //   instances.
            self.state = TaskState::Ready;
        }
        existed
    }

    /// Cancels if the task is in a non-terminal state.
    #[cfg_attr(verus_only, verus_spec(
        ensures
            final(self)@ == task_model::cancel(old(self)@),
    ))]
    pub(super) fn cancel_non_terminal(&mut self) {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }

    /// Records that one more parent of the task has succeeded, and moves the task to
    /// [`TaskState::Ready`] if no unfinished parent is left.
    ///
    /// # Returns
    ///
    /// Whether the task has become ready on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`InternalError::TaskGraphCorrupted`] if:
    ///   * The task's unfinished parent counter is already 0.
    ///   * No unfinished parent is left, but the task is already in a terminal state.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            final(self)@ == task_model::complete_parent(old(self)@).0,
            task_model::is_parent_completion(ret, task_model::complete_parent(old(self)@).1),
    ))]
    pub(super) fn complete_parent(&mut self) -> Result<bool, InternalError> {
        if self.num_unfinished_parents == 0 {
            return Err(InternalError::TaskGraphCorrupted(
                "child task has no unfinished parents remaining when processing parent completion"
                    .to_owned(),
            ));
        }
        self.num_unfinished_parents -= 1;
        if self.num_unfinished_parents != 0 {
            return Ok(false);
        }

        // In practice, this update is guarded by a read lock on the task graph, which guarantees
        // that the child tasks shouldn't be terminated, as the parent is not.
        if self.state.is_terminal() {
            return Err(InternalError::TaskGraphCorrupted(
                "child task is already in a terminal state when processing parent completion"
                    .to_owned(),
            ));
        }
        self.state = TaskState::Ready;
        Ok(true)
    }
}

/// A pool of task instances that are currently running the same task.
#[cfg_attr(verus_only, verus_verify)]
struct InstancePool {
    instance_ids: HashSet<TaskInstanceId>,
    max_num_instances: usize,
}

#[cfg_attr(verus_only, verus_verify)]
impl InstancePool {
    /// Factory function.
    ///
    /// # NOTE
    ///
    /// The `max_num_instances` must be at least 1, otherwise it will be set to 1.
    ///
    /// # Returns
    ///
    /// A newly created instance of [`InstancePool`].
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret.instance_ids@ == Set::<TaskInstanceId>::empty(),
            ret.max_num_instances == vstd::math::max(max_num_instances as int, 1),
    ), allow(verus_impl_method_marker))]
    fn create(max_num_instances: usize) -> Self {
        Self {
            instance_ids: HashSet::new(),
            max_num_instances: max(max_num_instances, 1),
        }
    }

    /// # Returns
    ///
    /// Whether the number of living task instances has reached the upper limit.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret == (self.instance_ids@.len() >= self.max_num_instances),
    ))]
    fn is_full(&self) -> bool {
        self.instance_ids.len() >= self.max_num_instances
    }

    /// Adds a task instance to the pool.
    #[cfg_attr(verus_only, verus_spec(
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.insert(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    ))]
    fn add(&mut self, instance_id: TaskInstanceId) {
        self.instance_ids.insert(instance_id);
    }

    /// Removes a task instance from the pool.
    ///
    /// # Returns
    ///
    /// Whether the instance has been found and removed from the pool.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret == old(self).instance_ids@.contains(instance_id),
            final(self).instance_ids@ == old(self).instance_ids@.remove(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    ))]
    fn remove(&mut self, instance_id: TaskInstanceId) -> bool {
        self.instance_ids.remove(&instance_id)
    }

    /// # Returns
    ///
    /// Whether the task instance is in the pool.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret == self.instance_ids@.contains(instance_id),
    ))]
    fn contains(&self, instance_id: TaskInstanceId) -> bool {
        self.instance_ids.contains(&instance_id)
    }

    /// # Returns
    ///
    /// Whether the pool is empty (i.e., has no living task instance).
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret == self.instance_ids@.is_empty(),
    ))]
    fn is_empty(&self) -> bool {
        self.instance_ids.is_empty()
    }
}

/// A counter for tracking the number of retries left for a task.
#[cfg_attr(verus_only, verus_verify)]
struct RetryCounter {
    retry_count: usize,
}

#[cfg_attr(verus_only, verus_verify)]
impl RetryCounter {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// A newly created instance of [`RetryCounter`].
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret.retry_count == max_num_retries_allowed,
    ), allow(verus_impl_method_marker))]
    const fn new(max_num_retries_allowed: usize) -> Self {
        Self {
            retry_count: max_num_retries_allowed,
        }
    }

    /// # Returns
    ///
    /// The number of retries left before the retry count is exhausted. If 0 is returned, it means
    /// that the retry count is exhausted and no more retries are allowed.
    #[cfg_attr(verus_only, verus_spec(ret =>
        ensures
            ret == old(self).retry_count,
            final(self).retry_count == if old(self).retry_count == 0 {
                0
            } else {
                old(self).retry_count - 1
            },
    ))]
    const fn retry(&mut self) -> usize {
        if self.retry_count == 0 {
            // In practice, this is possible if the total number of task instances creates are
            // greater than the number of retries allowed.
            return 0;
        }
        let num_retries_left = self.retry_count;
        self.retry_count -= 1;
        num_retries_left
    }
}

#[cfg(verus_only)]
verus! {

impl View for TaskControlBlockBase {
    type V = task_model::TaskModel;

    closed spec fn view(&self) -> task_model::TaskModel {
        task_model::TaskModel {
            state: self.state,
            live_instances: self.instance_pool.instance_ids@,
            max_num_instances: self.instance_pool.max_num_instances as nat,
            num_retries_left: self.retry_counter.retry_count as nat,
            num_unfinished_parents: self.num_unfinished_parents as nat,
        }
    }
}

} // verus!
