//! Verus proof of invariant C6, "Task state machine, and one success per task", of the job cache
//! contract (`notionsdoc.md`, §7.2).
//!
//! The file models the task control blocks of `src/cache/task.rs` at commit 38a6fd8 and proves C6
//! for the model. The model keeps the production bodies of the methods of `InstancePool`,
//! `RetryCounter` and `TaskControlBlockBase`. A block comment that starts with the label
//! `Origin Rust:` marks every place where the model differs from production, and says why.
//!
//! # Running
//!
//! From the repository root, with Verus 0.2026.05.03 or later on the path. The file writes the
//! post-state of `&mut` parameters as `final(x)`, which needs a Verus that has the new mutable
//! reference support:
//!
//! ```text
//! verus components/spider-storage/verus/c6_task_state_machine.rs -- --out-dir "$(mktemp -d)"
//! ```
//!
//! A passing run prints `verification results:: N verified, 0 errors`. Verus also writes an
//! executable named after the file, and `--out-dir` keeps it out of the working directory.
//! Adding `--no-cheating` before the file makes Verus reject `assume`, `admit`, `external_body`
//! and `assume_specification` in this file, and the file passes that too.
//!
//! # What is proved
//!
//! The proof has three layers.
//!
//! * [`TaskView`] and the `register`, `admit`, `succeed`, `fail`, `force_remove` and `cancel`
//!   functions are the abstract task state machine. The lemmas state C6 for it:
//!   [`lemma_apply_follows_c6`] (every operation follows the edges of the state machine and keeps
//!   the invariant), [`lemma_terminal_is_final`], [`lemma_one_success`] and
//!   [`lemma_one_success_per_run`] (one success per task),
//!   [`lemma_terminal_task_accepts_no_instance`], [`lemma_unknown_instance_rejected`] and
//!   [`lemma_report_is_never_internal`].
//! * Every method of `TaskControlBlockBase` and `TaskControlBlock` is verified to refine that
//!   machine, so the lemmas cover every step that the modeled code takes. The
//!   `TaskControlBlock` methods add the counter of unfinished parents, whose agreement with the
//!   task state makes the parent-success step move a successor only from `Pending` to `Ready`.
//! * `SharedTaskControlBlock` and `SharedTerminationTaskControlBlock` put each control block
//!   behind a lock whose invariant is the invariant of the control block. Verus checks that every
//!   critical section starts from a value that satisfies the invariant and returns one, so the
//!   guarantees hold in every interleaving of the critical sections. Production holds a task's
//!   lock while it locks each successor. The model runs the successor step as a critical section
//!   of its own, which allows more interleavings than production does.
//!
//! The scenario functions at the end replay the straggler and duplicate-report cases of §8.8 (a)
//! and §8.9. They also show that the contracts can be satisfied.
//!
//! # Reading of C6
//!
//! Read as an edge list, §7.2 omits `Pending → Cancelled` and `Ready → Cancelled`. The code takes
//! both, and §8.5 says "a non-terminal task becomes `Cancelled`". [`c6_listed_edge`] is the
//! literal list, [`c6_edge`] adds the two cancel edges, and the proof uses [`c6_edge`].
//! [`cancel_takes_edges_that_c6_does_not_list`] checks that the code takes the two extra edges.
//!
//! # What is assumed
//!
//! * The model is a hand-written copy. Nothing checks that it stays equal to `task.rs`.
//! * `SharedTaskControlBlock::reset` is left out, as instructed: the proof assumes that it never
//!   runs. Nothing in the workspace calls it.
//! * `tokio::sync::Mutex` is modeled by the exclusive mode of vstd's `RwLock`. This assumes
//!   that every access to a task's fields goes through the mutex, which the type of `inner`
//!   enforces, and that the mutex gives mutual exclusion.
//! * `fetch_inputs` is an argument of `TaskControlBlock::register_task_instance`: it only reads
//!   the input slots, so its outcome is the only thing that matters.
//! * The vstd specifications that the model uses are trusted: `HashSet<u64>` with the hash axioms
//!   for `u64` and `RandomState`, `String::clone` and `String::eq`, `str::to_owned`, `Into`, and
//!   the `RwLock`. So are Verus and Z3.
//! * vstd's `RwLock` does not check that locks are free of deadlock, so deadlock freedom (§8.6)
//!   is not covered.
//! * Only a task's own bookkeeping is covered. Which tasks become ready, and when the job counter
//!   reaches 0, belong to C7, and the hint discipline belongs to C11 to C13.

use std::collections::HashSet;

use vstd::prelude::*;
use vstd::rwlock::RwLock;
use vstd::rwlock::RwLockPredicate;
use vstd::std_specs::cmp::PartialEqSpec;
use vstd::std_specs::convert::FromSpecImpl;

verus! {

broadcast use vstd::std_specs::hash::group_hash_axioms;

pub type TaskInstanceId = u64;

/* `String` is not `Structural`, so the derived `Clone`, `PartialEq` and `Eq` of the production
 * type cannot be verified. The impls below behave like the derived ones.
 * Origin Rust: #[derive(Debug, Clone, Eq, PartialEq)]
 */
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed(String),
    Cancelled,
}

impl TaskState {
    pub open spec fn is_terminal_spec(&self) -> bool {
        self is Succeeded || self is Failed || self is Cancelled
    }

    /// # Returns
    ///
    /// Whether the state is terminal: `Succeeded`, `Failed` or `Cancelled`.
    #[verifier::when_used_as_spec(is_terminal_spec)]
    pub const fn is_terminal(&self) -> (r: bool)
        ensures
            r == self.is_terminal_spec(),
    {
        matches!(self, Self::Succeeded | Self::Failed(..) | Self::Cancelled)
    }

    pub open spec fn same_spec(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pending, Self::Pending) => true,
            (Self::Ready, Self::Ready) => true,
            (Self::Running, Self::Running) => true,
            (Self::Succeeded, Self::Succeeded) => true,
            (Self::Failed(a), Self::Failed(b)) => a@ == b@,
            (Self::Cancelled, Self::Cancelled) => true,
            _ => false,
        }
    }
}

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

