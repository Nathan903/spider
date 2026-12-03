//! Machine-checked proof of invariant C6 in `notionsdoc.md` section 7.2.
//!
//! The executable code below is a transcription of the pure state machine in
//! `components/spider-storage/src/cache/task.rs`:
//!
//! * `TaskState` mirrors `spider_core::task::TaskState`; the `Failed` message is dropped.
//! * `InstancePool`, `RetryCounter` and `TaskControlBlockBase` mirror the same-named private types.
//! * `TaskControlBlock::on_parent_succeeded` mirrors the child update inside
//!   `SharedTaskControlBlock::succeed_task_instance`.
//!
//! `SharedTaskControlBlock::reset` is excluded by assumption: it would move a terminal task back
//! to a non-terminal state and clear its outputs.
//!
//! Error payloads that do not affect the state machine are dropped:
//! `InternalError::TaskGraphCorrupted(String)` loses its detail and `TaskState::Failed(String)` its
//! message.
//!
//! Verify with:
//!
//! ```text
//! verus verification/c6_task_state_machine.rs
//! ```
//!
//! The specification side defines one transition relation, `step`, and every executable operation
//! is proved to implement it (`base_model(final(self)) == base_step(old(self), op)`). The lemmas at
//! the end prove the C6 claims over that relation, including over arbitrary operation sequences.

use std::collections::HashSet;

use vstd::prelude::*;
use vstd::set::axiom_set_contains_len;

verus! {

/// Mirrors `spider_core::task::TaskState`, with the `Failed` message dropped.
#[derive(Clone, Copy)]
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl TaskState {
    /// Mirrors `TaskState::is_terminal`.
    ///
    /// # Returns
    ///
    /// Whether the state is terminal.
    pub fn is_terminal(&self) -> (result: bool)
        ensures
            result == state_is_terminal(*self),
    {
        match self {
            TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => true,
            _ => false,
        }
    }
}

/// Mirror of the stale-state errors that C6's checks return, with payloads that do not affect the
/// state machine dropped where noted.
pub enum StaleStateError {
    TaskInstanceLimitExceeded,
    /// Mirrors `TaskAlreadyTerminated(TaskState)`.
    TaskAlreadyTerminated(TaskState),
    InvalidTaskInstanceId,
}

/// Mirror of the internal errors that C6's checks return. `TaskGraphCorrupted` drops its message.
pub enum InternalError {
    TaskNotRunning,
    TaskNotReady,
    TaskGraphCorrupted,
}

pub enum CacheError {
    StaleState(StaleStateError),
    Internal(InternalError),
}

/// Whether `state` is terminal.
pub open spec fn state_is_terminal(state: TaskState) -> bool {
    match state {
        TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => true,
        _ => false,
    }
}

/// Whether `state` is `Pending`.
pub open spec fn state_is_pending(state: TaskState) -> bool {
    match state {
        TaskState::Pending => true,
        _ => false,
    }
}

/// Whether `state` is `Ready`.
pub open spec fn state_is_ready(state: TaskState) -> bool {
    match state {
        TaskState::Ready => true,
        _ => false,
    }
}

/// Whether `state` is `Running`.
pub open spec fn state_is_running(state: TaskState) -> bool {
    match state {
        TaskState::Running => true,
        _ => false,
    }
}

/// Whether `state` is `Ready` or `Running`.
pub open spec fn state_is_ready_or_running(state: TaskState) -> bool {
    state_is_ready(state) || state_is_running(state)
}

/// Whether `outcome` is `Ok`.
pub open spec fn is_ok_outcome(outcome: StepOutcome) -> bool {
    match outcome {
        StepOutcome::Ok => true,
        _ => false,
    }
}

/// Whether `op` is a succeed report.
pub open spec fn is_succeed_op(op: TaskOp) -> bool {
    match op {
        TaskOp::Succeed(_) => true,
        _ => false,
    }
}

/// The spec-visible state of a `TaskControlBlockBase`.
pub struct BaseModel {
    pub state: TaskState,
    /// The view of the instance pool.
    pub pool: Set<u64>,
    /// The pool's effective instance limit (already clamped to at least 1).
    pub max_instances: nat,
    /// Retries left.
    pub retry_count: nat,
}

/// The spec-visible state of a `TaskControlBlock`.
pub struct TaskModel {
    pub base: BaseModel,
    pub num_parents: nat,
    pub num_unfinished_parents: nat,
}

/// The operations that C6's state machine is about. `AdmitSuccess` is the report pre-check,
/// `ParentSucceeded` is the child-side update performed by a parent's success.
pub enum TaskOp {
    Register(u64),
    AdmitSuccess(u64),
    Succeed(u64),
    Fail(u64),
    ForceRemove(u64),
    Cancel,
    ParentSucceeded,
}

/// The result of a spec transition, mirroring `CacheError` plus an `Ok` case.
pub enum StepOutcome {
    Ok,
    Stale(StaleStateError),
    Internal(InternalError),
}

/// The state-transition relation of `TaskControlBlockBase`, transcribed check by check from
/// `register_task_instance`, `admit_success`, `succeed_task_instance`, `fail_task_instance`,
/// `force_remove_task_instance` and `cancel_non_terminal`.
///
/// The order of the checks matches the source: for example, a succeed report removes the instance
/// before the terminal and running checks, so those errors leave the pool changed.
pub open spec fn step_base(pre: BaseModel, op: TaskOp) -> (BaseModel, StepOutcome) {
    match op {
        TaskOp::Register(instance_id) => {
            if state_is_terminal(pre.state) {
                (pre, StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(pre.state)))
            } else if state_is_pending(pre.state) {
                (pre, StepOutcome::Internal(InternalError::TaskNotReady))
            } else if pre.pool.len() >= pre.max_instances {
                (pre, StepOutcome::Stale(StaleStateError::TaskInstanceLimitExceeded))
            } else {
                (
                    BaseModel { state: TaskState::Running, pool: pre.pool.insert(instance_id), ..pre },
                    StepOutcome::Ok,
                )
            }
        },
        TaskOp::AdmitSuccess(instance_id) => {
            if !pre.pool.contains(instance_id) {
                (pre, StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId))
            } else if state_is_terminal(pre.state) {
                (
                    BaseModel { pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(pre.state)),
                )
            } else if !state_is_running(pre.state) {
                (pre, StepOutcome::Internal(InternalError::TaskNotRunning))
            } else {
                (pre, StepOutcome::Ok)
            }
        },
        TaskOp::Succeed(instance_id) => {
            if !pre.pool.contains(instance_id) {
                (pre, StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId))
            } else if state_is_terminal(pre.state) {
                (
                    BaseModel { pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(pre.state)),
                )
            } else if !state_is_running(pre.state) {
                (
                    BaseModel { pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Internal(InternalError::TaskNotRunning),
                )
            } else {
                (
                    BaseModel {
                        state: TaskState::Succeeded,
                        pool: pre.pool.remove(instance_id),
                        ..pre
                    },
                    StepOutcome::Ok,
                )
            }
        },
        TaskOp::Fail(instance_id) => {
            if !pre.pool.contains(instance_id) {
                (pre, StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId))
            } else if state_is_terminal(pre.state) {
                (
                    BaseModel { pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(pre.state)),
                )
            } else if !state_is_running(pre.state) {
                (
                    BaseModel { pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Internal(InternalError::TaskNotRunning),
                )
            } else if pre.retry_count > 0 {
                (
                    BaseModel {
                        state: if pre.pool.remove(instance_id).is_empty() {
                            TaskState::Ready
                        } else {
                            TaskState::Running
                        },
                        pool: pre.pool.remove(instance_id),
                        retry_count: (pre.retry_count - 1) as nat,
                        ..pre
                    },
                    StepOutcome::Ok,
                )
            } else {
                (
                    BaseModel { state: TaskState::Failed, pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Ok,
                )
            }
        },
        TaskOp::ForceRemove(instance_id) => {
            if !pre.pool.contains(instance_id) {
                (pre, StepOutcome::Ok)
            } else if state_is_running(pre.state) && pre.pool.remove(instance_id).is_empty() {
                (
                    BaseModel { state: TaskState::Ready, pool: pre.pool.remove(instance_id), ..pre },
                    StepOutcome::Ok,
                )
            } else {
                (BaseModel { pool: pre.pool.remove(instance_id), ..pre }, StepOutcome::Ok)
            }
        },
        TaskOp::Cancel => {
            if state_is_terminal(pre.state) {
                (pre, StepOutcome::Ok)
            } else {
                (BaseModel { state: TaskState::Cancelled, ..pre }, StepOutcome::Ok)
            }
        },
        TaskOp::ParentSucceeded => (pre, StepOutcome::Ok),
    }
}

