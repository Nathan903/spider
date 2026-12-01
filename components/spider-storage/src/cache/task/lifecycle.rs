//! Task state transitions performed under the control block's mutex.
use std::collections::HashSet;

use spider_core::task::TaskState;
use spider_core::types::id::TaskInstanceId;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) enum TransitionError {
    AlreadyTerminated(TaskState),
    NotReady,
    InstanceLimitExceeded,
    InvalidInstanceId,
    NotRunning,
    NoUnfinishedParents,
    TerminalSuccessor,
}
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) struct TaskLifecycle {
    state: TaskState,
    num_unfinished_parents: usize,
    instance_ids: HashSet<TaskInstanceId>,
    max_num_instances: usize,
    retries_left: usize,
}
#[cfg(verus_keep_ghost)]
verus! {
    broadcast use vstd::std_specs::hash::group_hash_axioms;
    impl TaskLifecycle {
        pub(super) closed spec fn phase(self) -> TaskState { self.state }
        pub(super) closed spec fn unfinished(self) -> usize { self.num_unfinished_parents }
        pub(super) closed spec fn limit(self) -> usize { self.max_num_instances }
        pub(super) closed spec fn budget(self) -> usize { self.retries_left }
        pub(super) closed spec fn live(self) -> Set<TaskInstanceId> { self.instance_ids@ }
        pub(super) closed spec fn valid(self) -> bool {
            &&& self.live().finite()
            &&& self.live().len() <= self.max_num_instances
            &&& self.num_unfinished_parents > 0 ==> self.state is Pending || self.terminal()
            &&& self.state is Pending ==> self.num_unfinished_parents > 0
        }
        pub(super) closed spec fn terminal(self) -> bool {
            self.state is Succeeded || self.state is Failed || self.state is Cancelled
        }
        pub(super) closed spec fn registrable(self) -> bool {
            (self.state is Ready || self.state is Running)
                && self.live().len() < self.max_num_instances
        }
        pub(super) closed spec fn valid_step(self, before: Self) -> bool {
            &&& self.valid()
            &&& self.max_num_instances == before.max_num_instances
            &&& self.retries_left <= before.retries_left
            &&& match before.state {
                TaskState::Pending =>
                    self.state is Pending || self.state is Ready || self.state is Cancelled,
                TaskState::Ready =>
                    self.state is Ready || self.state is Running || self.state is Cancelled,
                TaskState::Running => !(self.state is Pending),
                _ => self.state == before.state,
            }
        }
        pub(super) closed spec fn instance_step(self, before: Self) -> bool {
            self.valid_step(before) && self.num_unfinished_parents == before.num_unfinished_parents
        }
    }
}
/// # Returns
///
/// An instance-free task, ready if it has no parents.
#[cfg_attr(verus_keep_ghost, verus_spec(task =>
    ensures task.valid(), task.live() == Set::<TaskInstanceId>::empty(),
        task.limit() == if max_num_instances == 0 { 1 } else { max_num_instances },
        task.budget() == max_retries, task.unfinished() == num_parents,
        task.phase() == if num_parents == 0 { TaskState::Ready } else { TaskState::Pending },
))]
pub(super) fn new(
    num_parents: usize,
    max_num_instances: usize,
    max_retries: usize,
) -> TaskLifecycle {
    TaskLifecycle {
        state: if num_parents == 0 {
            TaskState::Ready
        } else {
            TaskState::Pending
        },
        num_unfinished_parents: num_parents,
        instance_ids: HashSet::new(),
        max_num_instances: max_num_instances.max(1),
        retries_left: max_retries,
    }
}
#[cfg_attr(verus_keep_ghost, verus_verify)]
impl TaskLifecycle {
    #[cfg_attr(verus_keep_ghost, verus_spec(state => ensures *state == self.phase()))]
    pub(super) const fn state(&self) -> &TaskState {
        &self.state
    }