impl PartialEq for TaskState {
    fn eq(&self, other: &Self) -> (r: bool)
        ensures
            r == self.same_spec(other),
    {
        match (self, other) {
            (Self::Pending, Self::Pending) => true,
            (Self::Ready, Self::Ready) => true,
            (Self::Running, Self::Running) => true,
            (Self::Succeeded, Self::Succeeded) => true,
            (Self::Failed(a), Self::Failed(b)) => a.eq(b),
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
        self.same_spec(other)
    }
}

impl Eq for TaskState {

}

/* Only the variants that the modeled code constructs are kept, and `From` is written out where
 * production derives it with `thiserror`.
 * Origin Rust: crate::cache::error::{CacheError, InternalError, StaleStateError}
 */
pub enum StaleStateError {
    TaskInstanceLimitExceeded,
    TaskAlreadyTerminated(TaskState),
    InvalidTaskInstanceId,
}

pub enum InternalError {
    TaskNotRunning,
    TaskNotReady,
    TaskGraphCorrupted(String),
}

pub enum CacheError {
    Internal(InternalError),
    StaleState(StaleStateError),
}

impl From<InternalError> for CacheError {
    fn from(error: InternalError) -> (r: Self)
        ensures
            r == CacheError::Internal(error),
    {
        Self::Internal(error)
    }
}

impl FromSpecImpl<InternalError> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(error: InternalError) -> CacheError {
        CacheError::Internal(error)
    }
}

impl From<StaleStateError> for CacheError {
    fn from(error: StaleStateError) -> (r: Self)
        ensures
            r == CacheError::StaleState(error),
    {
        Self::StaleState(error)
    }
}

impl FromSpecImpl<StaleStateError> for CacheError {
    open spec fn obeys_from_spec() -> bool {
        true
    }

    open spec fn from_spec(error: StaleStateError) -> CacheError {
        CacheError::StaleState(error)
    }
}

/// A pool of task instances that are currently running the same task.
struct InstancePool {
    instance_ids: HashSet<TaskInstanceId>,
    max_num_instances: usize,
}

impl InstancePool {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// An empty pool that admits at most `max_num_instances` instances.
    ///
    /* The production factory clamps the limit to at least 1, and `std::cmp::max` has no vstd
     * specification. The model keeps the limit as given, so every property proved here holds for
     * any limit, including the clamped one.
     * Origin Rust: max_num_instances: max(max_num_instances, 1),
     */
    fn create(max_num_instances: usize) -> (r: Self)
        ensures
            r.instance_ids@ == Set::<TaskInstanceId>::empty(),
            r.max_num_instances == max_num_instances,
    {
        Self { instance_ids: HashSet::new(), max_num_instances }
    }

    /// # Returns
    ///
    /// Whether the number of living task instances has reached the upper limit.
    fn is_full(&self) -> (r: bool)
        ensures
            r == (self.instance_ids@.len() >= self.max_num_instances),
    {
        self.instance_ids.len() >= self.max_num_instances
    }

    /// Adds a task instance to the pool.
    fn add(&mut self, instance_id: TaskInstanceId)
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.insert(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.insert(instance_id);
    }

    /// Removes a task instance from the pool.
    ///
    /// # Returns
    ///
    /// Whether the instance has been found and removed from the pool.
    fn remove(&mut self, instance_id: TaskInstanceId) -> (r: bool)
        ensures
            r == old(self).instance_ids@.contains(instance_id),
            final(self).instance_ids@ == old(self).instance_ids@.remove(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.remove(&instance_id)
    }

    /// # Returns
    ///
    /// Whether the task instance is in the pool.
    fn contains(&self, instance_id: TaskInstanceId) -> (r: bool)
        ensures
            r == self.instance_ids@.contains(instance_id),
    {
        self.instance_ids.contains(&instance_id)
    }

    /// # Returns
    ///
    /// Whether the pool has no living task instance.
    fn is_empty(&self) -> (r: bool)
        ensures
            r == self.instance_ids@.is_empty(),
    {
        self.instance_ids.is_empty()
    }
}

/// A counter for tracking the number of retries left for a task.
struct RetryCounter {
    max_num_retries_allowed: usize,
    retry_count: usize,
}

impl RetryCounter {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// A counter with all `max_num_retries_allowed` retries left.
    const fn new(max_num_retries_allowed: usize) -> (r: Self)
        ensures
            r.retry_count == max_num_retries_allowed,
    {
        Self { max_num_retries_allowed, retry_count: max_num_retries_allowed }
    }

    /// Consumes one retry if any is left.
    ///
    /// # Returns
    ///
    /// The number of retries left before the call. 0 means that the retries are exhausted.
    const fn retry(&mut self) -> (r: usize)
        ensures
            r == old(self).retry_count,
            final(self).retry_count == (if old(self).retry_count == 0 {
                0
            } else {
                (old(self).retry_count - 1) as usize
            }),
    {
        if self.retry_count == 0 {
            return 0;
        }
        let num_retries_left = self.retry_count;
        self.retry_count -= 1;
        num_retries_left
    }
}

/// The part of a task's bookkeeping that C6 talks about: the state, the live instances, the
/// instance limit and the retries left.
pub ghost struct TaskView {
    pub state: TaskState,
    pub live: Set<TaskInstanceId>,
    pub limit: int,
    pub retries_left: int,
}

/// An operation on a task's bookkeeping. Each variant is one operation of the task control
/// blocks, with its arguments.
pub enum Op {
    Register(TaskInstanceId),
    Admit(TaskInstanceId),
    Succeed(TaskInstanceId),
    Fail(TaskInstanceId, String),
    ForceRemove(TaskInstanceId),
    Cancel,
}

impl TaskView {
    /// The invariant that the operations maintain: a task that has not started has no live
    /// instance.
    pub open spec fn inv(self) -> bool {
        (self.state is Pending || self.state is Ready) ==> self.live.is_empty()
    }