/// The full transition relation: base operations pass through `step_base`; `ParentSucceeded`
/// updates the unfinished-parent count and makes the child `Ready` when the count reaches zero.
pub open spec fn step(pre: TaskModel, op: TaskOp) -> (TaskModel, StepOutcome) {
    match op {
        TaskOp::ParentSucceeded => {
            if pre.num_unfinished_parents == 0 {
                (pre, StepOutcome::Internal(InternalError::TaskGraphCorrupted))
            } else if pre.num_unfinished_parents > 1 {
                (
                    TaskModel { num_unfinished_parents: (pre.num_unfinished_parents - 1) as nat, ..pre },
                    StepOutcome::Ok,
                )
            } else if state_is_terminal(pre.base.state) {
                (
                    TaskModel { num_unfinished_parents: 0, ..pre },
                    StepOutcome::Internal(InternalError::TaskGraphCorrupted),
                )
            } else {
                (
                    TaskModel {
                        base: BaseModel { state: TaskState::Ready, ..pre.base },
                        num_unfinished_parents: 0,
                        ..pre
                    },
                    StepOutcome::Ok,
                )
            }
        },
        _ => {
            let base_post = step_base(pre.base, op).0;
            (TaskModel { base: base_post, ..pre }, step_base(pre.base, op).1)
        },
    }
}

/// C6's planned edges plus the two edges the implementation has that C6's sentence does not name:
/// `Running -> Ready` when the instance pool removes the last instance of a dead execution manager,
/// and `Cancelled` from `Pending` or `Ready` (a job's cancel cancels every non-terminal task). Both
/// are documented in section 8.5. `post == pre` is the identity: rejections, and no-ops such as a
/// second register that leaves a running task running.
pub open spec fn allowed_edge(pre: TaskState, post: TaskState) -> bool {
    ||| post == pre
    ||| (state_is_pending(pre) && state_is_ready(post))
    ||| (state_is_ready(pre) && state_is_running(post))
    ||| (state_is_running(pre)
        && (state_is_ready(post) || state_is_terminal(post)))
    ||| (!state_is_terminal(pre) && post == TaskState::Cancelled)
}

/// The coupling between a non-terminal regular task's state and its unfinished-parent count. It is
/// not needed for the C6 lemmas; it is proved preserved to show the transcription matches the
/// source's intended invariants.
pub open spec fn wf(t: TaskModel) -> bool {
    &&& t.num_unfinished_parents <= t.num_parents
    &&& (!state_is_terminal(t.base.state)
        ==> (state_is_pending(t.base.state) == (t.num_unfinished_parents > 0)))
    &&& t.base.max_instances >= 1
}