    /// Appends `index` to a ready-work scan if the locked task is ready.
    #[cfg_attr(verus_keep_ghost, verus_spec(
        ensures final(ready)@ == if self.phase() is Ready {
            old(ready)@.push(index)
        } else { old(ready)@ },
    ))]
    pub(super) fn append_if_ready(&self, index: usize, ready: &mut Vec<usize>) {
        if matches!(self.state, TaskState::Ready) {
            ready.push(index);
        }
    }

    /// Records a completed predecessor and appends the successor's index if it became ready.
    ///
    /// # Errors
    ///
    /// Returns an error for a decrement at zero or a terminal successor whose last parent finished.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).valid_step(*old(self)), final(self).live() == old(self).live(),
            final(self).budget() == old(self).budget(),
            final(self).unfinished() == if old(self).unfinished() == 0 { 0 }
                else { old(self).unfinished() - 1 },
            if old(self).unfinished() == 1 && old(self).phase() is Pending {
                &&& result.is_ok()
                &&& final(self).phase() is Ready
                &&& final(ready)@ == old(ready)@.push(index)
            } else {
                &&& final(self).phase() == old(self).phase()
                &&& final(ready)@ == old(ready)@
            },
            matches!(result, Err(TransitionError::NoUnfinishedParents))
                == (old(self).unfinished() == 0),
            matches!(result, Err(TransitionError::TerminalSuccessor))
                == (old(self).unfinished() == 1 && old(self).terminal()),
    ))]
    pub(super) fn finish_parent(
        &mut self,
        index: usize,
        ready: &mut Vec<usize>,
    ) -> Result<(), TransitionError> {
        if self.num_unfinished_parents == 0 {
            return Err(TransitionError::NoUnfinishedParents);
        }
        self.num_unfinished_parents -= 1;
        if self.num_unfinished_parents != 0 {
            return Ok(());
        }
        if self.state.is_terminal() {
            return Err(TransitionError::TerminalSuccessor);
        }
        self.state = TaskState::Ready;
        ready.push(index);
        Ok(())
    }

    /// # Errors
    ///
    /// Rejects a terminal, pending, or full task.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        ensures result.is_ok() == self.registrable(),
            matches!(result, Err(TransitionError::AlreadyTerminated(_))) == self.terminal(),
    ))]
    pub(super) fn ensure_registrable(&self) -> Result<(), TransitionError> {
        if self.state.is_terminal() {
            return Err(TransitionError::AlreadyTerminated(self.state.clone()));
        }
        if !matches!(self.state, TaskState::Ready | TaskState::Running) {
            return Err(TransitionError::NotReady);
        }
        if self.instance_ids.len() >= self.max_num_instances {
            return Err(TransitionError::InstanceLimitExceeded);
        }
        Ok(())
    }

    /// Registers an instance admitted under the same task lock.
    #[cfg_attr(verus_keep_ghost, verus_spec(
        requires old(self).valid(), old(self).registrable(),
        ensures final(self).instance_step(*old(self)), final(self).phase() is Running,
            final(self).budget() == old(self).budget(),
            final(self).live() == old(self).live().insert(instance_id),
    ))]
    pub(super) fn add_task_instance(&mut self, instance_id: TaskInstanceId) {
        self.instance_ids.insert(instance_id);
        self.state = TaskState::Running;
    }

    /// # Errors
    ///
    /// Forwards [`Self::ensure_registrable`]'s errors.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self)), final(self).budget() == old(self).budget(),
            result.is_ok() == old(self).registrable(),
            matches!(result, Err(TransitionError::AlreadyTerminated(_))) == old(self).terminal(),
            result.is_err() ==> *final(self) == *old(self),
            result.is_ok() ==> final(self).phase() is Running && final(self).live()
                == old(self).live().insert(instance_id),
    ))]
    pub(super) fn register_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
    ) -> Result<(), TransitionError> {
        self.ensure_registrable()?;
        self.add_task_instance(instance_id);
        Ok(())
    }

    /// Removes the reported instance before checking whether its task still accepts reports.
    ///
    /// # Errors
    ///
    /// Rejects an unknown instance or a task that is no longer running.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self)), final(self).budget() == old(self).budget(),
            final(self).live()
                == old(self).live().remove(instance_id), final(self).phase() == old(self).phase(),
            result.is_ok()
                == (old(self).live().contains(instance_id) && old(self).phase() is Running),
            matches!(result, Err(TransitionError::InvalidInstanceId))
                == !old(self).live().contains(instance_id),
    ))]
    fn remove_reporting_instance(
        &mut self,
        instance_id: TaskInstanceId,
    ) -> Result<(), TransitionError> {
        if !self.instance_ids.remove(&instance_id) {
            return Err(TransitionError::InvalidInstanceId);
        }
        if self.state.is_terminal() {
            return Err(TransitionError::AlreadyTerminated(self.state.clone()));
        }
        if !matches!(self.state, TaskState::Running) {
            return Err(TransitionError::NotRunning);
        }
        Ok(())
    }

    /// # Errors
    ///
    /// Forwards [`Self::remove_reporting_instance`]'s errors.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self)), final(self).budget() == old(self).budget(),
            final(self).live() == old(self).live().remove(instance_id),
            result.is_ok()
                == (old(self).live().contains(instance_id) && old(self).phase() is Running),
            matches!(result, Err(TransitionError::InvalidInstanceId))
                == !old(self).live().contains(instance_id),
            result.is_ok() ==> final(self).phase() is Succeeded,
            result.is_err() ==> final(self).phase() == old(self).phase(),
    ))]
    pub(super) fn succeed_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
    ) -> Result<(), TransitionError> {
        self.remove_reporting_instance(instance_id)?;
        self.state = TaskState::Succeeded;
        Ok(())
    }

    /// # Errors
    ///
    /// Forwards [`Self::remove_reporting_instance`]'s errors.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self)),
            final(self).live() == old(self).live().remove(instance_id),
            result.is_ok()
                == (old(self).live().contains(instance_id) && old(self).phase() is Running),
            matches!(result, Err(TransitionError::InvalidInstanceId))
                == !old(self).live().contains(instance_id),
            result.is_err() ==> final(self).phase()
                == old(self).phase() && final(self).budget() == old(self).budget(),
            result.is_ok() && old(self).budget() == 0
                ==> final(self).phase() == TaskState::Failed(error_message),
            result.is_ok() && old(self).budget() > 0
                ==> final(self).budget() + 1 == old(self).budget()
                && final(self).phase() == if final(self).live().is_empty() {
                    TaskState::Ready
                } else { TaskState::Running },
    ))]
    pub(super) fn fail_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
        error_message: String,
    ) -> Result<(), TransitionError> {
        self.remove_reporting_instance(instance_id)?;
        if self.retries_left != 0 {
            self.retries_left -= 1;
            self.state = if self.instance_ids.is_empty() {
                TaskState::Ready
            } else {
                TaskState::Running
            };
        } else {
            self.state = TaskState::Failed(error_message);
        }
        Ok(())
    }

    /// # Returns
    ///
    /// Whether the GC removed a live instance. Removing the last instance of a running task
    /// makes it ready.
    #[cfg_attr(verus_keep_ghost, verus_spec(removed =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self)), final(self).budget() == old(self).budget(),
            removed == old(self).live().contains(instance_id),
            final(self).live() == old(self).live().remove(instance_id),
            final(self).phase()
                == if removed && old(self).phase() is Running && final(self).live().is_empty() {
                TaskState::Ready
            } else { old(self).phase() },
    ))]
    pub(super) fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> bool {
        let existed = self.instance_ids.remove(&instance_id);
        if existed && matches!(self.state, TaskState::Running) && self.instance_ids.is_empty() {
            self.state = TaskState::Ready;
        }
        existed
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self)), final(self).budget() == old(self).budget(),
            final(self).live() == old(self).live(),
            final(self).phase()
                == if old(self).terminal() { old(self).phase() } else { TaskState::Cancelled },
    ))]
    pub(super) fn cancel_non_terminal(&mut self) {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }
}