    /// The checks of an instance registration, in order (§8.5, "Register an instance"): terminal
    /// task, task not started, instance limit reached.
    pub open spec fn registration_check(self) -> Result<(), CacheError> {
        if self.state.is_terminal() {
            Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(self.state)))
        } else if !(self.state is Ready || self.state is Running) {
            Err(CacheError::Internal(InternalError::TaskNotReady))
        } else if self.live.len() >= self.limit {
            Err(CacheError::StaleState(StaleStateError::TaskInstanceLimitExceeded))
        } else {
            Ok(())
        }
    }

    /// The checks of a report from an instance, in order (§8.5, "Succeed", checks 2 to 4):
    /// unknown instance, terminal task, task not running.
    pub open spec fn report_check(self, instance_id: TaskInstanceId) -> Result<(), CacheError> {
        if !self.live.contains(instance_id) {
            Err(CacheError::StaleState(StaleStateError::InvalidTaskInstanceId))
        } else if self.state.is_terminal() {
            Err(CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(self.state)))
        } else if !(self.state is Running) {
            Err(CacheError::Internal(InternalError::TaskNotRunning))
        } else {
            Ok(())
        }
    }

    pub open spec fn register(self, instance_id: TaskInstanceId) -> TaskView {
        if self.registration_check() is Ok {
            TaskView { state: TaskState::Running, live: self.live.insert(instance_id), ..self }
        } else {
            self
        }
    }

    pub open spec fn admit(self, instance_id: TaskInstanceId) -> TaskView {
        if self.live.contains(instance_id) && self.state.is_terminal() {
            TaskView { live: self.live.remove(instance_id), ..self }
        } else {
            self
        }
    }

    pub open spec fn succeed(self, instance_id: TaskInstanceId) -> TaskView {
        TaskView {
            state: if self.report_check(instance_id) is Ok {
                TaskState::Succeeded
            } else {
                self.state
            },
            live: self.live.remove(instance_id),
            ..self
        }
    }

    pub open spec fn fail(self, instance_id: TaskInstanceId, error_message: String) -> TaskView {
        let live = self.live.remove(instance_id);
        if self.report_check(instance_id) is Ok {
            if self.retries_left > 0 {
                TaskView {
                    state: if live.is_empty() {
                        TaskState::Ready
                    } else {
                        TaskState::Running
                    },
                    live,
                    retries_left: self.retries_left - 1,
                    ..self
                }
            } else {
                TaskView { state: TaskState::Failed(error_message), live, ..self }
            }
        } else {
            TaskView { live, ..self }
        }
    }

    pub open spec fn fail_result(
        self,
        instance_id: TaskInstanceId,
        error_message: String,
    ) -> Result<TaskState, CacheError> {
        match self.report_check(instance_id) {
            Ok(()) => Ok(self.fail(instance_id, error_message).state),
            Err(error) => Err(error),
        }
    }

    pub open spec fn force_remove(self, instance_id: TaskInstanceId) -> TaskView {
        let live = self.live.remove(instance_id);
        TaskView {
            state: if self.live.contains(instance_id) && self.state is Running && live.is_empty() {
                TaskState::Ready
            } else {
                self.state
            },
            live,
            ..self
        }
    }

    pub open spec fn cancel(self) -> TaskView {
        TaskView {
            state: if self.state.is_terminal() {
                self.state
            } else {
                TaskState::Cancelled
            },
            ..self
        }
    }

    pub open spec fn apply(self, op: Op) -> TaskView {
        match op {
            Op::Register(instance_id) => self.register(instance_id),
            Op::Admit(instance_id) => self.admit(instance_id),
            Op::Succeed(instance_id) => self.succeed(instance_id),
            Op::Fail(instance_id, error_message) => self.fail(instance_id, error_message),
            Op::ForceRemove(instance_id) => self.force_remove(instance_id),
            Op::Cancel => self.cancel(),
        }
    }

    /// Whether `op` is a success report that the task accepts.
    pub open spec fn accepts_success(self, op: Op) -> bool {
        match op {
            Op::Succeed(instance_id) => self.report_check(instance_id) is Ok,
            _ => false,
        }
    }

    /// The view after the operations `ops`, applied in order.
    pub open spec fn run(self, ops: Seq<Op>) -> TaskView
        decreases ops.len(),
    {
        if ops.len() == 0 {
            self
        } else {
            self.apply(ops[0]).run(ops.drop_first())
        }
    }

    /// The number of success reports that the task accepts while it runs `ops`.
    pub open spec fn num_accepted_successes(self, ops: Seq<Op>) -> nat
        decreases ops.len(),
    {
        if ops.len() == 0 {
            0
        } else {
            (if self.accepts_success(ops[0]) {
                1nat
            } else {
                0nat
            }) + self.apply(ops[0]).num_accepted_successes(ops.drop_first())
        }
    }
}

/// The edges that §7.2 lists for C6, read literally: `Pending → Ready → Running → Succeeded`,
/// `Failed` or `Cancelled`, with `Running → Ready` on a retry.
pub open spec fn c6_listed_edge(from: TaskState, to: TaskState) -> bool {
    ||| from is Pending && to is Ready
    ||| from is Ready && to is Running
    ||| from is Running && (to is Succeeded || to is Failed || to is Cancelled)
    ||| from is Running && to is Ready
}

/// The edges that the code takes: the listed ones, plus the cancel of a task that has not started
/// (§8.5, "Cancel": a non-terminal task becomes `Cancelled`).
pub open spec fn c6_edge(from: TaskState, to: TaskState) -> bool {
    ||| c6_listed_edge(from, to)
    ||| (from is Pending || from is Ready) && to is Cancelled
}

/// What C6 allows one operation to do: the state stays or follows an edge, and a terminal task
/// gains no live instance.
pub open spec fn c6_step(pre: TaskView, post: TaskView) -> bool {
    &&& pre.state == post.state || c6_edge(pre.state, post.state)
    &&& pre.state.is_terminal() ==> post.live.subset_of(pre.live)
}

