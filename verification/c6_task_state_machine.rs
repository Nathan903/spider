//! A Verus model of the task state machine of spider-storage's task control blocks, proving
//! invariant C6 of `notionsdoc.md` §7.2:
//!
//! > Task state machine, and one success per task. `Pending → Ready → Running →
//! > Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal
//! > task accepts no new instance, and an unknown instance is rejected.
//!
//! Verify with `verus verification/c6_task_state_machine.rs`.
//!
//! ## Modelled code
//!
//! [`TaskControlBlockModel`] transcribes the state-relevant code of
//! `components/spider-storage/src/cache/task.rs`, one method per method:
//!
//! * [`TaskControlBlockModel::new`]: the initial state of `SharedTaskControlBlock::create`
//!   and `SharedTerminationTaskControlBlock::create`, which agree once a termination task
//!   is treated as a task with no parents. Includes the `InstancePool` capacity clamp
//!   `max(n, 1)`.
//! * [`TaskControlBlockModel::ensure_registrable`], [`TaskControlBlockModel::register_task_instance`],
//!   [`TaskControlBlockModel::succeed_task_instance`], [`TaskControlBlockModel::admit_success`],
//!   [`TaskControlBlockModel::fail_task_instance`], [`TaskControlBlockModel::force_remove_task_instance`],
//!   [`TaskControlBlockModel::cancel_non_terminal`]: the same-named `TaskControlBlockBase`
//!   methods, including their check order and their partial effects (a success or failure
//!   report removes a live instance from the pool even when a later check fails, §8.5).
//! * [`TaskControlBlockModel::succeed_task_instance_with_outputs`] and
//!   [`TaskControlBlockModel::admit_task_instance_success`]: the output-count checks of the
//!   `SharedTaskControlBlock` wrappers.
//! * [`TaskControlBlockModel::parent_succeeded`]: the per-successor update inside
//!   `SharedTaskControlBlock::succeed_task_instance` (decrement the child's unfinished
//!   parents; at zero, reject a terminal successor and otherwise move it to `Ready`).
//!
//! `SharedTaskControlBlock::reset` has no counterpart: the proof assumes it never runs.
//! The message payload of `TaskState::Failed` is dropped; it carries no state-machine
//! meaning.
//!
//! ## What the contracts prove, clause by clause
//!
//! * Edges: every mutating method ensures `edge_or_same(old(self).state, self.state)`,
//!   where `edge` permits exactly `Pending → Ready`, `Ready → Running`, `Running →
//!   Running`, `Running → Ready`, `Running → Succeeded`, `Running → Failed`, and `→
//!   Cancelled` from any non-terminal state.
//! * Terminal states are final: every mutating method ensures `old(self).state.is_terminal()
//!   ==> self.state == old(self).state`.
//! * A terminal task accepts no new instance: `register_task_instance` ensures that a
//!   terminal task rejects with `TaskAlreadyTerminated`.
//! * An unknown instance is rejected: `succeed_task_instance`, `fail_task_instance` and
//!   `admit_success` ensure rejection with `InvalidTaskInstanceId` when the id is not in
//!   the instance pool.
//! * One success per task: `succeed_task_instance` succeeds only from `Running`, ends in
//!   the terminal `Succeeded`, and consumes the reporting instance; terminal finality then
//!   rejects every later success report, by `InvalidTaskInstanceId` for the consumed
//!   instance and by `TaskAlreadyTerminated` for any surviving one.
//!
//! ## Assumptions the model does not prove
//!
//! * Mutual exclusion: the real code runs every operation under the task's
//!   `tokio::sync::Mutex` (§8.5); the model gives each method exclusive `&mut self`.
//! * Between the registrability checks and the instance add, the real
//!   `register_task_instance` awaits `fetch_inputs`, whose failure leaves the block
//!   unchanged; the model's error contract covers that outcome without modelling I/O.
//! * The steps after `Running → Succeeded` in the real shared success path (output-slot
//!   writes, test hooks) fail only through internal errors, which poison the service
//!   (§9.6); they are outside this model. Output write-once is C8, not C6.
//! * Cross-task discipline (each child is decremented exactly once per parent success) is
//!   C7's claim, not C6's; `parent_succeeded` keeps the code's own
//!   `TaskGraphCorrupted` rejections for the cases where that discipline would fail.