/// The state of a freshly created regular task (mirrors `TaskControlBlock::create`). A termination
/// task is the case `num_parents == 0`.
pub open spec fn initial_model(
    num_parents: nat,
    max_num_instances: nat,
    max_num_retries: nat,
) -> TaskModel {
    TaskModel {
        base: BaseModel {
            state: if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            },
            pool: Set::empty(),
            max_instances: if max_num_instances == 0 { 1 } else { max_num_instances },
            retry_count: max_num_retries,
        },
        num_parents,
        num_unfinished_parents: num_parents,
    }
}

/// Runs a sequence of operations from `pre`.
pub open spec fn run(pre: TaskModel, ops: Seq<TaskOp>) -> TaskModel
    decreases ops.len(),
{
    if ops.len() == 0 {
        pre
    } else {
        run(step(pre, ops[0]).0, ops.subrange(1, ops.len() as int))
    }
}

/// Counts the operations in `ops` that report a successful succeed transition.
pub open spec fn count_successes(pre: TaskModel, ops: Seq<TaskOp>) -> nat
    decreases ops.len(),
{
    if ops.len() == 0 {
        0
    } else {
        (if is_succeed_op(ops[0]) && is_ok_outcome(step(pre, ops[0]).1) {
            1nat
        } else {
            0nat
        }) + count_successes(step(pre, ops[0]).0, ops.subrange(1, ops.len() as int))
    }
}

/// The spec view of a `TaskControlBlockBase`.
pub open spec fn base_model(base: &TaskControlBlockBase) -> BaseModel {
    BaseModel {
        state: base.state,
        pool: base.instance_pool.instance_ids@,
        max_instances: base.instance_pool.max_num_instances as nat,
        retry_count: base.retry_counter.retry_count as nat,
    }
}

/// The post-state of one base operation.
pub open spec fn base_step(pre: &TaskControlBlockBase, op: TaskOp) -> BaseModel {
    step_base(base_model(pre), op).0
}

/// The outcome of one base operation.
pub open spec fn base_step_outcome(pre: &TaskControlBlockBase, op: TaskOp) -> StepOutcome {
    step_base(base_model(pre), op).1
}

/// Whether the pool's live instance count has reached its limit.
pub open spec fn pool_is_full(pool: &InstancePool) -> bool {
    pool.instance_ids@.len() >= pool.max_num_instances as nat
}

/// The spec view of a `TaskControlBlock`.
pub open spec fn task_model(tcb: &TaskControlBlock) -> TaskModel {
    TaskModel {
        base: base_model(&tcb.base),
        num_parents: tcb.num_parents as nat,
        num_unfinished_parents: tcb.num_unfinished_parents as nat,
    }
}

/// The post-state of one operation on a `TaskControlBlock`.
pub open spec fn task_step(pre: &TaskControlBlock, op: TaskOp) -> TaskModel {
    step(task_model(pre), op).0
}

/// The outcome of one operation on a `TaskControlBlock`.
pub open spec fn task_step_outcome(pre: &TaskControlBlock, op: TaskOp) -> StepOutcome {
    step(task_model(pre), op).1
}

/// Maps a `Result<(), CacheError>` to the spec outcome.
pub open spec fn outcome_of_ok(result: Result<(), CacheError>) -> StepOutcome {
    match result {
        Result::Ok(()) => StepOutcome::Ok,
        Result::Err(CacheError::StaleState(error)) => StepOutcome::Stale(error),
        Result::Err(CacheError::Internal(error)) => StepOutcome::Internal(error),
    }
}

/// Maps a `Result<TaskState, CacheError>` to the spec outcome.
pub open spec fn outcome_of_fail(result: Result<TaskState, CacheError>) -> StepOutcome {
    match result {
        Result::Ok(_) => StepOutcome::Ok,
        Result::Err(CacheError::StaleState(error)) => StepOutcome::Stale(error),
        Result::Err(CacheError::Internal(error)) => StepOutcome::Internal(error),
    }
}

/// Whether a fail operation's returned state matches the post-state.
pub open spec fn fail_returned_state(result: Result<TaskState, CacheError>, post: BaseModel) -> bool {
    match result {
        Result::Ok(state) => state == post.state,
        Result::Err(_) => true,
    }
}

/// Mirrors `InstancePool`. `reset` is omitted: it is used only by
/// `SharedTaskControlBlock::reset`, which the proof excludes.
pub struct InstancePool {
    pub instance_ids: HashSet<u64>,
    pub max_num_instances: usize,
}

impl InstancePool {
    /// Mirrors `InstancePool::create`, including the clamp to at least one instance. The source
    /// spells the clamp as `max(max_num_instances, 1)`.
    fn create(max_num_instances: usize) -> (pool: Self)
        ensures
            pool.instance_ids@ == Set::<u64>::empty(),
            pool.max_num_instances == (if max_num_instances == 0 { 1 } else { max_num_instances }),
            pool.max_num_instances >= 1,
    {
        Self {
            instance_ids: HashSet::new(),
            max_num_instances: if max_num_instances == 0 { 1 } else { max_num_instances },
        }
    }

    /// Returns whether the number of live instances has reached the pool's limit.
    ///
    /// # Returns
    ///
    /// Whether the pool is full.
    fn is_full(&self) -> (result: bool)
        ensures
            result == (self.instance_ids@.len() >= self.max_num_instances as nat),
    {
        broadcast use vstd::std_specs::hash::group_hash_axioms;

        self.instance_ids.len() >= self.max_num_instances
    }