pub broadcast proof fn lemma_empty_remove(live: Set<TaskInstanceId>, instance_id: TaskInstanceId)
    requires
        live.is_empty(),
    ensures
        #[trigger] live.remove(instance_id).is_empty(),
{
    assert(live.remove(instance_id) =~= Set::<TaskInstanceId>::empty());
}

/// Every operation follows C6's state machine, and keeps the invariant.
pub proof fn lemma_apply_follows_c6(view: TaskView, op: Op)
    requires
        view.inv(),
    ensures
        c6_step(view, view.apply(op)),
        view.apply(op).inv(),
{
    broadcast use lemma_empty_remove;

}

/// Terminal states are final: a step that starts in a terminal state ends in the same state.
pub proof fn lemma_terminal_is_final(pre: TaskView, post: TaskView)
    requires
        c6_step(pre, post),
        pre.state.is_terminal(),
    ensures
        post.state == pre.state,
{
}

/// One success per task: a task accepts a success report only while it is `Running`, and then
/// becomes `Succeeded`, and no other operation moves a task into `Succeeded`. With
/// [`lemma_terminal_is_final`], a second success report is rejected.
pub proof fn lemma_one_success(view: TaskView, op: Op)
    ensures
        view.accepts_success(op) ==> view.state is Running && view.apply(op).state is Succeeded,
        view.apply(op).state is Succeeded && !(view.state is Succeeded) ==> view.accepts_success(
            op,
        ),
        view.state is Succeeded ==> !view.accepts_success(op),
{
}

/// A terminal task accepts no new instance: the registration is rejected as stale and changes
/// nothing.
pub proof fn lemma_terminal_task_accepts_no_instance(view: TaskView, instance_id: TaskInstanceId)
    requires
        view.state.is_terminal(),
    ensures
        view.registration_check() == Err::<(), CacheError>(
            CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(view.state)),
        ),
        view.register(instance_id) == view,
{
}

/// An unknown instance is rejected as stale, and its report changes nothing.
pub proof fn lemma_unknown_instance_rejected(
    view: TaskView,
    instance_id: TaskInstanceId,
    error_message: String,
)
    requires
        !view.live.contains(instance_id),
    ensures
        view.report_check(instance_id) == Err::<(), CacheError>(
            CacheError::StaleState(StaleStateError::InvalidTaskInstanceId),
        ),
        view.fail_result(instance_id, error_message) == Err::<TaskState, CacheError>(
            CacheError::StaleState(StaleStateError::InvalidTaskInstanceId),
        ),
        view.admit(instance_id) == view,
        view.succeed(instance_id) == view,
        view.fail(instance_id, error_message) == view,
        view.force_remove(instance_id) == view,
{
    assert(view.live.remove(instance_id) =~= view.live);
}

/// The internal check "task not running" never fires for a task whose bookkeeping the
/// operations maintain: an instance is live only in a `Running` or terminal task.
pub proof fn lemma_report_is_never_internal(view: TaskView, instance_id: TaskInstanceId)
    requires
        view.inv(),
    ensures
        view.report_check(instance_id) != Err::<(), CacheError>(
            CacheError::Internal(InternalError::TaskNotRunning),
        ),
{
}

/// One success per task, over every run: from a task that satisfies the invariant, any sequence
/// of operations keeps the invariant, and the task accepts at most one success report in the
/// sequence, and none when it is already terminal.
pub proof fn lemma_one_success_per_run(view: TaskView, ops: Seq<Op>)
    requires
        view.inv(),
    ensures
        view.run(ops).inv(),
        view.num_accepted_successes(ops) <= (if view.state.is_terminal() {
            0nat
        } else {
            1nat
        }),
    decreases ops.len(),
{
    if ops.len() > 0 {
        let next = view.apply(ops[0]);
        lemma_apply_follows_c6(view, ops[0]);
        lemma_one_success(view, ops[0]);
        if view.state.is_terminal() {
            lemma_terminal_is_final(view, next);
        }
        lemma_one_success_per_run(next, ops.drop_first());
    }
}

/// The basic control block for a task in the task graph.
///
/// The TDL context and the timeout policy are left out: no operation reads them to decide a state
/// change.
struct TaskControlBlockBase {
    state: TaskState,
    instance_pool: InstancePool,
    retry_counter: RetryCounter,
}

impl View for TaskControlBlockBase {
    type V = TaskView;

    closed spec fn view(&self) -> TaskView {
        TaskView {
            state: self.state,
            live: self.instance_pool.instance_ids@,
            limit: self.instance_pool.max_num_instances as int,
            retries_left: self.retry_counter.retry_count as int,
        }
    }
}

impl TaskControlBlockBase {
    /// Factory function.
    ///
    /// # Returns
    ///
    /// A control block in `state`, with no live instance.
    ///
    /* Production builds this struct literal inline, in `SharedTaskControlBlock::create` and in
     * `SharedTerminationTaskControlBlock::create`.
     * Origin Rust:
     *     let instance_pool =
     *         InstancePool::create(task.get_execution_policy().max_num_instances as usize);
     *     let retry_counter =
     *         RetryCounter::new(task.get_execution_policy().max_num_retry as usize);
     *     ...
     *     TaskControlBlockBase { state, tdl_context, instance_pool, retry_counter, timeout_policy }
     */
    fn create(state: TaskState, max_num_instances: usize, max_num_retries: usize) -> (r: Self)
        ensures
            r@ == (TaskView {
                state,
                live: Set::<TaskInstanceId>::empty(),
                limit: max_num_instances as int,
                retries_left: max_num_retries as int,
            }),
            r@.inv(),
    {
        Self {
            state,
            instance_pool: InstancePool::create(max_num_instances),
            retry_counter: RetryCounter::new(max_num_retries),
        }
    }

