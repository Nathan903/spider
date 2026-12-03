//! Verus proof of invariant C6 of the job cache contract for the task control blocks (TCBs) in
//! `src/cache/task.rs`. The design doc (`notionsdoc.md`, section 7.2) states C6 as:
//!
//! > **Task state machine, and one success per task.** `Pending → Ready → Running → Succeeded`,
//! > `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task accepts no new
//! > instance, and an unknown instance is rejected.
//!
//! Run from the repository root. `--out-dir` keeps the compiled library out of the working tree.
//!
//! ```sh
//! verus --crate-type=lib --out-dir "$(mktemp -d)" \
//!     components/spider-storage/verus/task_control_block_c6.rs
//! ```
//!
//! The executable code below transcribes every piece of `src/cache/task.rs` that writes a TCB's
//! state, instance pool or retry counter, and each function names its source. The transcription
//! drops the fields that no state check reads: the TDL context, the timeout policy, the value slots
//! (only the number of outputs is kept), the successor list and the prepared children.
//! `TaskControlBlock::fetch_inputs`, which only reads value slots, is replaced by its result.
//!
//! In `src/cache/task.rs`, the TCB fields are private to the module, and each of these operations
//! changes a TCB in one synchronous block while it holds the TCB's mutex. So the states of one TCB
//! form a sequence in which each step is one call below. `run_regular_task` and
//! `run_termination_task` prove C6 for any such sequence.
use std::collections::HashSet;

use vstd::prelude::*;

verus! {

broadcast use vstd::std_specs::hash::group_hash_axioms;

pub type TaskInstanceId = u64;

// ---------------------------------------------------------------------------------------------
// `spider_core::task::TaskState`
// ---------------------------------------------------------------------------------------------

pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed(String),
    Cancelled,
}

impl TaskState {
    pub open spec fn spec_is_terminal(&self) -> bool {
        self is Succeeded || self is Failed || self is Cancelled
    }

    #[verifier::when_used_as_spec(spec_is_terminal)]
    pub const fn is_terminal(&self) -> (r: bool)
        ensures
            r == self.spec_is_terminal(),
    {
        matches!(self, Self::Succeeded | Self::Failed(..) | Self::Cancelled)
    }
}

// The derived `Clone` and `PartialEq` of `TaskState`, written out so that Verus checks them.
impl Clone for TaskState {
    fn clone(&self) -> (r: Self)
        ensures
            r == *self,
    {
        match self {
            Self::Pending => Self::Pending,
            Self::Ready => Self::Ready,
            Self::Running => Self::Running,
            Self::Succeeded => Self::Succeeded,
            Self::Failed(message) => Self::Failed(message.clone()),
            Self::Cancelled => Self::Cancelled,
        }
    }
}

pub open spec fn states_equal(a: TaskState, b: TaskState) -> bool {
    match (a, b) {
        (TaskState::Failed(x), TaskState::Failed(y)) => x@ == y@,
        _ => a == b,
    }
}

impl PartialEq for TaskState {
    fn eq(&self, other: &Self) -> (r: bool)
        ensures
            r == states_equal(*self, *other),
    {
        match (self, other) {
            (Self::Pending, Self::Pending) => true,
            (Self::Ready, Self::Ready) => true,
            (Self::Running, Self::Running) => true,
            (Self::Succeeded, Self::Succeeded) => true,
            (Self::Failed(a), Self::Failed(b)) => *a == *b,
            (Self::Cancelled, Self::Cancelled) => true,
            _ => false,
        }
    }
}

impl vstd::std_specs::cmp::PartialEqSpecImpl for TaskState {
    open spec fn obeys_eq_spec() -> bool {
        true
    }

    open spec fn eq_spec(&self, other: &Self) -> bool {
        states_equal(*self, *other)
    }
}

// ---------------------------------------------------------------------------------------------
// `src/cache/error.rs`, restricted to the variants that a TCB returns
// ---------------------------------------------------------------------------------------------

pub enum InternalError {
    TaskNotRunning,
    TaskNotReady,
    TaskInputNotReady,
    TaskGraphCorrupted(String),
}

pub enum StaleStateError {
    TaskInstanceLimitExceeded,
    TaskAlreadyTerminated(TaskState),
    InvalidTaskInstanceId,
}