    /// Adds a live instance id to the pool.
    fn add(&mut self, instance_id: u64)
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.insert(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        broadcast use vstd::std_specs::hash::group_hash_axioms;

        self.instance_ids.insert(instance_id);
    }

    /// Removes an instance id from the pool.
    ///
    /// # Returns
    ///
    /// Whether the id was in the pool.
    fn remove(&mut self, instance_id: u64) -> (removed: bool)
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.remove(instance_id),
            removed == old(self).instance_ids@.contains(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        broadcast use vstd::std_specs::hash::group_hash_axioms;

        self.instance_ids.remove(&instance_id)
    }

    /// Returns whether the instance id is live in the pool.
    ///
    /// # Returns
    ///
    /// Whether the id is in the pool.
    fn contains(&self, instance_id: u64) -> (result: bool)
        ensures
            result == self.instance_ids@.contains(instance_id),
    {
        broadcast use vstd::std_specs::hash::group_hash_axioms;

        self.instance_ids.contains(&instance_id)
    }

    /// Returns whether the pool has no live instance.
    ///
    /// # Returns
    ///
    /// Whether the pool is empty.
    fn is_empty(&self) -> (result: bool)
        ensures
            result == self.instance_ids@.is_empty(),
    {
        broadcast use vstd::std_specs::hash::group_hash_axioms;

        self.instance_ids.is_empty()
    }
}

/// Mirrors `RetryCounter`. `reset` is omitted with `SharedTaskControlBlock::reset`.
pub struct RetryCounter {
    pub max_num_retries_allowed: usize,
    pub retry_count: usize,
}

impl RetryCounter {
    /// Creates a counter with `max_num_retries_allowed` retries available.
    ///
    /// # Returns
    ///
    /// The new counter.
    fn new(max_num_retries_allowed: usize) -> (counter: Self)
        ensures
            counter.max_num_retries_allowed == max_num_retries_allowed,
            counter.retry_count == max_num_retries_allowed,
    {
        Self { max_num_retries_allowed, retry_count: max_num_retries_allowed }
    }

    /// Mirrors `RetryCounter::retry`, including returning 0 without changing the count when the
    /// count is exhausted.
    fn retry(&mut self) -> (num_retries_left: usize)
        ensures
            old(self).retry_count == 0 ==> {
                &&& num_retries_left == 0
                &&& final(self).retry_count == 0
            },
            old(self).retry_count > 0 ==> {
                &&& num_retries_left == old(self).retry_count
                &&& final(self).retry_count == old(self).retry_count - 1
            },
            final(self).max_num_retries_allowed == old(self).max_num_retries_allowed,
    {
        if self.retry_count == 0 {
            return 0;
        }
        let num_retries_left = self.retry_count;
        self.retry_count -= 1;
        num_retries_left
    }
}

/// Mirrors `TaskControlBlockBase`. `tdl_context` and `timeout_policy` are omitted because no
/// state-machine operation reads them.
pub struct TaskControlBlockBase {
    pub state: TaskState,
    pub instance_pool: InstancePool,
    pub retry_counter: RetryCounter,
}

impl TaskControlBlockBase {
    /// Mirrors `TaskControlBlockBase::register_task_instance`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the instance is live in the pool, on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * Forwards [`Self::ensure_registrable`]'s return values on failure.
    fn register_task_instance(&mut self, instance_id: u64) -> (result: Result<(), CacheError>)
        ensures
            base_model(final(self)) == base_step(old(self), TaskOp::Register(instance_id)),
            outcome_of_ok(result) == base_step_outcome(old(self), TaskOp::Register(instance_id)),
    {
        let ghost pre = base_model(self);
        match self.ensure_registrable() {
            Result::Ok(()) => {
                self.add_task_instance(instance_id);
                assert(base_model(self).state == step_base(pre, TaskOp::Register(instance_id)).0.state);
                assert(base_model(self).pool == step_base(pre, TaskOp::Register(instance_id)).0.pool);
                assert(base_model(self).max_instances == step_base(pre, TaskOp::Register(instance_id)).0.max_instances);
                assert(base_model(self).retry_count == step_base(pre, TaskOp::Register(instance_id)).0.retry_count);
                assert(base_model(self) == step_base(pre, TaskOp::Register(instance_id)).0);
                Result::Ok(())
            },
            Result::Err(error) => {
                assert(base_model(self) == step_base(pre, TaskOp::Register(instance_id)).0);
                Result::Err(error)
            },
        }
    }