    /// Registers a new task instance, which makes the task `Running`. Rejects the instance as
    /// [`TaskView::registration_check`] does.
    fn register_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: Result<(), CacheError>)
        requires
            old(self)@.inv(),
        ensures
            r == old(self)@.registration_check(),
            final(self)@ == old(self)@.register(instance_id),
            final(self)@.inv(),
            c6_step(old(self)@, final(self)@),
    {
        self.ensure_registrable()?;
        self.add_task_instance(instance_id);
        Ok(())
    }

    /// Ensures that a new task instance can register. Rejects as [`TaskView::registration_check`]
    /// does.
    fn ensure_registrable(&self) -> (r: Result<(), CacheError>)
        ensures
            r == self@.registration_check(),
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

    /// Adds a task instance that [`Self::ensure_registrable`] admitted, and makes the task
    /// `Running`.
    fn add_task_instance(&mut self, instance_id: TaskInstanceId)
        requires
            old(self)@.registration_check() is Ok,
        ensures
            final(self)@ == old(self)@.register(instance_id),
            c6_step(old(self)@, final(self)@),
    {
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
    }

    /// Ensures that a task instance can succeed, and removes it from the pool if the task has
    /// terminated. Rejects as [`TaskView::report_check`] does.
    fn admit_success(&mut self, instance_id: TaskInstanceId) -> (r: Result<(), CacheError>)
        requires
            old(self)@.inv(),
        ensures
            r == old(self)@.report_check(instance_id),
            final(self)@ == old(self)@.admit(instance_id),
            final(self)@.inv(),
            c6_step(old(self)@, final(self)@),
    {
        proof {
            broadcast use lemma_empty_remove;
        }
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

    /// Accepts the success of a live instance of a `Running` task, which becomes `Succeeded`. The
    /// instance leaves the pool even when the report is rejected. Rejects as
    /// [`TaskView::report_check`] does.
    fn succeed_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: Result<(), CacheError>)
        requires
            old(self)@.inv(),
        ensures
            r == old(self)@.report_check(instance_id),
            final(self)@ == old(self)@.succeed(instance_id),
            final(self)@.inv(),
            c6_step(old(self)@, final(self)@),
    {
        proof {
            broadcast use lemma_empty_remove;
        }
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

    /// Accepts the failure of a live instance of a `Running` task. With a retry left, the task
    /// becomes `Ready` if no other instance lives, else it stays `Running`. Without one, it becomes
    /// `Failed`. Rejects as [`TaskView::report_check`] does.
    ///
    /// # Returns
    ///
    /// The new state of the task on success.
    fn fail_task_instance(
        &mut self,
        task_instance_id: TaskInstanceId,
        error_message: String,
    ) -> (r: Result<TaskState, CacheError>)
        requires
            old(self)@.inv(),
        ensures
            r == old(self)@.fail_result(task_instance_id, error_message),
            final(self)@ == old(self)@.fail(task_instance_id, error_message),
            final(self)@.inv(),
            c6_step(old(self)@, final(self)@),
    {
        proof {
            broadcast use lemma_empty_remove;
        }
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

    /// Removes a task instance that the instance pool dropped. A `Running` task whose last
    /// instance leaves returns to `Ready`.
    ///
    /// # Returns
    ///
    /// Whether the task instance was found and removed from the pool.
    fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> (existed: bool)
        requires
            old(self)@.inv(),
        ensures
            existed == old(self)@.live.contains(instance_id),
            final(self)@ == old(self)@.force_remove(instance_id),
            final(self)@.inv(),
            c6_step(old(self)@, final(self)@),
    {
        proof {
            broadcast use lemma_empty_remove;
        }
        let existed = self.instance_pool.remove(instance_id);
        if existed && self.state == TaskState::Running && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
        }
        existed
    }

    /// Cancels the task if it has not terminated.
    fn cancel_non_terminal(&mut self)
        requires
            old(self)@.inv(),
        ensures
            final(self)@ == old(self)@.cancel(),
            final(self)@.inv(),
            c6_step(old(self)@, final(self)@),
    {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }
}

/// A regular task is `Pending` exactly while it has unfinished parents and has not terminated.
pub open spec fn count_relation(state: TaskState, unfinished_parents: int) -> bool {
    state is Pending <==> (unfinished_parents > 0 && !state.is_terminal())
}

/// The control block for a regular task in the task graph, containing the basic control block and
/// the counter of unfinished parents.
///
/// The successors, the input readers, the output writers and the prepared children are left out:
/// no state change reads them. `num_parents` is left out too, because only
/// `SharedTaskControlBlock::reset` reads it, and the proof assumes that `reset` never runs.
struct TaskControlBlock {
    base: TaskControlBlockBase,
    num_unfinished_parents: usize,
}