pub enum ReportRejection {
    OutputsLengthMismatch { expected: usize, actual: usize },
}

pub enum CacheError {
    Internal(InternalError),
    StaleState(StaleStateError),
    ReportRejected(ReportRejection),
}

// The `#[from]` conversions that `thiserror` derives.
impl From<InternalError> for CacheError {
    fn from(e: InternalError) -> (r: Self)
        ensures
            r == CacheError::Internal(e),
    {
        CacheError::Internal(e)
    }
}

impl vstd::std_specs::convert::FromSpecImpl<InternalError> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(e: InternalError) -> Self {
        CacheError::Internal(e)
    }
}

impl From<StaleStateError> for CacheError {
    fn from(e: StaleStateError) -> (r: Self)
        ensures
            r == CacheError::StaleState(e),
    {
        CacheError::StaleState(e)
    }
}

impl vstd::std_specs::convert::FromSpecImpl<StaleStateError> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(e: StaleStateError) -> Self {
        CacheError::StaleState(e)
    }
}

impl From<ReportRejection> for CacheError {
    fn from(e: ReportRejection) -> (r: Self)
        ensures
            r == CacheError::ReportRejected(e),
    {
        CacheError::ReportRejected(e)
    }
}

impl vstd::std_specs::convert::FromSpecImpl<ReportRejection> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(e: ReportRejection) -> Self {
        CacheError::ReportRejected(e)
    }
}

// ---------------------------------------------------------------------------------------------
// C6 as a relation between a TCB's state before and after one operation
// ---------------------------------------------------------------------------------------------

/// The state changes that one TCB operation may make: none, `Pending -> Ready`,
/// `Ready -> Running`, `Running -> Ready`, `Running -> Succeeded`, `Running -> Failed`, and any
/// non-terminal state to `Cancelled`.
pub open spec fn c6_step(from: TaskState, to: TaskState) -> bool {
    ||| to == from
    ||| from is Pending && to is Ready
    ||| from is Ready && to is Running
    ||| from is Running && (to is Ready || to is Succeeded || to is Failed)
    ||| !from.is_terminal() && to is Cancelled
}

pub open spec fn stale_unknown_instance<T>(r: Result<T, CacheError>) -> bool {
    r == Err::<T, CacheError>(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId))
}

// ---------------------------------------------------------------------------------------------
// `InstancePool`
// ---------------------------------------------------------------------------------------------

pub struct InstancePool {
    pub instance_ids: HashSet<TaskInstanceId>,
    pub max_num_instances: usize,
}

impl InstancePool {
    pub open spec fn live(&self) -> Set<TaskInstanceId> {
        self.instance_ids@
    }

    /// The source calls `std::cmp::max(max_num_instances, 1)`, which the standard library defines
    /// as `max_num_instances.max(1)`. vstd specifies only the method form.
    fn create(max_num_instances: usize) -> (r: Self)
        ensures
            r.live() == Set::<TaskInstanceId>::empty(),
            r.max_num_instances >= 1,
    {
        Self { instance_ids: HashSet::new(), max_num_instances: max_num_instances.max(1) }
    }

    fn is_full(&self) -> (r: bool)
        ensures
            r == (self.live().len() >= self.max_num_instances),
    {
        self.instance_ids.len() >= self.max_num_instances
    }

    fn add(&mut self, instance_id: TaskInstanceId)
        ensures
            final(self).live() == old(self).live().insert(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.insert(instance_id);
    }

    fn remove(&mut self, instance_id: TaskInstanceId) -> (r: bool)
        ensures
            final(self).live() == old(self).live().remove(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
            r == old(self).live().contains(instance_id),
            !r ==> final(self).live() == old(self).live(),
    {
        let r = self.instance_ids.remove(&instance_id);
        assert(!r ==> old(self).live().remove(instance_id) =~= old(self).live());
        r
    }

    fn contains(&self, instance_id: TaskInstanceId) -> (r: bool)
        ensures
            r == self.live().contains(instance_id),
    {
        self.instance_ids.contains(&instance_id)
    }

    fn is_empty(&self) -> (r: bool)
        ensures
            r == self.live().is_empty(),
    {
        self.instance_ids.is_empty()
    }
}

// ---------------------------------------------------------------------------------------------
// `RetryCounter`
// ---------------------------------------------------------------------------------------------

pub struct RetryCounter {
    pub retry_count: usize,
}

impl RetryCounter {
    const fn new(max_num_retries_allowed: usize) -> (r: Self)
        ensures
            r.retry_count == max_num_retries_allowed,
    {
        Self { retry_count: max_num_retries_allowed }
    }