    /// Mirrors `TaskControlBlockBase::ensure_registrable`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when a new instance can be registered, on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is terminal.
    /// * [`InternalError::TaskNotReady`] if the task is not `Ready` or `Running`.
    /// * [`StaleStateError::TaskInstanceLimitExceeded`] if the pool is full.
    fn ensure_registrable(&self) -> (result: Result<(), CacheError>)
        ensures
            state_is_terminal(self.state) ==> result == Result::<(), CacheError>::Err(
                CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(self.state)),
            ),
            !state_is_terminal(self.state) && !state_is_ready_or_running(self.state) ==> result
                == Result::<(), CacheError>::Err(CacheError::Internal(InternalError::TaskNotReady)),
            !state_is_terminal(self.state) && state_is_ready_or_running(self.state)
                && pool_is_full(&self.instance_pool) ==> result == Result::<(), CacheError>::Err(
                CacheError::StaleState(StaleStateError::TaskInstanceLimitExceeded),
            ),
            !state_is_terminal(self.state) && state_is_ready_or_running(self.state)
                && !pool_is_full(&self.instance_pool) ==> result == Result::<(), CacheError>::Ok(()),
    {
        if self.state.is_terminal() {
            return Result::Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(
                self.state,
            )));
        }
        if !matches!(self.state, TaskState::Ready | TaskState::Running) {
            return Result::Err(CacheError::Internal(InternalError::TaskNotReady));
        }
        if self.instance_pool.is_full() {
            return Result::Err(CacheError::StaleState(
                StaleStateError::TaskInstanceLimitExceeded,
            ));
        }
        Result::Ok(())
    }

    /// Mirrors `TaskControlBlockBase::add_task_instance`.
    fn add_task_instance(&mut self, instance_id: u64)
        ensures
            final(self).state == TaskState::Running,
            final(self).instance_pool.instance_ids@ == old(
                self,
            ).instance_pool.instance_ids@.insert(instance_id),
            final(self).instance_pool.max_num_instances == old(
                self,
            ).instance_pool.max_num_instances,
            final(self).retry_counter == old(self).retry_counter,
    {
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
    }

    /// Mirrors `TaskControlBlockBase::admit_success`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the report may proceed, on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::InvalidTaskInstanceId`] if the instance is not live.
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is terminal; the instance is
    ///   removed.
    /// * [`InternalError::TaskNotRunning`] if the task is not `Running`.
    fn admit_success(&mut self, instance_id: u64) -> (result: Result<(), CacheError>)
        ensures
            base_model(final(self)) == base_step(old(self), TaskOp::AdmitSuccess(instance_id)),
            outcome_of_ok(result) == base_step_outcome(old(self), TaskOp::AdmitSuccess(instance_id)),
            final(self).instance_pool.max_num_instances == old(
                self,
            ).instance_pool.max_num_instances,
            final(self).retry_counter == old(self).retry_counter,
    {
        let ghost pre = base_model(self);
        if !self.instance_pool.contains(instance_id) {
            assert(base_model(self) == step_base(pre, TaskOp::AdmitSuccess(instance_id)).0);
            return Result::Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId));
        }
        if self.state.is_terminal() {
            self.instance_pool.remove(instance_id);
            assert(base_model(self) == step_base(pre, TaskOp::AdmitSuccess(instance_id)).0);
            return Result::Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(
                self.state,
            )));
        }
        if !matches!(self.state, TaskState::Running) {
            assert(base_model(self) == step_base(pre, TaskOp::AdmitSuccess(instance_id)).0);
            return Result::Err(CacheError::Internal(InternalError::TaskNotRunning));
        }
        assert(base_model(self) == step_base(pre, TaskOp::AdmitSuccess(instance_id)).0);
        Result::Ok(())
    }

    /// Mirrors `TaskControlBlockBase::succeed_task_instance`.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the task is `Succeeded`, on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::InvalidTaskInstanceId`] if the instance is not live.
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is terminal.
    /// * [`InternalError::TaskNotRunning`] if the task is not `Running`.
    fn succeed_task_instance(&mut self, instance_id: u64) -> (result: Result<(), CacheError>)
        ensures
            base_model(final(self)) == base_step(old(self), TaskOp::Succeed(instance_id)),
            outcome_of_ok(result) == base_step_outcome(old(self), TaskOp::Succeed(instance_id)),
            final(self).instance_pool.max_num_instances == old(
                self,
            ).instance_pool.max_num_instances,
            final(self).retry_counter == old(self).retry_counter,
    {
        let ghost pre = base_model(self);
        if !self.instance_pool.remove(instance_id) {
            assert(base_model(self).state == step_base(pre, TaskOp::Succeed(instance_id)).0.state);
            assert(base_model(self).pool == step_base(pre, TaskOp::Succeed(instance_id)).0.pool);
            assert(base_model(self).max_instances == step_base(pre, TaskOp::Succeed(instance_id)).0.max_instances);
            assert(base_model(self).retry_count == step_base(pre, TaskOp::Succeed(instance_id)).0.retry_count);
            assert(base_model(self) == step_base(pre, TaskOp::Succeed(instance_id)).0);
            return Result::Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId));
        }
        if self.state.is_terminal() {
            assert(base_model(self) == step_base(pre, TaskOp::Succeed(instance_id)).0);
            return Result::Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(
                self.state,
            )));
        }
        if !matches!(self.state, TaskState::Running) {
            assert(base_model(self) == step_base(pre, TaskOp::Succeed(instance_id)).0);
            return Result::Err(CacheError::Internal(InternalError::TaskNotRunning));
        }
        self.state = TaskState::Succeeded;
        assert(base_model(self) == step_base(pre, TaskOp::Succeed(instance_id)).0);
        Result::Ok(())
    }

    /// Mirrors `TaskControlBlockBase::fail_task_instance`; the error message is dropped.
    ///
    /// # Returns
    ///
    /// The new task state, on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`StaleStateError::InvalidTaskInstanceId`] if the instance is not live.
    /// * [`StaleStateError::TaskAlreadyTerminated`] if the task is terminal.
    /// * [`InternalError::TaskNotRunning`] if the task is not `Running`.
    fn fail_task_instance(&mut self, instance_id: u64) -> (result: Result<TaskState, CacheError>)
        ensures
            base_model(final(self)) == base_step(old(self), TaskOp::Fail(instance_id)),
            outcome_of_fail(result) == base_step_outcome(old(self), TaskOp::Fail(instance_id)),
            fail_returned_state(result, base_model(final(self))),
            final(self).instance_pool.max_num_instances == old(
                self,
            ).instance_pool.max_num_instances,
    {
        let ghost pre = base_model(self);
        if !self.instance_pool.remove(instance_id) {
            assert(base_model(self).state == step_base(pre, TaskOp::Fail(instance_id)).0.state);
            assert(base_model(self).pool == step_base(pre, TaskOp::Fail(instance_id)).0.pool);
            assert(base_model(self).max_instances == step_base(pre, TaskOp::Fail(instance_id)).0.max_instances);
            assert(base_model(self).retry_count == step_base(pre, TaskOp::Fail(instance_id)).0.retry_count);
            assert(base_model(self) == step_base(pre, TaskOp::Fail(instance_id)).0);
            return Result::Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId));
        }
        if self.state.is_terminal() {
            assert(base_model(self) == step_base(pre, TaskOp::Fail(instance_id)).0);
            return Result::Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(
                self.state,
            )));
        }
        if !matches!(self.state, TaskState::Running) {
            assert(base_model(self) == step_base(pre, TaskOp::Fail(instance_id)).0);
            return Result::Err(CacheError::Internal(InternalError::TaskNotRunning));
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
        Result::Ok(self.state)
    }

    /// Mirrors `TaskControlBlockBase::force_remove_task_instance`.
    ///
    /// # Returns
    ///
    /// Whether the instance was live and removed.
    fn force_remove_task_instance(&mut self, instance_id: u64) -> (result: bool)
        ensures
            base_model(final(self)) == base_step(old(self), TaskOp::ForceRemove(instance_id)),
            result == old(self).instance_pool.instance_ids@.contains(instance_id),
            final(self).instance_pool.max_num_instances == old(
                self,
            ).instance_pool.max_num_instances,
            final(self).retry_counter == old(self).retry_counter,
    {
        let ghost pre = base_model(self);
        let existed = self.instance_pool.remove(instance_id);
        if existed && matches!(self.state, TaskState::Running) && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
            assert(base_model(self) == step_base(pre, TaskOp::ForceRemove(instance_id)).0);
        } else {
            assert(base_model(self).state == step_base(pre, TaskOp::ForceRemove(instance_id)).0.state);
            assert(base_model(self).pool == step_base(pre, TaskOp::ForceRemove(instance_id)).0.pool);
            assert(base_model(self).max_instances == step_base(pre, TaskOp::ForceRemove(instance_id)).0.max_instances);
            assert(base_model(self).retry_count == step_base(pre, TaskOp::ForceRemove(instance_id)).0.retry_count);
            assert(base_model(self) == step_base(pre, TaskOp::ForceRemove(instance_id)).0);
        }
        existed
    }

    /// Mirrors `TaskControlBlockBase::cancel_non_terminal`.
    fn cancel_non_terminal(&mut self)
        ensures
            base_model(final(self)) == base_step(old(self), TaskOp::Cancel),
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@,
            final(self).instance_pool.max_num_instances == old(
                self,
            ).instance_pool.max_num_instances,
            final(self).retry_counter == old(self).retry_counter,
    {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }
}