use std::collections::HashSet;

use vstd::prelude::*;

verus! {

/// The states of C6's task state machine. Mirrors `spider_core::task::TaskState`, dropping
/// the message payload of `TaskState::Failed`, which has no state-machine meaning.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl TaskState {
    /// The terminal states: `Succeeded`, `Failed` and `Cancelled`.
    pub closed spec fn is_terminal(self) -> bool {
        matches!(self, TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled)
    }

    /// Mirrors `TaskState::is_terminal`.
    fn is_terminal_exec(&self) -> (b: bool)
        ensures
            b == (*self).is_terminal(),
    {
        matches!(self, TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled)
    }
}

/// The initial state of a task: `Ready` without parents, else `Pending` (§8.5).
pub closed spec fn initial_state(num_parents: nat) -> TaskState {
    if num_parents == 0 {
        TaskState::Ready
    } else {
        TaskState::Pending
    }
}

/// The state moves C6 permits: `Pending → Ready` when the last parent succeeds, `Ready →
/// Running` on registration, `Running → Succeeded` or `Running → Failed` on a report,
/// `Running → Ready` on a retry or when the instance pool drops the last live instance,
/// and `→ Cancelled` from any non-terminal state. `Running → Running` covers a
/// re-registration or a retried failure while other instances stay live.
pub closed spec fn edge(from: TaskState, to: TaskState) -> bool {
    match (from, to) {
        (TaskState::Pending, TaskState::Ready) => true,
        (TaskState::Ready, TaskState::Running) => true,
        (TaskState::Running, TaskState::Running) => true,
        (TaskState::Running, TaskState::Ready) => true,
        (TaskState::Running, TaskState::Succeeded) => true,
        (TaskState::Running, TaskState::Failed) => true,
        (_, TaskState::Cancelled) => !from.is_terminal(),
        _ => false,
    }
}

/// An operation either leaves the task's state in place or moves it along an `edge`.
pub closed spec fn edge_or_same(from: TaskState, to: TaskState) -> bool {
    from == to || edge(from, to)
}

/// The rejections that the task checks can produce, mirroring the `CacheError` variants
/// that the modelled code returns (`StaleStateError`, the `InternalError` state checks,
/// `ReportRejection::OutputsLengthMismatch`, and `InternalError::TaskGraphCorrupted`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskError {
    InvalidTaskInstanceId,
    TaskAlreadyTerminated,
    TaskInstanceLimitExceeded,
    OutputsLengthMismatch,
    TaskNotReady,
    TaskNotRunning,
    TaskGraphCorrupted,
}

/// A sequential model of `TaskControlBlockBase`, plus the unfinished-parent count of
/// `TaskControlBlock`. The task's `tokio::sync::Mutex` serializes every operation, so an
/// exclusive `&mut self` models each locked section.
pub struct TaskControlBlockModel {
    state: TaskState,
    instance_pool: HashSet<u64>,
    max_num_instances: usize,
    max_num_retry: usize,
    retry_count: usize,
    num_parents: usize,
    num_unfinished_parents: usize,
    num_outputs: usize,
}

impl TaskControlBlockModel {
    /// Structural invariants that every operation preserves: the pool stays within the
    /// instance limit, the retry count stays within the retry limit, and a task with
    /// unfinished parents is `Pending` or terminal while a `Pending` task has unfinished
    /// parents.
    pub closed spec fn wf(&self) -> bool {
        &&& self.max_num_instances >= 1
        &&& self.instance_pool@.finite()
        &&& self.instance_pool@.len() <= self.max_num_instances as int
        &&& self.retry_count <= self.max_num_retry
        &&& self.num_unfinished_parents <= self.num_parents
        &&& matches!(self.state, TaskState::Pending) ==> self.num_unfinished_parents > 0
        &&& self.num_unfinished_parents > 0 ==> (matches!(self.state, TaskState::Pending)
            || self.state.is_terminal())
    }