impl TaskControlBlock {
    /// The invariant that the operations maintain: the invariant of the basic control block, and
    /// the agreement of the state with the counter of unfinished parents.
    spec fn inv(self) -> bool {
        &&& self.base@.inv()
        &&& count_relation(self.base@.state, self.num_unfinished_parents as int)
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// The control block of a task with `num_parents` parents: `Pending` if it has any, else
    /// `Ready`.
    ///
    /* Production builds the control block inside `SharedTaskControlBlock::create`, which is
     * `async`, reads the task graph and returns a `Result`. The model keeps the part that sets the
     * initial state.
     * Origin Rust:
     *     let num_parents = task.get_parent_indices().len();
     *     let state = if num_parents == 0 { TaskState::Ready } else { TaskState::Pending };
     *     ...
     *     num_parents,
     *     num_unfinished_parents: num_parents,
     */
    fn create(num_parents: usize, max_num_instances: usize, max_num_retries: usize) -> (r: Self)
        ensures
            r.inv(),
            r.base@ == (TaskView {
                state: if num_parents == 0 {
                    TaskState::Ready
                } else {
                    TaskState::Pending
                },
                live: Set::<TaskInstanceId>::empty(),
                limit: max_num_instances as int,
                retries_left: max_num_retries as int,
            }),
            r.num_unfinished_parents == num_parents,
    {
        let state = if num_parents == 0 { TaskState::Ready } else { TaskState::Pending };
        Self {
            base: TaskControlBlockBase::create(state, max_num_instances, max_num_retries),
            num_unfinished_parents: num_parents,
        }
    }

    /* `fetch_inputs` reads the input slots under the task's lock. It takes `&self`, so it cannot
     * change `base`. The model takes its outcome as an argument, so that the proof covers every
     * outcome.
     * Origin Rust:
     *     tcb.base.ensure_registrable()?;
     *     let serialized_task_io = tcb.fetch_inputs().await?;
     *     tcb.base.add_task_instance(instance_id);
     */
    /// Runs the critical section of `SharedTaskControlBlock::register_task_instance`.
    fn register_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
        fetched_inputs: Result<(), CacheError>,
    ) -> (r: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            c6_step(old(self).base@, final(self).base@),
            old(self).base@.registration_check() is Err ==> r
                == old(self).base@.registration_check() && final(self).base@ == old(self).base@,
            old(self).base@.registration_check() is Ok ==> r == fetched_inputs
                && final(self).base@ == (if fetched_inputs is Ok {
                old(self).base@.register(instance_id)
            } else {
                old(self).base@
            }),
    {
        self.base.ensure_registrable()?;
        fetched_inputs?;
        self.base.add_task_instance(instance_id);
        Ok(())
    }

    /* The check of the number of outputs comes first in production. It reads the outputs, not the
     * state, so the model leaves it out.
     * Origin Rust:
     *     if num_task_outputs != tcb.outputs.len() {
     *         return Err(ReportRejection::OutputsLengthMismatch { .. }.into());
     *     }
     *     tcb.base.admit_success(instance_id)
     */
    /// Runs the critical section of `SharedTaskControlBlock::admit_task_instance_success`.
    fn admit_task_instance_success(&mut self, instance_id: TaskInstanceId) -> (r: Result<
        (),
        CacheError,
    >)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            r == old(self).base@.report_check(instance_id),
            final(self).base@ == old(self).base@.admit(instance_id),
            c6_step(old(self).base@, final(self).base@),
    {
        self.base.admit_success(instance_id)
    }

    /* The model keeps the step on the task's own state. In production the check of the number of
     * outputs comes before it, and the writes of the outputs and of the prepared children, the
     * hook and the loop over the successors come after it, with the lock still held. The loop is
     * `on_parent_succeeded` below, once per successor.
     * Origin Rust:
     *     tcb.base.succeed_task_instance(instance_id)?;
     */
    /// Runs the step of `SharedTaskControlBlock::succeed_task_instance` on the task's own state.
    fn succeed_task_instance(&mut self, instance_id: TaskInstanceId) -> (r: Result<(), CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            r == old(self).base@.report_check(instance_id),
            final(self).base@ == old(self).base@.succeed(instance_id),
            c6_step(old(self).base@, final(self).base@),
    {
        self.base.succeed_task_instance(instance_id)
    }

    /// Runs the critical section of `SharedTaskControlBlock::fail_task_instance`.
    fn fail_task_instance(
        &mut self,
        instance_id: TaskInstanceId,
        error_message: String,
    ) -> (r: Result<TaskState, CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            r == old(self).base@.fail_result(instance_id, error_message),
            final(self).base@ == old(self).base@.fail(instance_id, error_message),
            c6_step(old(self).base@, final(self).base@),
    {
        self.base.fail_task_instance(instance_id, error_message)
    }

    /// Runs the critical section of `SharedTaskControlBlock::force_remove_task_instance`.
    fn force_remove_task_instance(&mut self, instance_id: TaskInstanceId) -> (existed: bool)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            existed == old(self).base@.live.contains(instance_id),
            final(self).base@ == old(self).base@.force_remove(instance_id),
            c6_step(old(self).base@, final(self).base@),
    {
        self.base.force_remove_task_instance(instance_id)
    }

    /// Runs the critical section of `SharedTaskControlBlock::cancel_non_terminal`.
    fn cancel_non_terminal(&mut self)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            final(self).base@ == old(self).base@.cancel(),
            c6_step(old(self).base@, final(self).base@),
    {
        self.base.cancel_non_terminal()
    }

    /* Production runs this step inline, in the loop over the successors in
     * `SharedTaskControlBlock::succeed_task_instance`, under the successor's own lock.
     * Origin Rust:
     *     let mut child_tcb = child.inner.lock().await;
     *     if child_tcb.num_unfinished_parents == 0 {
     *         return Err(InternalError::TaskGraphCorrupted("...".to_owned()).into());
     *     }
     *     child_tcb.num_unfinished_parents -= 1;
     *     if child_tcb.num_unfinished_parents != 0 {
     *         continue;
     *     }
     *     if child_tcb.base.state.is_terminal() {
     *         return Err(InternalError::TaskGraphCorrupted("...".to_owned()).into());
     *     }
     *     child_tcb.base.state = TaskState::Ready;
     *     drop(child_tcb);
     *     ready_child_indices.push(child.index);
     */
    /// Counts one succeeded parent of this task.
    ///
    /// # Returns
    ///
    /// Whether the task became `Ready`, on success.
    fn on_parent_succeeded(&mut self) -> (r: Result<bool, CacheError>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            c6_step(old(self).base@, final(self).base@),
            final(self).base@.live == old(self).base@.live,
            old(self).num_unfinished_parents == 0 ==> r is Err && final(self).num_unfinished_parents
                == 0 && final(self).base@ == old(self).base@,
            old(self).num_unfinished_parents > 1 ==> r == Ok::<bool, CacheError>(false)
                && final(self).num_unfinished_parents == old(self).num_unfinished_parents - 1
                && final(self).base@ == old(self).base@,
            old(self).num_unfinished_parents == 1 && old(self).base@.state.is_terminal() ==> r
                is Err && final(self).num_unfinished_parents == 0 && final(self).base@
                == old(self).base@,
            old(self).num_unfinished_parents == 1 && !old(self).base@.state.is_terminal() ==> r
                == Ok::<bool, CacheError>(true) && old(self).base@.state is Pending
                && final(self).num_unfinished_parents == 0 && final(self).base@.state is Ready,
    {
        if self.num_unfinished_parents == 0 {
            return Err(
                InternalError::TaskGraphCorrupted(
                    "child task has no unfinished parents remaining when processing parent \
                     completion"
                        .to_owned(),
                ).into(),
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
                     completion"
                        .to_owned(),
                ).into(),
            );
        }
        self.base.state = TaskState::Ready;
        Ok(true)
    }
}

/// The invariant of a regular task's lock: every value that the lock holds satisfies
/// [`TaskControlBlock::inv`].
pub struct TaskLockInv;

impl RwLockPredicate<TaskControlBlock> for TaskLockInv {
    closed spec fn inv(self, tcb: TaskControlBlock) -> bool {
        tcb.inv()
    }
}

/* `tokio::sync::Mutex` has no Verus model. The model uses the exclusive mode of vstd's verified
 * `RwLock` instead: `acquire_write` stands for `lock().await`, and `release_write` for the drop of
 * the guard. Every critical section starts from a value that satisfies the invariant and must
 * return one. Each critical section is a method of `TaskControlBlock`, so a `?` inside it
 * returns before the lock is released, as the drop of the guard does in production.
 * Origin Rust:
 *     pub struct SharedTaskControlBlock {
 *         index: TaskIndex,
 *         inner: Arc<tokio::sync::Mutex<TaskControlBlock>>,
 *     }
 */
pub struct SharedTaskControlBlock {
    inner: RwLock<TaskControlBlock, TaskLockInv>,
}

impl SharedTaskControlBlock {
    #[verifier::type_invariant]
    spec fn lock_holds_task_invariant(self) -> bool {
        self.inner.pred() == TaskLockInv
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// A shareable control block for a task with `num_parents` parents.
    pub fn create(num_parents: usize, max_num_instances: usize, max_num_retries: usize) -> Self {
        let tcb = TaskControlBlock::create(num_parents, max_num_instances, max_num_retries);
        Self { inner: RwLock::new(tcb, Ghost(TaskLockInv)) }
    }

    /// Locks the task and runs [`TaskControlBlock::register_task_instance`].
    pub fn register_task_instance(
        &self,
        instance_id: TaskInstanceId,
        fetched_inputs: Result<(), CacheError>,
    ) -> Result<(), CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        let r = tcb.register_task_instance(instance_id, fetched_inputs);
        write_handle.release_write(tcb);
        r
    }

    /// Locks the task and runs [`TaskControlBlock::admit_task_instance_success`].
    pub fn admit_task_instance_success(
        &self,
        instance_id: TaskInstanceId,
    ) -> Result<(), CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        let r = tcb.admit_task_instance_success(instance_id);
        write_handle.release_write(tcb);
        r
    }

    /// Locks the task and runs [`TaskControlBlock::succeed_task_instance`].
    pub fn succeed_task_instance(&self, instance_id: TaskInstanceId) -> Result<(), CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        let r = tcb.succeed_task_instance(instance_id);
        write_handle.release_write(tcb);
        r
    }

    /// Locks the task and runs [`TaskControlBlock::fail_task_instance`].
    pub fn fail_task_instance(
        &self,
        instance_id: TaskInstanceId,
        error_message: String,
    ) -> Result<TaskState, CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        let r = tcb.fail_task_instance(instance_id, error_message);
        write_handle.release_write(tcb);
        r
    }