/// Mirrors `TaskControlBlock` restricted to the fields the state machine reads.
pub struct TaskControlBlock {
    pub base: TaskControlBlockBase,
    pub num_parents: usize,
    pub num_unfinished_parents: usize,
}

impl TaskControlBlock {
    /// Mirrors the state initialization of `TaskControlBlock::create` and
    /// `SharedTerminationTaskControlBlock::create`.
    ///
    /// # Returns
    ///
    /// The new task control block.
    fn create(
        num_parents: usize,
        max_num_instances: usize,
        max_num_retries: usize,
    ) -> (tcb: Self)
        ensures
            task_model(&tcb) == initial_model(
                num_parents as nat,
                max_num_instances as nat,
                max_num_retries as nat,
            ),
    {
        let state = if num_parents == 0 { TaskState::Ready } else { TaskState::Pending };
        Self {
            base: TaskControlBlockBase {
                state,
                instance_pool: InstancePool::create(max_num_instances),
                retry_counter: RetryCounter::new(max_num_retries),
            },
            num_parents,
            num_unfinished_parents: num_parents,
        }
    }

    /// Mirrors the child update in `SharedTaskControlBlock::succeed_task_instance`: one parent
    /// completed, so decrement the count; at zero the child becomes ready. A terminal child is a
    /// broken invariant, but the decrement has already happened when that error is returned.
    ///
    /// # Returns
    ///
    /// `Ok(())` when the update is applied, on success.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    ///
    /// * [`InternalError::TaskGraphCorrupted`] if the count is already zero or the child is
    ///   terminal when the count reaches zero.
    fn on_parent_succeeded(&mut self) -> (result: Result<(), InternalError>)
        ensures
            task_model(final(self)) == task_step(old(self), TaskOp::ParentSucceeded),
            match result {
                Result::Ok(()) => task_step_outcome(old(self), TaskOp::ParentSucceeded)
                    == StepOutcome::Ok,
                Result::Err(_) => true,
            },
    {
        if self.num_unfinished_parents == 0 {
            return Result::Err(InternalError::TaskGraphCorrupted);
        }
        self.num_unfinished_parents -= 1;
        if self.num_unfinished_parents != 0 {
            return Result::Ok(());
        }
        if self.base.state.is_terminal() {
            return Result::Err(InternalError::TaskGraphCorrupted);
        }
        self.base.state = TaskState::Ready;
        Result::Ok(())
    }
}

