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
    OutputCount { expected: usize, actual: usize },
    NoUnfinishedParents,
    TerminalSuccessor,
}
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub(super) struct TaskLifecycle<PermitType = ()> {
    permit: Option<PermitType>,
    state: TaskState,
    num_unfinished_parents: usize,
    instance_ids: HashSet<TaskInstanceId>,
    max_num_instances: usize,
    retries_left: usize,
}
#[cfg(verus_keep_ghost)]
verus! {
    broadcast use vstd::std_specs::hash::group_hash_axioms;
    impl<PermitType> TaskLifecycle<PermitType> {
        pub(super) closed spec fn permit(self) -> Option<PermitType> { self.permit }
        pub(super) closed spec fn phase(self) -> TaskState { self.state }
        pub(super) closed spec fn unfinished(self) -> usize { self.num_unfinished_parents }
        pub(super) closed spec fn limit(self) -> usize { self.max_num_instances }
        pub(super) closed spec fn budget(self) -> usize { self.retries_left }
        pub(super) closed spec fn live(self) -> Set<TaskInstanceId> { self.instance_ids@ }
        closed spec fn counting_invariant(self) -> bool {
            &&& self.live().finite()
            &&& self.live().len() <= self.max_num_instances
            &&& self.num_unfinished_parents > 0 ==> self.state is Pending || self.terminal()
            &&& self.state is Pending ==> self.num_unfinished_parents > 0
        }
        pub(super) closed spec fn valid(self) -> bool {
            &&& self.counting_invariant()
            &&& self.permit.is_none() == (self.state is Succeeded)
            &&& (self.state is Pending || self.state is Ready) ==> self.live().is_empty()
            &&& self.state is Running ==> !self.live().is_empty()
        }
        pub(super) closed spec fn terminal(self) -> bool {
            self.state is Succeeded || self.state is Failed || self.state is Cancelled
        }
        pub(super) closed spec fn registrable(self) -> bool {
            (self.state is Ready || self.state is Running)
                && self.live().len() < self.max_num_instances
        }
        pub(super) closed spec fn valid_step(self, before: Self, accepted_success: bool) -> bool {
            &&& self.valid()
            &&& !accepted_success ==> self.permit == before.permit
            &&& accepted_success == (!(before.state is Succeeded) && self.state is Succeeded)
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
        pub(super) open spec fn instance_step(self, before: Self, accepted_success: bool) -> bool {
            self.valid_step(before, accepted_success)
                && self.unfinished() == before.unfinished()
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl<PermitType> TaskLifecycle<PermitType> {
    #[cfg_attr(verus_keep_ghost, verus_spec(state => ensures *state == self.phase()))]
    pub(super) const fn state(&self) -> &TaskState {
        &self.state
    }

    /// # Returns
    ///
    /// The index to publish for this lock observation, if the task is ready.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        ensures result == if self.phase() is Ready { Some(index) } else { None },
    ))]
    pub(super) const fn ready_index(&self, index: usize) -> Option<usize> {
        if matches!(self.state, TaskState::Ready) {
            Some(index)
        } else {
            None
        }
    }

    /// Records a completed predecessor.
    ///
    /// # Returns
    ///
    /// The successor's index if it became ready on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`TransitionError::NoUnfinishedParents`] if the task has no unfinished parents left.
    /// * [`TransitionError::TerminalSuccessor`] if the last parent of a terminal task finishes.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).valid_step(*old(self), false), final(self).live() == old(self).live(),
            final(self).budget() == old(self).budget(),
            final(self).unfinished() == if old(self).unfinished() == 0 { 0 }
                else { old(self).unfinished() - 1 },
            if old(self).unfinished() == 1 && old(self).phase() is Pending {
                &&& result == Ok::<_, TransitionError>(Some(index))
                &&& final(self).phase() is Ready
            } else {
                &&& final(self).phase() == old(self).phase()
                &&& result.is_ok() ==> result == Ok::<_, TransitionError>(None::<usize>)
            },
            matches!(result, Err(TransitionError::NoUnfinishedParents))
                == (old(self).unfinished() == 0),
            matches!(result, Err(TransitionError::TerminalSuccessor))
                == (old(self).unfinished() == 1 && old(self).terminal()),
    ))]
    pub(super) fn finish_parent(&mut self, index: usize) -> Result<Option<usize>, TransitionError> {
        if self.num_unfinished_parents == 0 {
            return Err(TransitionError::NoUnfinishedParents);
        }
        self.num_unfinished_parents -= 1;
        if self.num_unfinished_parents != 0 {
            return Ok(None);
        }
        if self.state.is_terminal() {
            return Err(TransitionError::TerminalSuccessor);
        }
        self.state = TaskState::Ready;
        Ok(Some(index))
    }

    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`TransitionError::AlreadyTerminated`] if the task is already terminal.
    /// * [`TransitionError::NotReady`] if the task is pending.
    /// * [`TransitionError::InstanceLimitExceeded`] if the task already has its maximum instances.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        ensures result.is_ok() == self.registrable(),
            matches!(result, Err(TransitionError::AlreadyTerminated(_))) == self.terminal(),
            self.terminal() ==>
                result == Err::<(), _>(TransitionError::AlreadyTerminated(self.phase())),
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

    /// Checks success admission before child preparation. A stale report against a terminal task
    /// consumes its surviving instance; a valid report retains it for the later write.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`TransitionError::OutputCount`] if the report has the wrong output count.
    /// * [`TransitionError::InvalidInstanceId`] if the instance is unknown.
    /// * [`TransitionError::AlreadyTerminated`] if the task has already ended.
    /// * [`TransitionError::NotRunning`] if an instance belongs to a non-running, nonterminal task.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self), false),
            final(self).phase() == old(self).phase(), final(self).permit() == old(self).permit(),
            final(self).budget() == old(self).budget(),
            result.is_ok() == (expected == actual && old(self).live().contains(instance_id)
                && old(self).phase() is Running),
            expected != actual ==> result == Err::<(), _>(TransitionError::OutputCount {
                expected, actual,
            }),
            final(self).live() == if expected == actual && old(self).terminal() {
                old(self).live().remove(instance_id)
            } else { old(self).live() },
            !matches!(result, Err(TransitionError::NotRunning)),
            expected == actual && old(self).live().contains(instance_id) && old(self).terminal()
                ==> result == Err::<(), _>(TransitionError::AlreadyTerminated(old(self).phase())),
            (result matches Err(TransitionError::InvalidInstanceId))
                == (expected == actual && !old(self).live().contains(instance_id)),
    ))]
    pub(super) fn admit_success(
        &mut self,
        instance_id: TaskInstanceId,
        expected: usize,
        actual: usize,
    ) -> Result<(), TransitionError> {
        if expected != actual {
            return Err(TransitionError::OutputCount { expected, actual });
        }
        if !self.instance_ids.contains(&instance_id) {
            return Err(TransitionError::InvalidInstanceId);
        }
        if self.state.is_terminal() {
            self.instance_ids.remove(&instance_id);
            return Err(TransitionError::AlreadyTerminated(self.state.clone()));
        }
        if !matches!(self.state, TaskState::Running) {
            return Err(TransitionError::NotRunning);
        }
        Ok(())
    }

    /// Registers an instance admitted under the same task lock.
    #[cfg_attr(verus_keep_ghost, verus_spec(
        requires old(self).valid(), old(self).registrable(),
        ensures final(self).instance_step(*old(self), false), final(self).phase() is Running,
            final(self).budget() == old(self).budget(),
            final(self).live() == old(self).live().insert(instance_id),
    ))]
    pub(super) fn add_task_instance(&mut self, instance_id: TaskInstanceId) {
        self.instance_ids.insert(instance_id);
        self.state = TaskState::Running;
    }

    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * Forwards [`Self::ensure_registrable`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self), false),
            final(self).budget() == old(self).budget(),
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

    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * Forwards [`Self::remove_reporting_instance`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self), result.is_ok()),
            final(self).budget() == old(self).budget(),
            final(self).live() == old(self).live().remove(instance_id),
            old(self).terminal() && old(self).live().contains(instance_id) ==>
                result == Err::<PermitType, _>(TransitionError::AlreadyTerminated(
                    old(self).phase(),
                )),
            !matches!(result, Err(TransitionError::NotRunning)),
            result.is_ok()
                == (old(self).live().contains(instance_id) && old(self).phase() is Running),
            matches!(result, Err(TransitionError::InvalidInstanceId))
                == !old(self).live().contains(instance_id),
            result matches Ok(permit) ==> old(self).permit() == Some(permit),
            result.is_ok() ==> final(self).phase() is Succeeded,
            result.is_err() ==> final(self).phase() == old(self).phase(),
    ))]
    pub(super) fn succeed_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
    ) -> Result<PermitType, TransitionError> {
        self.remove_reporting_instance(instance_id)?;
        self.state = TaskState::Succeeded;
        Ok(self
            .permit
            .take()
            .expect("a running task must have its completion permit"))
    }

    /// Accepts a regular task success only after checking the number of supplied outputs.
    ///
    /// # Returns
    ///
    /// The task's completion permit on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`TransitionError::OutputCount`] if the expected and actual output counts differ.
    /// * Forwards [`Self::succeed_task_instance`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures
            final(self).instance_step(*old(self), result.is_ok()),
            result.is_ok() == (expected == actual && old(self).live().contains(instance_id)
                && old(self).phase() is Running),
            result matches Ok(permit) ==> old(self).permit() == Some(permit)
                && final(self).permit().is_none() && final(self).phase() is Succeeded,
            expected != actual ==> *final(self) == *old(self)
                && result == Err::<PermitType, _>(TransitionError::OutputCount {
                    expected, actual,
                }),
            expected == actual ==> final(self).live() == old(self).live().remove(instance_id),
            result.is_err() ==> final(self).phase() == old(self).phase(),
            final(self).budget() == old(self).budget(),
    ))]
    pub(super) fn succeed_with_outputs(
        &mut self,
        instance_id: TaskInstanceId,
        expected: usize,
        actual: usize,
    ) -> Result<PermitType, TransitionError> {
        if expected != actual {
            return Err(TransitionError::OutputCount { expected, actual });
        }
        self.succeed_task_instance(instance_id)
    }

    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * Forwards [`Self::remove_reporting_instance`]'s return values on failure.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self), false),
            final(self).live() == old(self).live().remove(instance_id),
            old(self).terminal() && old(self).live().contains(instance_id) ==>
                result == Err::<(), _>(TransitionError::AlreadyTerminated(old(self).phase())),
            !matches!(result, Err(TransitionError::NotRunning)),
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
    /// Whether the GC removed a live instance. Removing the last instance of a running task makes
    /// it ready.
    #[cfg_attr(verus_keep_ghost, verus_spec(removed =>
        requires old(self).valid(),
        ensures final(self).instance_step(*old(self), false),
            final(self).budget() == old(self).budget(),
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
        ensures final(self).instance_step(*old(self), false),
            final(self).budget() == old(self).budget(),
            final(self).live() == old(self).live(),
            final(self).phase()
                == if old(self).terminal() { old(self).phase() } else { TaskState::Cancelled },
    ))]
    pub(super) fn cancel_non_terminal(&mut self) {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }

    /// Removes the reported instance before checking whether its task still accepts reports.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`TransitionError::InvalidInstanceId`] if the instance is not reporting.
    /// * [`TransitionError::AlreadyTerminated`] if the task is already terminal.
    /// * [`TransitionError::NotRunning`] if the task is not running.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires old(self).valid(),
        ensures final(self).counting_invariant(), final(self).permit() == old(self).permit(),
            final(self).unfinished() == old(self).unfinished(),
            final(self).limit() == old(self).limit(), final(self).budget() == old(self).budget(),
            result.is_err() ==> final(self).valid(),
            old(self).terminal() && old(self).live().contains(instance_id) ==>
                result == Err::<(), _>(TransitionError::AlreadyTerminated(old(self).phase())),
            !matches!(result, Err(TransitionError::NotRunning)),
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
}