    /// Locks the task and runs [`TaskControlBlock::force_remove_task_instance`].
    pub fn force_remove_task_instance(&self, instance_id: TaskInstanceId) -> bool {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        let existed = tcb.force_remove_task_instance(instance_id);
        write_handle.release_write(tcb);
        existed
    }

    /// Locks the task and runs [`TaskControlBlock::cancel_non_terminal`].
    pub fn cancel_non_terminal(&self) {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        tcb.cancel_non_terminal();
        write_handle.release_write(tcb);
    }

    /// Locks the task and runs [`TaskControlBlock::on_parent_succeeded`].
    pub fn on_parent_succeeded(&self) -> Result<bool, CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut tcb, write_handle) = self.inner.acquire_write();
        let r = tcb.on_parent_succeeded();
        write_handle.release_write(tcb);
        r
    }
}

/// The invariant of a termination task's lock: every value that the lock holds satisfies the
/// invariant of the basic control block.
pub struct TerminationTaskLockInv;

impl RwLockPredicate<TaskControlBlockBase> for TerminationTaskLockInv {
    closed spec fn inv(self, base: TaskControlBlockBase) -> bool {
        base@.inv()
    }
}

/* A termination task is the commit or the cleanup task of a job. Its control block is the basic
 * control block alone, and it always starts `Ready`.
 * Origin Rust:
 *     pub struct SharedTerminationTaskControlBlock {
 *         inner: Arc<tokio::sync::Mutex<TerminationTaskControlBlock>>,
 *     }
 */
pub struct SharedTerminationTaskControlBlock {
    inner: RwLock<TaskControlBlockBase, TerminationTaskLockInv>,
}

impl SharedTerminationTaskControlBlock {
    #[verifier::type_invariant]
    spec fn lock_holds_task_invariant(self) -> bool {
        self.inner.pred() == TerminationTaskLockInv
    }

    /// Factory function.
    ///
    /// # Returns
    ///
    /// A shareable control block for a termination task, which starts `Ready`.
    pub fn create(max_num_instances: usize, max_num_retries: usize) -> Self {
        let base = TaskControlBlockBase::create(
            TaskState::Ready,
            max_num_instances,
            max_num_retries,
        );
        Self { inner: RwLock::new(base, Ghost(TerminationTaskLockInv)) }
    }