/// C6, state machine: every step either leaves the state alone or follows a planned edge.
pub proof fn lemma_step_allowed_edge(pre: TaskModel, op: TaskOp)
    ensures
        allowed_edge(pre.base.state, step(pre, op).0.base.state),
{
    match op {
        TaskOp::Register(_) => {},
        TaskOp::AdmitSuccess(_) => {},
        TaskOp::Succeed(_) => {},
        TaskOp::Fail(_) => {},
        TaskOp::ForceRemove(_) => {},
        TaskOp::Cancel => {},
        TaskOp::ParentSucceeded => {},
    }
}

/// C6, terminal states are final: no operation changes a terminal task's state.
pub proof fn lemma_step_terminal_state(pre: TaskModel, op: TaskOp)
    requires
        state_is_terminal(pre.base.state),
    ensures
        step(pre, op).0.base.state == pre.base.state,
{
    match op {
        TaskOp::Register(_) => {},
        TaskOp::AdmitSuccess(_) => {},
        TaskOp::Succeed(_) => {},
        TaskOp::Fail(_) => {},
        TaskOp::ForceRemove(_) => {},
        TaskOp::Cancel => {},
        TaskOp::ParentSucceeded => {},
    }
}

/// C6, one success per task: only a succeed report on a running task produces `Succeeded`.
pub proof fn lemma_succeed_outcome(pre: TaskModel, instance_id: u64)
    ensures
        matches!(step(pre, TaskOp::Succeed(instance_id)).1, StepOutcome::Ok) ==> {
            &&& pre.base.state == TaskState::Running
            &&& step(pre, TaskOp::Succeed(instance_id)).0.base.state == TaskState::Succeeded
            &&& step(pre, TaskOp::Succeed(instance_id)).0.base.pool
                == pre.base.pool.remove(instance_id)
        },
{
}

/// C6, terminal states are final: from a terminal state no operation counts as a success.
pub proof fn lemma_no_success_from_terminal(pre: TaskModel, ops: Seq<TaskOp>)
    requires
        state_is_terminal(pre.base.state),
    ensures
        count_successes(pre, ops) == 0,
    decreases ops.len(),
{
    if ops.len() == 0 {
        return;
    }
    let op = ops[0];
    let post = step(pre, op);
    lemma_step_terminal_state(pre, op);
    if matches!(op, TaskOp::Succeed(_)) && matches!(post.1, StepOutcome::Ok) {
        lemma_succeed_outcome(pre, match op {
            TaskOp::Succeed(instance_id) => instance_id,
            _ => 0,
        });
    }
    lemma_no_success_from_terminal(post.0, ops.subrange(1, ops.len() as int));
}

/// C6, one success per task: along any sequence of operations, at most one succeed report is
/// accepted. No well-formedness precondition is needed: a success requires `Running` and produces
/// `Succeeded`, and `Succeeded` is absorbing.
pub proof fn lemma_at_most_one_success(pre: TaskModel, ops: Seq<TaskOp>)
    ensures
        count_successes(pre, ops) <= 1,
    decreases ops.len(),
{
    if ops.len() == 0 {
        return;
    }
    let op = ops[0];
    let post = step(pre, op);
    lemma_at_most_one_success(post.0, ops.subrange(1, ops.len() as int));
    if matches!(op, TaskOp::Succeed(_)) && matches!(post.1, StepOutcome::Ok) {
        lemma_succeed_outcome(pre, match op {
            TaskOp::Succeed(instance_id) => instance_id,
            _ => 0,
        });
        lemma_no_success_from_terminal(post.0, ops.subrange(1, ops.len() as int));
    }
}

/// C6, a terminal task accepts no new instance.
pub proof fn lemma_terminal_rejects_registration(pre: TaskModel, instance_id: u64)
    requires
        state_is_terminal(pre.base.state),
    ensures
        matches!(
            step(pre, TaskOp::Register(instance_id)).1,
            StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(_)),
        ),
        step(pre, TaskOp::Register(instance_id)).0 == pre,
{
}

/// C6, a terminal task accepts no report: a live instance's report on a terminal task is rejected
/// as stale and the terminal state is unchanged.
pub proof fn lemma_terminal_rejects_report(pre: TaskModel, instance_id: u64)
    requires
        state_is_terminal(pre.base.state),
        pre.base.pool.contains(instance_id),
    ensures
        matches!(
            step(pre, TaskOp::AdmitSuccess(instance_id)).1,
            StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(_)),
        ),
        matches!(
            step(pre, TaskOp::Succeed(instance_id)).1,
            StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(_)),
        ),
        matches!(
            step(pre, TaskOp::Fail(instance_id)).1,
            StepOutcome::Stale(StaleStateError::TaskAlreadyTerminated(_)),
        ),
        step(pre, TaskOp::Succeed(instance_id)).0.base.state == pre.base.state,
        step(pre, TaskOp::Fail(instance_id)).0.base.state == pre.base.state,
        step(pre, TaskOp::AdmitSuccess(instance_id)).0.base.state == pre.base.state,
{
}

/// C6, an unknown instance is rejected: a report or pre-check for an instance id that is not in
/// the pool fails and leaves the task's state alone.
pub proof fn lemma_unknown_instance_rejected(pre: TaskModel, instance_id: u64)
    requires
        !pre.base.pool.contains(instance_id),
    ensures
        matches!(
            step(pre, TaskOp::AdmitSuccess(instance_id)).1,
            StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId),
        ),
        matches!(
            step(pre, TaskOp::Succeed(instance_id)).1,
            StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId),
        ),
        matches!(
            step(pre, TaskOp::Fail(instance_id)).1,
            StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId),
        ),
        step(pre, TaskOp::AdmitSuccess(instance_id)).0 == pre,
        step(pre, TaskOp::Succeed(instance_id)).0 == pre,
        step(pre, TaskOp::Fail(instance_id)).0 == pre,
{
}