    const fn retry(&mut self) -> (r: usize)
        ensures
            r == old(self).retry_count,
            final(self).retry_count == if r == 0 {
                0
            } else {
                r - 1
            },
    {
        if self.retry_count == 0 {
            return 0;
        }
        let num_retries_left = self.retry_count;
        self.retry_count -= 1;
        num_retries_left
    }
}

// ---------------------------------------------------------------------------------------------
// `TaskControlBlockBase`: the state machine shared by regular and termination tasks
// ---------------------------------------------------------------------------------------------

pub struct TaskControlBlockBase {
    pub state: TaskState,
    pub instance_pool: InstancePool,
    pub retry_counter: RetryCounter,
    /// The number of success reports that this TCB accepted. Ghost state: it exists only in the
    /// proof.
    pub num_successes: Ghost<nat>,
}

impl TaskControlBlockBase {
    /// Equal in every field that the model observes.
    pub open spec fn same_as(&self, other: Self) -> bool {
        &&& self.state == other.state
        &&& self.instance_pool.live() == other.instance_pool.live()
        &&& self.instance_pool.max_num_instances == other.instance_pool.max_num_instances
        &&& self.retry_counter == other.retry_counter
        &&& self.num_successes == other.num_successes
    }

    /// The condition under which `ensure_registrable` admits a new instance.
    pub open spec fn registrable(&self) -> bool {
        &&& self.state is Ready || self.state is Running
        &&& self.instance_pool.live().len() < self.instance_pool.max_num_instances
    }

    pub open spec fn inv(&self) -> bool {
        &&& self.num_successes@ <= 1
        &&& self.num_successes@ == 1 <==> self.state is Succeeded
    }

    /// What every operation other than a success guarantees: the invariant holds, the state moves
    /// along a C6 edge, and no success is counted.
    pub open spec fn other_op(&self, old: Self) -> bool {
        &&& self.inv()
        &&& c6_step(old.state, self.state)
        &&& self.num_successes == old.num_successes
    }