    /// The whole control block except the state and the instance pool, for rejection
    /// contracts that must leave the bookkeeping untouched.
    pub closed spec fn same_bookkeeping(&self, old: &Self) -> bool {
        &&& self.retry_count == old.retry_count
        &&& self.num_unfinished_parents == old.num_unfinished_parents
    }

    /// Models the construction of `SharedTaskControlBlock` and, with `num_parents == 0`,
    /// of `SharedTerminationTaskControlBlock`, whose task also starts `Ready`.
    fn new(
        num_parents: usize,
        max_num_instances: usize,
        max_num_retry: usize,
        num_outputs: usize,
    ) -> (tcb: Self)
        ensures
            tcb.wf(),
            tcb.state == initial_state(num_parents as nat),
            tcb.instance_pool@ == Set::<u64>::empty(),
            tcb.retry_count == max_num_retry,
            tcb.num_parents == num_parents,
            tcb.num_unfinished_parents == num_parents,
            tcb.num_outputs == num_outputs,
    {
        TaskControlBlockModel {
            state: if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            },
            instance_pool: HashSet::new(),
            max_num_instances: if max_num_instances == 0 {
                1
            } else {
                max_num_instances
            },
            max_num_retry,
            retry_count: max_num_retry,
            num_parents,
            num_unfinished_parents: num_parents,
            num_outputs,
        }
    }

    /// Mirrors `TaskControlBlockBase::ensure_registrable`: terminal first, then
    /// non-`Ready`/non-`Running`, then the instance limit.
    fn ensure_registrable(&self) -> (r: Result<(), TaskError>)
        requires
            self.wf(),
        ensures
            match r {
                Ok(()) => {
                    &&& matches!(self.state, TaskState::Ready | TaskState::Running)
                    &&& self.instance_pool@.len() < self.max_num_instances as int
                },
                Err(e) => {
                    &&& matches!(e, TaskError::TaskAlreadyTerminated)
                        == self.state.is_terminal()
                    &&& (matches!(e, TaskError::TaskNotReady) ==> matches!(
                        self.state,
                        TaskState::Pending
                    ))
                    &&& (matches!(e, TaskError::TaskInstanceLimitExceeded) ==> {
                        &&& !self.state.is_terminal()
                        &&& matches!(self.state, TaskState::Ready | TaskState::Running)
                        &&& self.instance_pool@.len() >= self.max_num_instances as int
                    })
                    &&& (matches!(e, TaskError::TaskAlreadyTerminated) || matches!(
                        e,
                        TaskError::TaskNotReady
                    ) || matches!(e, TaskError::TaskInstanceLimitExceeded))
                },
            },
    {
        if self.state.is_terminal_exec() {
            return Err(TaskError::TaskAlreadyTerminated);
        }
        if !matches!(self.state, TaskState::Ready | TaskState::Running) {
            return Err(TaskError::TaskNotReady);
        }
        if self.instance_pool.len() >= self.max_num_instances {
            return Err(TaskError::TaskInstanceLimitExceeded);
        }
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::register_task_instance`: a well-formed block admits a
    /// new instance only from `Ready` or `Running`, moving to `Running`.
    fn register_task_instance(&mut self, instance_id: u64) -> (r: Result<(), TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            final(self).same_bookkeeping(old(self)),
            old(self).state.is_terminal() ==> matches!(r, Err(TaskError::TaskAlreadyTerminated)),
            match r {
                Ok(()) => {
                    &&& matches!(old(self).state, TaskState::Ready | TaskState::Running)
                    &&& final(self).state == TaskState::Running
                    &&& old(self).instance_pool@.len() < old(self).max_num_instances as int
                    &&& final(self).instance_pool@ == old(self).instance_pool@.insert(instance_id)
                },
                Err(e) => {
                    &&& final(self).state == old(self).state
                    &&& final(self).instance_pool@ == old(self).instance_pool@
                    &&& (matches!(e, TaskError::TaskNotReady) ==> matches!(
                        old(self).state,
                        TaskState::Pending
                    ))
                    &&& (matches!(e, TaskError::TaskInstanceLimitExceeded)
                        ==> old(self).instance_pool@.len() >= old(self).max_num_instances as int)
                },
            },
    {
        self.ensure_registrable()?;
        self.instance_pool.insert(instance_id);
        self.state = TaskState::Running;
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::succeed_task_instance`, including its partial effect:
    /// the reporting instance leaves the pool even when a later check rejects the report
    /// (§8.5).
    fn succeed_task_instance(&mut self, instance_id: u64) -> (r: Result<(), TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            final(self).same_bookkeeping(old(self)),
            old(self).state.is_terminal() ==> final(self).state == old(self).state,
            r.is_err() ==> final(self).state == old(self).state,
            final(self).instance_pool@ == old(self).instance_pool@.remove(instance_id),
            !old(self).instance_pool@.contains(instance_id) ==> matches!(
                r,
                Err(TaskError::InvalidTaskInstanceId)
            ),
            old(self).instance_pool@.contains(instance_id) && old(self).state.is_terminal()
                ==> matches!(r, Err(TaskError::TaskAlreadyTerminated)),
            old(self).instance_pool@.contains(instance_id) && !old(self).state.is_terminal()
                && !matches!(old(self).state, TaskState::Running) ==> matches!(
                r,
                Err(TaskError::TaskNotRunning)
            ),
            r.is_ok() ==> {
                &&& matches!(old(self).state, TaskState::Running)
                &&& old(self).instance_pool@.contains(instance_id)
                &&& final(self).state == TaskState::Succeeded
            },
    {
        if !self.instance_pool.remove(&instance_id) {
            return Err(TaskError::InvalidTaskInstanceId);
        }
        if self.state.is_terminal_exec() {
            return Err(TaskError::TaskAlreadyTerminated);
        }
        if !matches!(self.state, TaskState::Running) {
            return Err(TaskError::TaskNotRunning);
        }
        self.state = TaskState::Succeeded;
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::admit_success`: the same checks as
    /// `succeed_task_instance`, but without the `Running → Succeeded` move; a live instance
    /// is still removed when the task has already terminated.
    fn admit_success(&mut self, instance_id: u64) -> (r: Result<(), TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).state == old(self).state,
            final(self).same_bookkeeping(old(self)),
            !old(self).instance_pool@.contains(instance_id) ==> {
                &&& matches!(r, Err(TaskError::InvalidTaskInstanceId))
                &&& final(self).instance_pool@ == old(self).instance_pool@
            },
            match r {
                Ok(()) => {
                    &&& old(self).instance_pool@.contains(instance_id)
                    &&& matches!(old(self).state, TaskState::Running)
                    &&& final(self).instance_pool@ == old(self).instance_pool@
                },
                Err(TaskError::TaskAlreadyTerminated) => {
                    &&& old(self).instance_pool@.contains(instance_id)
                    &&& old(self).state.is_terminal()
                    &&& final(self).instance_pool@ == old(self).instance_pool@.remove(instance_id)
                },
                Err(TaskError::TaskNotRunning) => {
                    &&& old(self).instance_pool@.contains(instance_id)
                    &&& !old(self).state.is_terminal()
                    &&& !matches!(old(self).state, TaskState::Running)
                    &&& final(self).instance_pool@ == old(self).instance_pool@
                },
                Err(TaskError::InvalidTaskInstanceId) => true,
                Err(_) => false,
            },
    {
        if !self.instance_pool.contains(&instance_id) {
            return Err(TaskError::InvalidTaskInstanceId);
        }
        if self.state.is_terminal_exec() {
            self.instance_pool.remove(&instance_id);
            return Err(TaskError::TaskAlreadyTerminated);
        }
        if !matches!(self.state, TaskState::Running) {
            return Err(TaskError::TaskNotRunning);
        }
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::fail_task_instance`: consumes one retry if any is
    /// left, moving `Running → Ready` when no other instance is live and staying `Running`
    /// otherwise; with no retry left the task moves `Running → Failed`.
    fn fail_task_instance(&mut self, instance_id: u64) -> (r: Result<TaskState, TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            old(self).state.is_terminal() ==> final(self).state == old(self).state,
            r.is_err() ==> final(self).state == old(self).state,
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            final(self).instance_pool@ == old(self).instance_pool@.remove(instance_id),
            !old(self).instance_pool@.contains(instance_id) ==> matches!(
                r,
                Err(TaskError::InvalidTaskInstanceId)
            ),
            match r {
                Ok(new_state) => {
                    &&& new_state == final(self).state
                    &&& matches!(old(self).state, TaskState::Running)
                    &&& old(self).instance_pool@.contains(instance_id)
                    &&& (matches!(new_state, TaskState::Failed) <==> old(self).retry_count == 0)
                    &&& (matches!(new_state, TaskState::Ready) ==> {
                        &&& old(self).retry_count > 0
                        &&& final(self).instance_pool@.is_empty()
                    })
                    &&& (matches!(new_state, TaskState::Running) ==> {
                        &&& old(self).retry_count > 0
                        &&& !final(self).instance_pool@.is_empty()
                    })
                    &&& (old(self).retry_count > 0 ==> final(self).retry_count == old(self).retry_count
                        - 1)
                },
                Err(_) => final(self).retry_count == old(self).retry_count,
            },
    {
        if !self.instance_pool.remove(&instance_id) {
            return Err(TaskError::InvalidTaskInstanceId);
        }
        if self.state.is_terminal_exec() {
            return Err(TaskError::TaskAlreadyTerminated);
        }
        if !matches!(self.state, TaskState::Running) {
            return Err(TaskError::TaskNotRunning);
        }
        if self.retry_count != 0 {
            self.retry_count -= 1;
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

    /// Mirrors `TaskControlBlockBase::force_remove_task_instance`: the instance pool's
    /// timeout cleanup, which moves the task `Running → Ready` only when the removed
    /// instance was its last live one.
    fn force_remove_task_instance(&mut self, instance_id: u64) -> (r: bool)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            final(self).same_bookkeeping(old(self)),
            old(self).state.is_terminal() ==> final(self).state == old(self).state,
            r == old(self).instance_pool@.contains(instance_id),
            final(self).instance_pool@ == old(self).instance_pool@.remove(instance_id),
            (final(self).state == TaskState::Ready && !matches!(
                old(self).state,
                TaskState::Ready
            )) ==> {
                &&& matches!(old(self).state, TaskState::Running)
                &&& r
                &&& final(self).instance_pool@.is_empty()
            },
    {
        let existed = self.instance_pool.remove(&instance_id);
        if existed && matches!(self.state, TaskState::Running) && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
        }
        existed
    }

    /// Mirrors `TaskControlBlockBase::cancel_non_terminal`.
    fn cancel_non_terminal(&mut self)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            final(self).same_bookkeeping(old(self)),
            final(self).instance_pool@ == old(self).instance_pool@,
            old(self).state.is_terminal() ==> final(self).state == old(self).state,
            !old(self).state.is_terminal() ==> final(self).state == TaskState::Cancelled,
    {
        if !self.state.is_terminal_exec() {
            self.state = TaskState::Cancelled;
        }
    }

    /// Models the state-machine part of `SharedTaskControlBlock::succeed_task_instance`:
    /// the output-count check runs before any mutation, and a matching count falls through
    /// to `succeed_task_instance`. The output writes and hook calls that the real method
    /// runs after the state move are outside this model.
    fn succeed_task_instance_with_outputs(
        &mut self,
        instance_id: u64,
        num_task_outputs: usize,
    ) -> (r: Result<(), TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            old(self).state.is_terminal() ==> final(self).state == old(self).state,
            num_task_outputs != old(self).num_outputs ==> {
                &&& matches!(r, Err(TaskError::OutputsLengthMismatch))
                &&& final(self).state == old(self).state
                &&& final(self).instance_pool@ == old(self).instance_pool@
                &&& final(self).same_bookkeeping(old(self))
            },
            num_task_outputs == old(self).num_outputs ==> {
                &&& (!old(self).instance_pool@.contains(instance_id) ==> matches!(
                    r,
                    Err(TaskError::InvalidTaskInstanceId)
                ))
                &&& (r.is_ok() ==> {
                    &&& matches!(old(self).state, TaskState::Running)
                    &&& final(self).state == TaskState::Succeeded
                    &&& final(self).instance_pool@ == old(self).instance_pool@.remove(instance_id)
                })
            },
    {
        if num_task_outputs != self.num_outputs {
            return Err(TaskError::OutputsLengthMismatch);
        }
        self.succeed_task_instance(instance_id)
    }

    /// Mirrors `SharedTaskControlBlock::admit_task_instance_success`: the output-count
    /// check runs before any pool mutation.
    fn admit_task_instance_success(
        &mut self,
        instance_id: u64,
        num_task_outputs: usize,
    ) -> (r: Result<(), TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).state == old(self).state,
            num_task_outputs != old(self).num_outputs ==> {
                &&& matches!(r, Err(TaskError::OutputsLengthMismatch))
                &&& final(self).instance_pool@ == old(self).instance_pool@
                &&& final(self).same_bookkeeping(old(self))
            },
            num_task_outputs == old(self).num_outputs
                && !old(self).instance_pool@.contains(instance_id) ==> matches!(
                r,
                Err(TaskError::InvalidTaskInstanceId)
            ),
            (num_task_outputs == old(self).num_outputs && r.is_ok()) ==> {
                &&& old(self).instance_pool@.contains(instance_id)
                &&& matches!(old(self).state, TaskState::Running)
                &&& final(self).instance_pool@ == old(self).instance_pool@
            },
    {
        if num_task_outputs != self.num_outputs {
            return Err(TaskError::OutputsLengthMismatch);
        }
        self.admit_success(instance_id)
    }

    /// Models the per-successor update inside
    /// `SharedTaskControlBlock::succeed_task_instance`: one parent's completion decrements
    /// the count of unfinished parents, and on reaching zero a terminal successor is
    /// rejected (`TaskGraphCorrupted`, which the real code treats as fatal) while a live
    /// one moves `Pending → Ready`.
    fn parent_succeeded(&mut self) -> (r: Result<(), TaskError>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            edge_or_same(old(self).state, final(self).state),
            old(self).state.is_terminal() ==> final(self).state == old(self).state,
            r.is_err() ==> final(self).state == old(self).state,
            final(self).instance_pool@ == old(self).instance_pool@,
            final(self).retry_count == old(self).retry_count,
            match r {
                Ok(()) => {
                    &&& old(self).num_unfinished_parents > 0
                    &&& final(self).num_unfinished_parents == (old(self).num_unfinished_parents
                        - 1) as usize
                    &&& (final(self).num_unfinished_parents == 0 ==> {
                        &&& matches!(old(self).state, TaskState::Pending)
                        &&& final(self).state == TaskState::Ready
                    })
                    &&& (final(self).num_unfinished_parents > 0 ==> final(self).state == old(self).state)
                },
                Err(TaskError::TaskGraphCorrupted) => {
                    ||| (old(self).num_unfinished_parents == 0
                        && final(self).num_unfinished_parents == 0)
                    ||| {
                        &&& old(self).num_unfinished_parents == 1
                        &&& final(self).num_unfinished_parents == 0
                        &&& old(self).state.is_terminal()
                    }
                },
                Err(_) => false,
            },
    {
        if self.num_unfinished_parents == 0 {
            return Err(TaskError::TaskGraphCorrupted);
        }
        self.num_unfinished_parents -= 1;
        if self.num_unfinished_parents != 0 {
            return Ok(());
        }
        if self.state.is_terminal_exec() {
            return Err(TaskError::TaskGraphCorrupted);
        }
        self.state = TaskState::Ready;
        Ok(())
    }
}

fn main() {
}

} // verus!