/// Creates an instance-free task.
///
/// # Type Parameters
///
/// * `PermitType` - The completion permit the task carries until it succeeds.
///
/// # Returns
///
/// An instance-free task, ready if it has no parents.
#[cfg_attr(verus_keep_ghost, verus_spec(task =>
    ensures task.valid(), task.permit() == Some(permit),
        task.live() == Set::<TaskInstanceId>::empty(),
        task.limit() == if max_num_instances == 0 { 1 } else { max_num_instances },
        task.budget() == max_retries, task.unfinished() == num_parents,
        task.phase() == if num_parents == 0 { TaskState::Ready } else { TaskState::Pending },
))]
pub(super) fn new<PermitType>(
    num_parents: usize,
    max_num_instances: usize,
    max_retries: usize,
    permit: PermitType,
) -> TaskLifecycle<PermitType> {
    TaskLifecycle {
        permit: Some(permit),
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

#[cfg(verus_keep_ghost)]
verus! {
/// Counts accepted successes across arbitrary finite interleavings on one serialized task. Each
/// production transition establishes `valid_step`; only a successful success report sets its
/// `accepted_success` flag.
proof fn success_history<PermitType>(states: Seq<TaskLifecycle<PermitType>>, accepted: Seq<bool>)
    requires
        states.len() == accepted.len() + 1,
        forall|i: int| 0 <= i < accepted.len() ==>
            states[i + 1].valid_step(states[i], #[trigger] accepted[i]),
    ensures
        accepted.filter(|b: bool| b).len() == if !(states.first().phase() is Succeeded)
            && states.last().phase() is Succeeded { 1int } else { 0 },
        states.first().terminal() ==> states.last().phase() == states.first().phase(),
    decreases accepted.len(),
{
    if accepted.len() > 0 {
        let n = accepted.len() - 1;
        success_history(states.drop_last(), accepted.drop_last());
        assert(states.last().valid_step(states[n], accepted[n]));
        assert(accepted.drop_last().push(accepted[n]) =~= accepted);
        accepted.drop_last().lemma_filter_len_push(|b: bool| b, accepted[n]);
    }
}
}