    /// Source: `TaskControlBlockBase::register_task_instance`.
    fn register_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: Result<
        (),
        CacheError,
    >)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            old(self).state.is_terminal() ==> r == Err::<(), CacheError>(
                CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(old(self).state)),
            ),
            r is Err ==> final(self).same_as(*old(self)),
            r is Ok <==> old(self).registrable(),
            r is Ok ==> {
                &&& final(self).state is Running
                &&& final(self).instance_pool.live() == old(self).instance_pool.live().insert(
                    instance_id,
                )
                &&& final(self).retry_counter == old(self).retry_counter
            },
    {
        self.ensure_registrable()?;
        self.add_task_instance(instance_id);
        Ok(())
    }

    /// Source: `TaskControlBlockBase::ensure_registrable`.
    fn ensure_registrable(&self) -> (r: Result<(), CacheError>)
        ensures
            self.state.is_terminal() ==> r == Err::<(), CacheError>(
                CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(self.state)),
            ),
            r is Ok <==> self.registrable(),
    {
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

    /// Source: `TaskControlBlockBase::add_task_instance`. Only called after
    /// `ensure_registrable` admitted the instance.
    fn add_task_instance(&mut self, instance_id: TaskInstanceId)
        requires
            old(self).inv(),
            old(self).state is Ready || old(self).state is Running,
        ensures
            final(self).other_op(*old(self)),
            final(self).state is Running,
            final(self).instance_pool.live() == old(self).instance_pool.live().insert(instance_id),
            final(self).retry_counter == old(self).retry_counter,
    {
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
    }

    /// Source: `TaskControlBlockBase::admit_success`.
    fn admit_success(&mut self, instance_id: TaskInstanceId) -> (r: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            final(self).state == old(self).state,
            !old(self).instance_pool.live().contains(instance_id) ==> {
                &&& stale_unknown_instance(r)
                &&& final(self).same_as(*old(self))
            },
            r is Ok ==> old(self).state is Running && final(self).same_as(*old(self)),
    {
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

    /// Source: `TaskControlBlockBase::succeed_task_instance`. An `Ok` counts one success.
    fn succeed_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            c6_step(old(self).state, final(self).state),
            !old(self).instance_pool.live().contains(instance_id) ==> {
                &&& stale_unknown_instance(r)
                &&& final(self).same_as(*old(self))
            },
            r is Ok <==> {
                &&& old(self).instance_pool.live().contains(instance_id)
                &&& old(self).state is Running
            },
            r is Ok ==> {
                &&& final(self).state is Succeeded
                &&& old(self).num_successes@ == 0
                &&& final(self).num_successes@ == 1
            },
            r is Err ==> {
                &&& final(self).state == old(self).state
                &&& final(self).num_successes == old(self).num_successes
            },
    {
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
        self.num_successes = Ghost(self.num_successes@ + 1);
        Ok(())
    }

    /// Source: `TaskControlBlockBase::fail_task_instance`.
    fn fail_task_instance(&mut self, task_instance_id: TaskInstanceId, error_message: String) -> (r:
        Result<TaskState, CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            !old(self).instance_pool.live().contains(task_instance_id) ==> {
                &&& stale_unknown_instance(r)
                &&& final(self).same_as(*old(self))
            },
            r is Err ==> final(self).state == old(self).state,
            r is Ok ==> {
                &&& old(self).state is Running
                &&& r->Ok_0 == final(self).state
                &&& final(self).state is Ready || final(self).state is Running
                    || final(self).state is Failed
            },
    {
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

    /// Source: `TaskControlBlockBase::force_remove_task_instance`.
    fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: bool)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            r == old(self).instance_pool.live().contains(instance_id),
            final(self).instance_pool.live() == old(self).instance_pool.live().remove(instance_id),
            !r ==> final(self).same_as(*old(self)),
            final(self).retry_counter == old(self).retry_counter,
            final(self).state != old(self).state ==> old(self).state is Running
                && final(self).state is Ready,
            r && old(self).state is Running && final(self).instance_pool.live().is_empty()
                ==> final(self).state is Ready,
    {
        let existed = self.instance_pool.remove(instance_id);
        if existed && self.state == TaskState::Running && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
        }
        existed
    }

    /// Source: `TaskControlBlockBase::cancel_non_terminal`.
    fn cancel_non_terminal(&mut self)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            old(self).state.is_terminal() ==> final(self).same_as(*old(self)),
            !old(self).state.is_terminal() ==> final(self).state is Cancelled,
    {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// `TaskControlBlock`: a regular task, guarded by the mutex of `SharedTaskControlBlock`
// ---------------------------------------------------------------------------------------------

pub struct TaskControlBlock {
    pub base: TaskControlBlockBase,
    pub num_unfinished_parents: usize,
    /// Stands for `outputs.len()`.
    pub num_outputs: usize,
}

impl TaskControlBlock {
    /// A non-terminal regular task is `Pending` exactly while it has an unfinished parent.
    pub open spec fn inv(&self) -> bool {
        &&& self.base.inv()
        &&& !self.base.state.is_terminal() ==> (self.base.state is Pending
            <==> self.num_unfinished_parents > 0)
    }

    pub open spec fn same_as(&self, other: Self) -> bool {
        &&& self.base.same_as(other.base)
        &&& self.num_unfinished_parents == other.num_unfinished_parents
        &&& self.num_outputs == other.num_outputs
    }

    pub open spec fn other_op(&self, old: Self) -> bool {
        &&& self.inv()
        &&& self.base.other_op(old.base)
    }

    /// Source: the control state that `SharedTaskControlBlock::create` builds.
    fn create(
        num_parents: usize,
        max_num_instances: usize,
        max_num_retry: usize,
        num_outputs: usize,
    ) -> (r: Self)
        ensures
            r.inv(),
            r.base.num_successes@ == 0,
            r.base.instance_pool.live() == Set::<TaskInstanceId>::empty(),
            r.base.state == if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            },
            r.num_unfinished_parents == num_parents,
            r.base.instance_pool.max_num_instances >= 1,
            r.base.retry_counter.retry_count == max_num_retry,
    {
        let state = if num_parents == 0 {
            TaskState::Ready
        } else {
            TaskState::Pending
        };
        let instance_pool = InstancePool::create(max_num_instances);
        let retry_counter = RetryCounter::new(max_num_retry);
        Self {
            base: TaskControlBlockBase {
                state,
                instance_pool,
                retry_counter,
                num_successes: Ghost(0),
            },
            num_unfinished_parents: num_parents,
            num_outputs,
        }
    }

    /// Source: `SharedTaskControlBlock::register_task_instance`. `fetch_inputs` is the result of
    /// `TaskControlBlock::fetch_inputs`.
    fn register_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
        fetch_inputs: Result<Vec<u8>, CacheError>,
    ) -> (r: Result<Vec<u8>, CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            old(self).base.state.is_terminal() ==> r == Err::<Vec<u8>, CacheError>(
                CacheError::StaleState(
                    StaleStateError::TaskAlreadyTerminated(old(self).base.state),
                ),
            ),
            r is Err ==> final(self).same_as(*old(self)),
            r is Ok <==> old(self).base.registrable() && fetch_inputs is Ok,
            r is Ok ==> {
                &&& final(self).base.state is Running
                &&& final(self).base.retry_counter == old(self).base.retry_counter
                &&& final(self).base.instance_pool.live() == old(
                    self,
                ).base.instance_pool.live().insert(instance_id)
            },
    {
        self.base.ensure_registrable()?;
        let serialized_task_io = fetch_inputs?;
        self.base.add_task_instance(instance_id);
        Ok(serialized_task_io)
    }

    /// Source: `SharedTaskControlBlock::admit_task_instance_success`.
    fn admit_task_instance_success(
        &mut self,
        instance_id: TaskInstanceId,
        num_task_outputs: usize,
    ) -> (r: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            final(self).base.state == old(self).base.state,
            !old(self).base.instance_pool.live().contains(instance_id) ==> {
                &&& r is Err
                &&& final(self).same_as(*old(self))
            },
    {
        if num_task_outputs != self.num_outputs {
            return Err(
                ReportRejection::OutputsLengthMismatch {
                    expected: self.num_outputs,
                    actual: num_task_outputs,
                }.into(),
            );
        }
        self.base.admit_success(instance_id)
    }

    /// Source: `SharedTaskControlBlock::succeed_task_instance`, up to the state change. The rest of
    /// that function writes value slots and prepared children, and changes successors only
    /// through `record_parent_success`.
    fn succeed_task_instance(&mut self, instance_id: TaskInstanceId, num_task_outputs: usize) -> (r:
        Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            c6_step(old(self).base.state, final(self).base.state),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            !old(self).base.instance_pool.live().contains(instance_id) ==> {
                &&& r is Err
                &&& final(self).same_as(*old(self))
            },
            r is Ok ==> {
                &&& old(self).base.state is Running
                &&& final(self).base.state is Succeeded
                &&& old(self).base.num_successes@ == 0
                &&& final(self).base.num_successes@ == 1
            },
            r is Err ==> {
                &&& final(self).base.state == old(self).base.state
                &&& final(self).base.num_successes == old(self).base.num_successes
            },
    {
        if num_task_outputs != self.num_outputs {
            return Err(
                ReportRejection::OutputsLengthMismatch {
                    expected: self.num_outputs,
                    actual: num_task_outputs,
                }.into(),
            );
        }
        self.base.succeed_task_instance(instance_id)?;
        Ok(())
    }

    /// Source: the body of the successor loop in `SharedTaskControlBlock::succeed_task_instance`,
    /// which runs on each successor (`child_tcb`) while it holds the successor's mutex. `Ok(true)`
    /// stands for the successor's index being pushed to `ready_child_indices`, and `Ok(false)` for
    /// `continue`.
    fn record_parent_success(&mut self) -> (r: Result<bool, InternalError>)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            final(self).base.state != old(self).base.state ==> {
                &&& old(self).base.state is Pending
                &&& final(self).base.state is Ready
                &&& final(self).num_unfinished_parents == 0
                &&& r == Ok::<bool, InternalError>(true)
            },
    {
        if self.num_unfinished_parents == 0 {
            return Err(
                InternalError::TaskGraphCorrupted(
                    "child task has no unfinished parents remaining when processing parent \
                     completion".to_owned(),
                ),
            );
        }
        self.num_unfinished_parents -= 1;
        if self.num_unfinished_parents != 0 {
            return Ok(false);
        }
        if self.base.state.is_terminal() {
            return Err(
                InternalError::TaskGraphCorrupted(
                    "child task is already in a terminal state when processing parent \
                     completion".to_owned(),
                ),
            );
        }
        self.base.state = TaskState::Ready;
        Ok(true)
    }

    /// Source: `SharedTaskControlBlock::fail_task_instance`.
    fn fail_task_instance(&mut self, instance_id: TaskInstanceId, error_message: String) -> (r:
        Result<TaskState, CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            !old(self).base.instance_pool.live().contains(instance_id) ==> {
                &&& stale_unknown_instance(r)
                &&& final(self).same_as(*old(self))
            },
            r is Err ==> final(self).base.state == old(self).base.state,
    {
        self.base.fail_task_instance(instance_id, error_message)
    }

    /// Source: `SharedTaskControlBlock::force_remove_task_instance`.
    fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: bool)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            r == old(self).base.instance_pool.live().contains(instance_id),
            final(self).base.instance_pool.live() == old(self).base.instance_pool.live().remove(
                instance_id,
            ),
            !r ==> final(self).same_as(*old(self)),
            final(self).base.retry_counter == old(self).base.retry_counter,
            final(self).base.state != old(self).base.state ==> old(self).base.state is Running
                && final(self).base.state is Ready,
            r && old(self).base.state is Running && final(self).base.instance_pool.live().is_empty()
                ==> final(self).base.state is Ready,
    {
        self.base.force_remove_task_instance(instance_id)
    }

    /// Source: `SharedTaskControlBlock::cancel_non_terminal`.
    fn cancel_non_terminal(&mut self)
        requires
            old(self).inv(),
        ensures
            final(self).other_op(*old(self)),
            !old(self).base.state.is_terminal() ==> final(self).base.state is Cancelled,
    {
        self.base.cancel_non_terminal();
    }
}

// ---------------------------------------------------------------------------------------------
// `TerminationTaskControlBlock`: a commit or cleanup task. Its operations in
// `SharedTerminationTaskControlBlock` call `TaskControlBlockBase` directly, so the base contracts
// above cover them.
// ---------------------------------------------------------------------------------------------

pub struct TerminationTaskControlBlock {
    pub base: TaskControlBlockBase,
}

impl TerminationTaskControlBlock {
    /// Source: the control state that `SharedTerminationTaskControlBlock::create` builds.
    fn create(max_num_instances: usize, max_num_retry: usize) -> (r: Self)
        ensures
            r.base.inv(),
            r.base.num_successes@ == 0,
            r.base.state is Ready,
            r.base.instance_pool.live() == Set::<TaskInstanceId>::empty(),
    {
        Self {
            base: TaskControlBlockBase {
                state: TaskState::Ready,
                instance_pool: InstancePool::create(max_num_instances),
                retry_counter: RetryCounter::new(max_num_retry),
                num_successes: Ghost(0),
            },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// C6 over a whole history of one TCB
// ---------------------------------------------------------------------------------------------

/// `states` is the sequence of states of one TCB, one entry after each operation.
pub open spec fn is_history(states: Seq<TaskState>) -> bool {
    forall|k: int| 0 <= k < states.len() - 1 ==> c6_step(#[trigger] states[k], states[k + 1])
}

/// Terminal states are final.
pub proof fn lemma_terminal_state_is_final(states: Seq<TaskState>, i: int, j: int)
    requires
        is_history(states),
        0 <= i <= j < states.len(),
        states[i].is_terminal(),
    ensures
        states[j] == states[i],
    decreases j - i,
{
    if i < j {
        lemma_terminal_state_is_final(states, i, j - 1);
        assert(c6_step(states[j - 1], states[j]));
    }
}

/// A history enters `Succeeded` at most once.
pub proof fn lemma_one_success_per_history(states: Seq<TaskState>, i: int, j: int)
    requires
        is_history(states),
        0 <= i < states.len() - 1,
        0 <= j < states.len() - 1,
        !(states[i] is Succeeded),
        states[i + 1] is Succeeded,
        !(states[j] is Succeeded),
        states[j + 1] is Succeeded,
    ensures
        i == j,
{
    if i < j {
        lemma_terminal_state_is_final(states, i + 1, j);
    } else if j < i {
        lemma_terminal_state_is_final(states, j + 1, i);
    }
}

/// No operation leads into `Pending`, so a task is `Pending` only before its first change.
pub proof fn lemma_no_step_into_pending(from: TaskState, to: TaskState)
    requires
        c6_step(from, to),
        to is Pending,
    ensures
        from is Pending,
{
}

/// One operation on a regular task's TCB.
pub enum RegularTaskOp {
    /// `fetch_inputs_ok` chooses whether `TaskControlBlock::fetch_inputs` succeeds.
    Register { instance_id: TaskInstanceId, fetch_inputs_ok: bool },
    AdmitSuccess { instance_id: TaskInstanceId, num_task_outputs: usize },
    Succeed { instance_id: TaskInstanceId, num_task_outputs: usize },
    /// A parent's success reaching this task in the successor loop.
    ParentSucceeded,
    Fail { instance_id: TaskInstanceId, error_message: String },
    ForceRemove { instance_id: TaskInstanceId },
    Cancel,
}

/// Applies `ops` in order to a new regular task's TCB, as its mutex serializes them.
///
/// # Returns
///
/// A pair of:
///
/// * The number of success reports that the TCB accepted, which is at most 1.
/// * The TCB's states, starting with its initial state, which form a C6 history.
fn run_regular_task(
    num_parents: usize,
    max_num_instances: usize,
    max_num_retry: usize,
    num_outputs: usize,
    ops: &Vec<RegularTaskOp>,
) -> (r: (usize, Ghost<Seq<TaskState>>))
    ensures
        r.0 <= 1,
        is_history(r.1@),
        r.1@.len() == ops.len() + 1,
        r.1@[0] == if num_parents == 0 {
            TaskState::Ready
        } else {
            TaskState::Pending
        },
{
    let mut tcb = TaskControlBlock::create(
        num_parents,
        max_num_instances,
        max_num_retry,
        num_outputs,
    );
    let ghost mut history = seq![tcb.base.state];
    let mut num_accepted_successes: usize = 0;
    let mut i: usize = 0;
    while i < ops.len()
        invariant
            tcb.inv(),
            num_accepted_successes == tcb.base.num_successes@,
            i <= ops.len(),
            is_history(history),
            history.len() == i + 1,
            history.last() == tcb.base.state,
            history[0] == if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            },
        decreases ops.len() - i,
    {
        match &ops[i] {
            RegularTaskOp::Register { instance_id, fetch_inputs_ok } => {
                let fetch_inputs = if *fetch_inputs_ok {
                    Ok(Vec::new())
                } else {
                    Err(CacheError::Internal(InternalError::TaskInputNotReady))
                };
                let _ = tcb.register_task_instance(*instance_id, fetch_inputs);
            },
            RegularTaskOp::AdmitSuccess { instance_id, num_task_outputs } => {
                let _ = tcb.admit_task_instance_success(*instance_id, *num_task_outputs);
            },
            RegularTaskOp::Succeed { instance_id, num_task_outputs } => {
                if tcb.succeed_task_instance(*instance_id, *num_task_outputs).is_ok() {
                    num_accepted_successes += 1;
                }
            },
            RegularTaskOp::ParentSucceeded => {
                let _ = tcb.record_parent_success();
            },
            RegularTaskOp::Fail { instance_id, error_message } => {
                let _ = tcb.fail_task_instance(*instance_id, error_message.clone());
            },
            RegularTaskOp::ForceRemove { instance_id } => {
                let _ = tcb.force_remove_task_instance(*instance_id);
            },
            RegularTaskOp::Cancel => {
                tcb.cancel_non_terminal();
            },
        }
        proof {
            lemma_history_push(history, tcb.base.state);
            history = history.push(tcb.base.state);
        }
        i += 1;
    }
    (num_accepted_successes, Ghost(history))
}

/// One operation on a commit or cleanup task's TCB.
pub enum TerminationTaskOp {
    Register { instance_id: TaskInstanceId },
    Succeed { instance_id: TaskInstanceId },
    Fail { instance_id: TaskInstanceId, error_message: String },
    ForceRemove { instance_id: TaskInstanceId },
    Cancel,
}

/// Applies `ops` in order to a new commit or cleanup task's TCB, as its mutex serializes them.
///
/// # Returns
///
/// A pair of:
///
/// * The number of success reports that the TCB accepted, which is at most 1.
/// * The TCB's states, starting with `Ready`, which form a C6 history.
fn run_termination_task(
    max_num_instances: usize,
    max_num_retry: usize,
    ops: &Vec<TerminationTaskOp>,
) -> (r: (usize, Ghost<Seq<TaskState>>))
    ensures
        r.0 <= 1,
        is_history(r.1@),
        r.1@.len() == ops.len() + 1,
        r.1@[0] is Ready,
{
    let mut tcb = TerminationTaskControlBlock::create(max_num_instances, max_num_retry);
    let ghost mut history = seq![tcb.base.state];
    let mut num_accepted_successes: usize = 0;
    let mut i: usize = 0;
    while i < ops.len()
        invariant
            tcb.base.inv(),
            num_accepted_successes == tcb.base.num_successes@,
            i <= ops.len(),
            is_history(history),
            history.len() == i + 1,
            history.last() == tcb.base.state,
            history[0] is Ready,
        decreases ops.len() - i,
    {
        match &ops[i] {
            TerminationTaskOp::Register { instance_id } => {
                let _ = tcb.base.register_task_instance(*instance_id);
            },
            TerminationTaskOp::Succeed { instance_id } => {
                if tcb.base.succeed_task_instance(*instance_id).is_ok() {
                    num_accepted_successes += 1;
                }
            },
            TerminationTaskOp::Fail { instance_id, error_message } => {
                let _ = tcb.base.fail_task_instance(*instance_id, error_message.clone());
            },
            TerminationTaskOp::ForceRemove { instance_id } => {
                let _ = tcb.base.force_remove_task_instance(*instance_id);
            },
            TerminationTaskOp::Cancel => {
                tcb.base.cancel_non_terminal();
            },
        }
        proof {
            lemma_history_push(history, tcb.base.state);
            history = history.push(tcb.base.state);
        }
        i += 1;
    }
    (num_accepted_successes, Ghost(history))
}

pub proof fn lemma_history_push(states: Seq<TaskState>, next: TaskState)
    requires
        is_history(states),
        states.len() > 0,
        c6_step(states.last(), next),
    ensures
        is_history(states.push(next)),
{
    let pushed = states.push(next);
    assert forall|k: int| 0 <= k < pushed.len() - 1 implies c6_step(
        #[trigger] pushed[k],
        pushed[k + 1],
    ) by {
        if k < states.len() - 1 {
            assert(c6_step(states[k], states[k + 1]));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Executions that the literal text of C6 does not list
// ---------------------------------------------------------------------------------------------

/// A cancel moves a `Pending` task straight to `Cancelled`.
fn cancel_moves_pending_to_cancelled() {
    let mut tcb = TaskControlBlock::create(1, 1, 0, 0);
    assert(tcb.base.state is Pending);
    tcb.cancel_non_terminal();
    assert(tcb.base.state is Cancelled);
}

/// The instance pool moves a `Running` task back to `Ready` without a retry: with a retry limit
/// of 0, a failure would make the task `Failed`, but a forced removal makes it `Ready`.
fn force_removal_moves_running_to_ready_without_a_retry() {
    let mut tcb = TaskControlBlock::create(0, 1, 0, 0);
    let r = tcb.register_task_instance(7, Ok(Vec::new()));
    assert(r is Ok);
    assert(tcb.base.state is Running);
    let existed = tcb.force_remove_task_instance(7);
    assert(existed);
    assert(tcb.base.instance_pool.live() =~= Set::<TaskInstanceId>::empty());
    assert(tcb.base.state is Ready);
    assert(tcb.base.retry_counter.retry_count == 0);
}

} // verus!