    /// Locks the task and runs [`TaskControlBlockBase::register_task_instance`].
    pub fn register_task_instance(&self, instance_id: TaskInstanceId) -> Result<(), CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut base, write_handle) = self.inner.acquire_write();
        let r = base.register_task_instance(instance_id);
        write_handle.release_write(base);
        r
    }

    /// Locks the task and runs [`TaskControlBlockBase::succeed_task_instance`].
    pub fn succeed_task_instance(&self, instance_id: TaskInstanceId) -> Result<(), CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut base, write_handle) = self.inner.acquire_write();
        let r = base.succeed_task_instance(instance_id);
        write_handle.release_write(base);
        r
    }

    /// Locks the task and runs [`TaskControlBlockBase::fail_task_instance`].
    pub fn fail_task_instance(
        &self,
        instance_id: TaskInstanceId,
        error_message: String,
    ) -> Result<TaskState, CacheError> {
        proof {
            use_type_invariant(self);
        }
        let (mut base, write_handle) = self.inner.acquire_write();
        let r = base.fail_task_instance(instance_id, error_message);
        write_handle.release_write(base);
        r
    }

    /// Locks the task and runs [`TaskControlBlockBase::force_remove_task_instance`].
    pub fn force_remove_task_instance(&self, instance_id: TaskInstanceId) -> bool {
        proof {
            use_type_invariant(self);
        }
        let (mut base, write_handle) = self.inner.acquire_write();
        let existed = base.force_remove_task_instance(instance_id);
        write_handle.release_write(base);
        existed
    }

    /// Locks the task and runs [`TaskControlBlockBase::cancel_non_terminal`].
    pub fn cancel_non_terminal(&self) {
        proof {
            use_type_invariant(self);
        }
        let (mut base, write_handle) = self.inner.acquire_write();
        base.cancel_non_terminal();
        write_handle.release_write(base);
    }
}

/// The straggler and duplicate-report cases of §8.8 (a) and §8.9: after instance 1 succeeds, a
/// second success report from instance 1 is unknown, a report from instance 2 meets a terminal
/// task, and a late registration is rejected.
fn straggler_and_duplicate_reports_are_rejected() {
    let mut tcb = TaskControlBlock::create(0, 2, 0);
    assert(tcb.base@.state is Ready);

    let registered = tcb.register_task_instance(1, Ok(()));
    assert(registered is Ok);
    let registered = tcb.register_task_instance(2, Ok(()));
    assert(registered is Ok);
    assert(tcb.base@.state is Running);

    let succeeded = tcb.succeed_task_instance(1);
    assert(succeeded is Ok);
    assert(tcb.base@.state is Succeeded);

    let duplicate = tcb.succeed_task_instance(1);
    assert(duplicate == Err::<(), CacheError>(
        CacheError::StaleState(StaleStateError::InvalidTaskInstanceId),
    ));
    let straggler = tcb.fail_task_instance(2, "late failure".to_owned());
    assert(straggler == Err::<TaskState, CacheError>(
        CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(TaskState::Succeeded)),
    ));
    let late = tcb.register_task_instance(3, Ok(()));
    assert(late == Err::<(), CacheError>(
        CacheError::StaleState(StaleStateError::TaskAlreadyTerminated(TaskState::Succeeded)),
    ));
    assert(tcb.base@.state is Succeeded);
}

/// A retry returns the task to `Ready`, and the last failure ends it in `Failed`.
fn retries_return_the_task_to_ready_until_they_run_out() {
    let mut tcb = TaskControlBlock::create(0, 1, 1);

    let registered = tcb.register_task_instance(1, Ok(()));
    assert(registered is Ok);
    let failed = tcb.fail_task_instance(1, "first failure".to_owned());
    assert(failed == Ok::<TaskState, CacheError>(TaskState::Ready));

    let registered = tcb.register_task_instance(2, Ok(()));
    assert(registered is Ok);
    let failed = tcb.fail_task_instance(2, "second failure".to_owned());
    assert(failed is Ok);
    assert(tcb.base@.state is Failed);

    let late = tcb.register_task_instance(3, Ok(()));
    assert(late is Err);
}

/// The removal of the last instance of a dead execution manager returns the task to `Ready`.
fn removing_the_last_instance_returns_the_task_to_ready() {
    let mut tcb = TaskControlBlock::create(0, 2, 0);
    let registered = tcb.register_task_instance(1, Ok(()));
    assert(registered is Ok);
    let registered = tcb.register_task_instance(2, Ok(()));
    assert(registered is Ok);

    let existed = tcb.force_remove_task_instance(1);
    assert(existed);
    assert(tcb.base@.state is Running);
    let existed = tcb.force_remove_task_instance(2);
    assert(existed);
    assert(tcb.base@.state is Ready);
    let existed = tcb.force_remove_task_instance(2);
    assert(!existed);
}

/// A cancel takes a task that has not started to `Cancelled`. Neither edge is among the ones that
/// §7.2 lists for C6.
fn cancel_takes_edges_that_c6_does_not_list() {
    let mut pending = TaskControlBlock::create(1, 1, 0);
    assert(pending.base@.state is Pending);
    pending.cancel_non_terminal();
    assert(pending.base@.state is Cancelled);
    assert(c6_edge(TaskState::Pending, TaskState::Cancelled));
    assert(!c6_listed_edge(TaskState::Pending, TaskState::Cancelled));

    let mut ready = TaskControlBlock::create(0, 1, 0);
    assert(ready.base@.state is Ready);
    ready.cancel_non_terminal();
    assert(ready.base@.state is Cancelled);
    assert(c6_edge(TaskState::Ready, TaskState::Cancelled));
    assert(!c6_listed_edge(TaskState::Ready, TaskState::Cancelled));
}

/// A successor leaves `Pending` when its last parent succeeds, and a registration before that is
/// an internal error that only the hint discipline (C11, C13) keeps from happening.
fn a_successor_becomes_ready_when_its_last_parent_succeeds() {
    let mut successor = TaskControlBlock::create(2, 1, 0);
    assert(successor.base@.state is Pending);

    let early = successor.register_task_instance(1, Ok(()));
    assert(early == Err::<(), CacheError>(CacheError::Internal(InternalError::TaskNotReady)));

    let first = successor.on_parent_succeeded();
    assert(first == Ok::<bool, CacheError>(false));
    assert(successor.base@.state is Pending);
    let last = successor.on_parent_succeeded();
    assert(last == Ok::<bool, CacheError>(true));
    assert(successor.base@.state is Ready);

    let extra = successor.on_parent_succeeded();
    assert(extra is Err);
    assert(successor.base@.state is Ready);
}

fn main() {
}

} // verus!