/// C6, a duplicate report from the instance that already succeeded is rejected: the success
/// removed the instance, so the second report is unknown.
pub proof fn lemma_duplicate_report_rejected(pre: TaskModel, instance_id: u64)
    requires
        matches!(step(pre, TaskOp::Succeed(instance_id)).1, StepOutcome::Ok),
    ensures
        !step(pre, TaskOp::Succeed(instance_id)).0.base.pool.contains(instance_id),
        step(step(pre, TaskOp::Succeed(instance_id)).0, TaskOp::Succeed(instance_id)).0
            == step(pre, TaskOp::Succeed(instance_id)).0,
        matches!(
            step(step(pre, TaskOp::Succeed(instance_id)).0, TaskOp::Succeed(instance_id)).1,
            StepOutcome::Stale(StaleStateError::InvalidTaskInstanceId),
        ),
{
}

/// C6, the initial state is well formed.
pub proof fn lemma_initial_wf(
    num_parents: nat,
    max_num_instances: nat,
    max_num_retries: nat,
)
    ensures
        wf(initial_model(num_parents, max_num_instances, max_num_retries)),
{
}

/// The well-formedness coupling is preserved by every step.
pub proof fn lemma_step_preserves_wf(pre: TaskModel, op: TaskOp)
    requires
        wf(pre),
    ensures
        wf(step(pre, op).0),
{
    let post = step(pre, op).0;
    match op {
        TaskOp::Register(instance_id) => {
            if state_is_terminal(pre.base.state) {
            } else if state_is_pending(pre.base.state) {
            } else if pre.base.pool.len() >= pre.base.max_instances {
            } else {
                assert(!state_is_pending(post.base.state));
                assert(post.num_unfinished_parents == pre.num_unfinished_parents);
            }
        },
        TaskOp::AdmitSuccess(instance_id) => {
            if !pre.base.pool.contains(instance_id) {
            } else if state_is_terminal(pre.base.state) {
            } else if !state_is_running(pre.base.state) {
            } else {
            }
        },
        TaskOp::Succeed(instance_id) => {
            if !pre.base.pool.contains(instance_id) {
            } else if state_is_terminal(pre.base.state) {
            } else if !state_is_running(pre.base.state) {
            } else {
            }
        },
        TaskOp::Fail(instance_id) => {
            if !pre.base.pool.contains(instance_id) {
            } else if state_is_terminal(pre.base.state) {
            } else if !state_is_running(pre.base.state) {
            } else if pre.base.retry_count > 0 {
                assert(post.base.state == TaskState::Ready || post.base.state
                    == TaskState::Running);
                assert(post.num_unfinished_parents == pre.num_unfinished_parents);
            } else {
            }
        },
        TaskOp::ForceRemove(instance_id) => {
            if !pre.base.pool.contains(instance_id) {
            } else if state_is_running(pre.base.state) && pre.base.pool.remove(
                instance_id,
            ).is_empty() {
                assert(post.base.state == TaskState::Ready);
                assert(post.num_unfinished_parents == pre.num_unfinished_parents);
            } else {
            }
        },
        TaskOp::Cancel => {
            assert(state_is_terminal(post.base.state));
        },
        TaskOp::ParentSucceeded => {
            if pre.num_unfinished_parents == 0 {
            } else if pre.num_unfinished_parents > 1 {
                assert(post.num_unfinished_parents > 0);
                assert(post.base.state == pre.base.state);
            } else if state_is_terminal(pre.base.state) {
            } else {
                assert(post.num_unfinished_parents == 0);
                assert(post.base.state == TaskState::Ready);
            }
        },
    }
}

/// Every step of a run follows an allowed edge.
pub open spec fn run_follows_edges(pre: TaskModel, ops: Seq<TaskOp>) -> bool
    decreases ops.len(),
{
    if ops.len() == 0 {
        true
    } else {
        allowed_edge(pre.base.state, step(pre, ops[0]).0.base.state)
            && run_follows_edges(step(pre, ops[0]).0, ops.subrange(1, ops.len() as int))
    }
}

/// C6 over whole runs: every step follows a planned edge.
pub proof fn lemma_run_follows_edges(pre: TaskModel, ops: Seq<TaskOp>)
    ensures
        run_follows_edges(pre, ops),
    decreases ops.len(),
{
    if ops.len() == 0 {
        return;
    }
    lemma_step_allowed_edge(pre, ops[0]);
    lemma_run_follows_edges(step(pre, ops[0]).0, ops.subrange(1, ops.len() as int));
}

/// The well-formedness coupling is preserved by a whole run.
pub proof fn lemma_run_wf(pre: TaskModel, ops: Seq<TaskOp>)
    requires
        wf(pre),
    ensures
        wf(run(pre, ops)),
    decreases ops.len(),
{
    if ops.len() == 0 {
        return;
    }
    lemma_step_preserves_wf(pre, ops[0]);
    lemma_run_wf(step(pre, ops[0]).0, ops.subrange(1, ops.len() as int));
}

/// C6 over whole runs: every step follows an allowed edge, the well-formedness coupling is
/// preserved, and at most one succeed report is accepted. States outside the six cannot be
/// represented because `TaskState` has exactly those variants.
pub proof fn lemma_run_c6(pre: TaskModel, ops: Seq<TaskOp>)
    requires
        wf(pre),
    ensures
        run_follows_edges(pre, ops),
        wf(run(pre, ops)),
        count_successes(pre, ops) <= 1,
{
    lemma_run_follows_edges(pre, ops);
    lemma_run_wf(pre, ops);
    lemma_at_most_one_success(pre, ops);
}

fn main() {}

}
