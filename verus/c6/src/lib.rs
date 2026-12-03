//! Verified model of the spider-storage task state machine (invariant C6).
//!
//! This crate is a standalone Verus crate holding a faithful transcription of
//! [`TaskControlBlockBase`], [`InstancePool`], and [`RetryCounter`] from
//! `components/spider-storage/src/cache/task.rs`, together with machine-checked
//! proofs of invariant C6 from `notionsdoc.md` §7.2:
//!
//! > **Task state machine, and one success per task.** `Pending → Ready → Running →
//! > Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal
//! > task accepts no new instance, and an unknown instance is rejected.
//!
//! See `README.md` for the production-to-model transcription table and the list of
//! assumptions.
#![allow(unused_imports)]
use builtin::*;
use builtin_macros::*;
use vstd::prelude::*;

verus! {

use vstd::hash_set::HashSetWithView;
use vstd::seq::Seq;
use vstd::set::Set;
use vstd::set::axiom_set_ext_equal;
use vstd::set::axiom_set_insert_same;
use vstd::set::axiom_set_remove_different;
use vstd::set::axiom_set_remove_same;
use vstd::set_lib::*;
broadcast use vstd::set_lib::axiom_is_empty_len0;

// ---------------------------------------------------------------------------
// TaskState
//
// Mirrors `spider_core::task::TaskState` (components/spider-core/src/task/mod.rs:42),
// minus the error-message payload of `Failed(String)`, which no transition reads.
// ---------------------------------------------------------------------------

pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl PartialEq for TaskState {
    fn eq(&self, other: &TaskState) -> (b: bool)
        ensures b <==> *self == *other,
    {
        match (self, other) {
            (TaskState::Pending, TaskState::Pending) => true,
            (TaskState::Ready, TaskState::Ready) => true,
            (TaskState::Running, TaskState::Running) => true,
            (TaskState::Succeeded, TaskState::Succeeded) => true,
            (TaskState::Failed, TaskState::Failed) => true,
            (TaskState::Cancelled, TaskState::Cancelled) => true,
            _ => false,
        }
    }
}

impl Eq for TaskState {
}

impl vstd::std_specs::cmp::PartialEqSpecImpl for TaskState {
    open spec fn obeys_eq_spec() -> bool {
        true
    }

    open spec fn eq_spec(&self, other: &TaskState) -> bool {
        *self == *other
    }
}

impl Clone for TaskState {
    fn clone(&self) -> (r: Self)
        ensures r == *self,
    {
        match self {
            TaskState::Pending => TaskState::Pending,
            TaskState::Ready => TaskState::Ready,
            TaskState::Running => TaskState::Running,
            TaskState::Succeeded => TaskState::Succeeded,
            TaskState::Failed => TaskState::Failed,
            TaskState::Cancelled => TaskState::Cancelled,
        }
    }
}

impl TaskState {
    /// Mirrors `TaskState::is_terminal` (spider-core/src/task/mod.rs:60).
    pub open spec fn spec_is_terminal(self) -> bool {
        match self {
            TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => true,
            _ => false,
        }
    }

    /// The `matches!(self, Ready | Running)` check in `ensure_registrable`.
    pub open spec fn spec_is_ready_or_running(self) -> bool {
        match self {
            TaskState::Ready | TaskState::Running => true,
            _ => false,
        }
    }

    pub fn is_terminal(&self) -> (r: bool)
        ensures r == TaskState::spec_is_terminal(*self),
    {
        match self {
            TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => true,
            _ => false,
        }
    }

    pub fn is_ready_or_running(&self) -> (r: bool)
        ensures r == TaskState::spec_is_ready_or_running(*self),
    {
        match self {
            TaskState::Ready | TaskState::Running => true,
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Error
//
// Flattens `CacheError::StaleState(StaleStateError)` and
// `CacheError::InternalError(InternalError)` into one enum, keeping the five
// variants the task checks produce (components/spider-storage/src/cache/error.rs).
// ---------------------------------------------------------------------------

#[derive(PartialEq, Eq)]
pub enum Error {
    TaskAlreadyTerminated(TaskState),
    TaskNotReady,
    TaskNotRunning,
    TaskInstanceLimitExceeded,
    InvalidTaskInstanceId,
}

// ---------------------------------------------------------------------------
// InstancePool
//
// Mirrors `InstancePool` (task.rs:865). `HashSetWithView<u64>` wraps the same
// `std::collections::HashSet` the production code uses, since `TaskInstanceId`
// is `u64` (spider-core/src/types/id.rs:176).
// ---------------------------------------------------------------------------

pub struct InstancePool {
    instance_ids: HashSetWithView<u64>,
    max_num_instances: usize,
}

impl InstancePool {
    /// Mirrors `InstancePool::create` (task.rs:880), including the clamp to >= 1.
    fn create(max_num_instances: usize) -> (r: Self)
        ensures
            r.instance_ids@ =~= Set::<u64>::empty(),
            r.max_num_instances == (if max_num_instances >= 1 { max_num_instances } else { 1 }),
    {
        Self {
            instance_ids: HashSetWithView::<u64>::new(),
            max_num_instances: if max_num_instances >= 1 { max_num_instances } else { 1 },
        }
    }

    /// Mirrors `InstancePool::is_full` (task.rs:890).
    fn is_full(&self) -> (r: bool)
        ensures r == (self.instance_ids@.len() >= self.max_num_instances),
    {
        self.instance_ids.len() >= self.max_num_instances
    }

    /// Mirrors `InstancePool::add` (task.rs:895).
    fn add(&mut self, instance_id: u64)
        ensures
            final(self).instance_ids@ =~= old(self).instance_ids@.insert(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.insert(instance_id);
    }

    /// Mirrors `InstancePool::remove` (task.rs:904).
    fn remove(&mut self, instance_id: u64) -> (existed: bool)
        ensures
            existed == old(self).instance_ids@.contains(instance_id),
            final(self).instance_ids@ =~= old(self).instance_ids@.remove(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.remove(&instance_id)
    }

    /// Mirrors `InstancePool::contains` (task.rs:911).
    fn contains(&self, instance_id: u64) -> (r: bool)
        ensures r == self.instance_ids@.contains(instance_id),
    {
        self.instance_ids.contains(&instance_id)
    }

    /// Mirrors `InstancePool::is_empty` (task.rs:918).
    fn is_empty(&self) -> (r: bool)
        ensures r == self.instance_ids@.is_empty(),
    {
        self.instance_ids.is_empty()
    }
}

// ---------------------------------------------------------------------------
// RetryCounter
//
// Mirrors `RetryCounter` (task.rs:928).
// ---------------------------------------------------------------------------

pub struct RetryCounter {
    max_num_retries_allowed: usize,
    retry_count: usize,
}

impl RetryCounter {
    /// Mirrors `RetryCounter::new` (task.rs:938).
    fn new(max_num_retries_allowed: usize) -> (r: Self)
        ensures
            r.max_num_retries_allowed == max_num_retries_allowed,
            r.retry_count == max_num_retries_allowed,
    {
        Self { max_num_retries_allowed, retry_count: max_num_retries_allowed }
    }

    /// Mirrors `RetryCounter::retry` (task.rs:950): returns the count before
    /// decrementing, saturating at 0.
    fn retry(&mut self) -> (num_retries_left: usize)
        ensures
            num_retries_left == old(self).retry_count,
            final(self).max_num_retries_allowed == old(self).max_num_retries_allowed,
            final(self).retry_count
                == if old(self).retry_count == 0 { 0 } else { old(self).retry_count - 1 },
    {
        if self.retry_count == 0 {
            return 0;
        }
        let num_retries_left = self.retry_count;
        self.retry_count = self.retry_count - 1;
        num_retries_left
    }
}

// ---------------------------------------------------------------------------
// TaskControlBlockBase
//
// Mirrors `TaskControlBlockBase` (task.rs:970).
// ---------------------------------------------------------------------------

pub struct TaskControlBlockBase {
    state: TaskState,
    instance_pool: InstancePool,
    retry_counter: RetryCounter,
}

// ---------------------------------------------------------------------------
// Spec-level state, transition system, and invariants.
// ---------------------------------------------------------------------------

/// The spec-level view of a [`TaskControlBlockBase`]: the task state, the set of
/// live instance ids, and the retry count. (`retries_left` is `nat` here so the
/// spec arithmetic is exact.)
pub struct SpecTcb {
    pub state: TaskState,
    pub pool: Set<u64>,
    pub retries_left: nat,
    pub max_instances: usize,
}

/// Extensional equality of spec states (set equality is `=~=`).
pub open spec fn spec_eq(a: SpecTcb, b: SpecTcb) -> bool {
    &&& a.state == b.state
    &&& a.pool =~= b.pool
    &&& a.retries_left == b.retries_left
    &&& a.max_instances == b.max_instances
}

/// The state-machine invariant: Pending and Ready tasks have no live instances,
/// and Running tasks have at least one. Established by `new` and preserved by
/// every operation.
pub open spec fn inv(s: SpecTcb) -> bool {
    &&& (s.state == TaskState::Pending ==> s.pool.is_empty())
    &&& (s.state == TaskState::Ready ==> s.pool.is_empty())
    &&& (s.state == TaskState::Running ==> !s.pool.is_empty())
}

/// The operations that may change a task's cache state. These mirror every
/// production state-mutation site in `spider-storage/src/cache/task.rs`
/// (see README.md §Transcription).
pub enum Op {
    /// `register_task_instance` = `ensure_registrable` + `add_task_instance` (task.rs:989-1023).
    Register(u64),
    /// `admit_success` (task.rs:1038-1050).
    AdmitSuccess(u64),
    /// `succeed_task_instance` (task.rs:1066-1078).
    Succeed(u64),
    /// `fail_task_instance` (task.rs:1103-1128).
    Fail(u64),
    /// `force_remove_task_instance` (task.rs:1138-1150).
    ForceRemove(u64),
    /// `cancel_non_terminal` (task.rs:1153-1157).
    Cancel,
    /// The parent-completion child update (task.rs:597-606): a child whose last
    /// unfinished parent just completed becomes `Ready`. In production the child
    /// is `Pending` there (see README.md §Assumptions).
    BecomeReady,
}

/// The spec-level transition of the state machine, branch-for-branch the same
/// as the production code, including the pool mutations on the error paths.
pub open spec fn step(s: SpecTcb, op: Op) -> SpecTcb {
    match op {
        Op::Register(id) => {
            if s.state.spec_is_terminal() || !s.state.spec_is_ready_or_running() || s.pool.len()
                >= s.max_instances {
                s
            } else {
                SpecTcb {
                    state: TaskState::Running,
                    pool: s.pool.insert(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            }
        }
        Op::AdmitSuccess(id) => {
            if !s.pool.contains(id) {
                s
            } else if s.state.spec_is_terminal() {
                SpecTcb {
                    state: s.state,
                    pool: s.pool.remove(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            } else if s.state != TaskState::Running {
                s
            } else {
                s
            }
        }
        Op::Succeed(id) => {
            if !s.pool.contains(id) {
                s
            } else if s.state.spec_is_terminal() {
                SpecTcb {
                    state: s.state,
                    pool: s.pool.remove(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            } else if s.state != TaskState::Running {
                SpecTcb {
                    state: s.state,
                    pool: s.pool.remove(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            } else {
                SpecTcb {
                    state: TaskState::Succeeded,
                    pool: s.pool.remove(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            }
        }
        Op::Fail(id) => {
            if !s.pool.contains(id) {
                s
            } else if s.state.spec_is_terminal() {
                SpecTcb {
                    state: s.state,
                    pool: s.pool.remove(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            } else if s.state != TaskState::Running {
                SpecTcb {
                    state: s.state,
                    pool: s.pool.remove(id),
                    retries_left: s.retries_left,
                    max_instances: s.max_instances,
                }
            } else if s.retries_left > 0 {
                SpecTcb {
                    state: if s.pool.remove(id).is_empty() {
                        TaskState::Ready
                    } else {
                        TaskState::Running
                    },
                    pool: s.pool.remove(id),
                    retries_left: (s.retries_left - 1) as nat,
                    max_instances: s.max_instances,
                }
            } else {
                SpecTcb {
                    state: TaskState::Failed,
                    pool: s.pool.remove(id),
                    retries_left: 0nat,
                    max_instances: s.max_instances,
                }
            }
        }
        Op::ForceRemove(id) => {
            let existed = s.pool.contains(id);
            let pool = s.pool.remove(id);
            SpecTcb {
                state: if existed && s.state == TaskState::Running && pool.is_empty() {
                    TaskState::Ready
                } else {
                    s.state
                },
                pool,
                retries_left: s.retries_left,
                max_instances: s.max_instances,
            }
        }
        Op::Cancel => {
            SpecTcb {
                state: if s.state.spec_is_terminal() { s.state } else { TaskState::Cancelled },
                pool: s.pool,
                retries_left: s.retries_left,
                max_instances: s.max_instances,
            }
        }
        Op::BecomeReady => {
            SpecTcb {
                state: if s.state == TaskState::Pending { TaskState::Ready } else { s.state },
                pool: s.pool,
                retries_left: s.retries_left,
                max_instances: s.max_instances,
            }
        }
    }
}

/// The task state machine of C6: the allowed edges, with self-loops for the
/// operations that leave the state unchanged.
pub open spec fn edge_valid(a: TaskState, b: TaskState) -> bool {
    match (a, b) {
        (TaskState::Pending, TaskState::Pending) => true,
        (TaskState::Pending, TaskState::Ready) => true,
        (TaskState::Pending, TaskState::Cancelled) => true,
        (TaskState::Ready, TaskState::Ready) => true,
        (TaskState::Ready, TaskState::Running) => true,
        (TaskState::Ready, TaskState::Cancelled) => true,
        (TaskState::Running, TaskState::Running) => true,
        (TaskState::Running, TaskState::Ready) => true,
        (TaskState::Running, TaskState::Succeeded) => true,
        (TaskState::Running, TaskState::Failed) => true,
        (TaskState::Running, TaskState::Cancelled) => true,
        (TaskState::Succeeded, TaskState::Succeeded) => true,
        (TaskState::Failed, TaskState::Failed) => true,
        (TaskState::Cancelled, TaskState::Cancelled) => true,
        _ => false,
    }
}

/// The spec-level view of an executable control block.
closed spec fn view(t: TaskControlBlockBase) -> SpecTcb {
    SpecTcb {
        state: t.state,
        pool: t.instance_pool.instance_ids@,
        retries_left: t.retry_counter.retry_count as nat,
        max_instances: t.instance_pool.max_num_instances,
    }
}

// ---------------------------------------------------------------------------
// Theorems.
// ---------------------------------------------------------------------------

/// Removing a non-member is the identity (helper for the error paths).
pub proof fn lemma_remove_absent(s: Set<u64>, id: u64)
    requires !s.contains(id),
    ensures s.remove(id) =~= s,
{
    assert forall|y: u64| #![all_triggers] s.remove(id).contains(y) == s.contains(y) by {
        if y == id {
            assert(!s.remove(id).contains(y));
            assert(!s.contains(y));
        } else {
            assert(s.remove(id).contains(y) == s.contains(y));
        }
    };
    assert(s.remove(id) =~= s);
}

/// C6's state machine: every operation takes a valid (i.e. `inv`) state to a
/// valid state.
pub proof fn step_preserves_inv(s: SpecTcb, op: Op)
    requires inv(s),
    ensures inv(step(s, op)),
{
    match op {
        Op::Register(id) => {
            if s.state.spec_is_terminal() || !s.state.spec_is_ready_or_running() || s.pool.len()
                >= s.max_instances {
            } else {
                assert(step(s, op).state == TaskState::Running);
                assert(s.pool.insert(id).contains(id));
                assert(!s.pool.insert(id).is_empty());
                assert(!step(s, op).pool.is_empty());
            }
        }
        Op::AdmitSuccess(id) => {
            if !s.pool.contains(id) {
            } else if s.state.spec_is_terminal() {
            } else if s.state != TaskState::Running {
            } else {
            }
        }
        Op::Succeed(id) => {
            if !s.pool.contains(id) {
            } else if s.state.spec_is_terminal() {
            } else if s.state != TaskState::Running {
                if s.state == TaskState::Pending || s.state == TaskState::Ready {
                    assert(s.pool.is_empty());
                    lemma_remove_absent(s.pool, id);
                }
            } else {
            }
        }
        Op::Fail(id) => {
            if !s.pool.contains(id) {
            } else if s.state.spec_is_terminal() {
            } else if s.state != TaskState::Running {
                if s.state == TaskState::Pending || s.state == TaskState::Ready {
                    assert(s.pool.is_empty());
                    lemma_remove_absent(s.pool, id);
                }
            } else if s.retries_left > 0 {
                if s.pool.remove(id).is_empty() {
                    assert(step(s, op).state == TaskState::Ready);
                } else {
                    assert(step(s, op).state == TaskState::Running);
                }
            } else {
                assert(step(s, op).state == TaskState::Failed);
            }
        }
        Op::ForceRemove(id) => {
            let existed = s.pool.contains(id);
            let pool = s.pool.remove(id);
            if existed && s.state == TaskState::Running && pool.is_empty() {
                assert(step(s, op).state == TaskState::Ready);
            } else {
                if !existed {
                    lemma_remove_absent(s.pool, id);
                    assert(s.pool.remove(id) =~= s.pool);
                }
                assert(step(s, op).state == s.state);
            }
        }
        Op::Cancel => {
        }
        Op::BecomeReady => {
        }
    }
}

/// C6's state machine: every operation only takes the allowed edges.
pub proof fn step_edge_valid(s: SpecTcb, op: Op)
    ensures edge_valid(s.state, step(s, op).state),
{
    match op {
        Op::Register(id) => {
            if s.state.spec_is_terminal() || !s.state.spec_is_ready_or_running() || s.pool.len()
                >= s.max_instances {
                assert(step(s, op).state == s.state);
                assert(edge_valid(s.state, s.state));
            } else {
                assert(step(s, op).state == TaskState::Running);
                assert(s.state == TaskState::Ready || s.state == TaskState::Running);
                assert(edge_valid(s.state, TaskState::Running));
            }
        }
        Op::AdmitSuccess(id) => {
            assert(step(s, op).state == s.state);
            assert(edge_valid(s.state, s.state));
        }
        Op::Succeed(id) => {
            if s.pool.contains(id) && !s.state.spec_is_terminal() && s.state == TaskState::Running {
                assert(step(s, op).state == TaskState::Succeeded);
                assert(edge_valid(s.state, TaskState::Succeeded));
            } else {
                assert(step(s, op).state == s.state);
                assert(edge_valid(s.state, s.state));
            }
        }
        Op::Fail(id) => {
            if s.pool.contains(id) && !s.state.spec_is_terminal() && s.state == TaskState::Running {
                let after = step(s, op).state;
                assert(after == TaskState::Ready || after == TaskState::Running
                    || after == TaskState::Failed);
                assert(edge_valid(s.state, after));
            } else {
                assert(step(s, op).state == s.state);
                assert(edge_valid(s.state, s.state));
            }
        }
        Op::ForceRemove(id) => {
            if s.pool.contains(id) && s.state == TaskState::Running && s.pool.remove(id).is_empty()
            {
                assert(step(s, op).state == TaskState::Ready);
                assert(edge_valid(s.state, TaskState::Ready));
            } else {
                assert(step(s, op).state == s.state);
                assert(edge_valid(s.state, s.state));
            }
        }
        Op::Cancel => {
            if s.state.spec_is_terminal() {
                assert(step(s, op).state == s.state);
                assert(edge_valid(s.state, s.state));
            } else {
                assert(step(s, op).state == TaskState::Cancelled);
                assert(s.state == TaskState::Pending || s.state == TaskState::Ready
                    || s.state == TaskState::Running);
                assert(edge_valid(s.state, TaskState::Cancelled));
            }
        }
        Op::BecomeReady => {
            if s.state == TaskState::Pending {
                assert(step(s, op).state == TaskState::Ready);
                assert(edge_valid(s.state, TaskState::Ready));
            } else {
                assert(step(s, op).state == s.state);
                assert(edge_valid(s.state, s.state));
            }
        }
    }
}

/// Terminal states are final: no operation changes the task state.
pub proof fn step_terminal_absorbing(s: SpecTcb, op: Op)
    requires s.state.spec_is_terminal(),
    ensures step(s, op).state == s.state,
{
    match op {
        Op::Register(id) => {
        }
        Op::AdmitSuccess(id) => {
        }
        Op::Succeed(id) => {
        }
        Op::Fail(id) => {
        }
        Op::ForceRemove(id) => {
            assert(step(s, op).state == s.state);
        }
        Op::Cancel => {
        }
        Op::BecomeReady => {
        }
    }
}

// --- Sequence theorems: the invariant and the edge law hold along any history.

pub open spec fn apply_seq(s: SpecTcb, ops: Seq<Op>) -> SpecTcb
    decreases ops.len(),
{
    if ops.len() == 0 {
        s
    } else {
        step(apply_seq(s, ops.drop_last()), ops.last())
    }
}

/// Every prefix along a history from an `inv` state stays in `inv`.
pub open spec fn inv_all(s: SpecTcb, ops: Seq<Op>) -> bool
    decreases ops.len(),
{
    if ops.len() == 0 {
        inv(s)
    } else {
        inv_all(s, ops.drop_last()) && inv(apply_seq(s, ops))
    }
}

pub proof fn seq_preserves_inv(s: SpecTcb, ops: Seq<Op>)
    requires inv(s),
    ensures inv(apply_seq(s, ops)) && inv_all(s, ops),
    decreases ops.len(),
{
    if ops.len() == 0 {
    } else {
        let prefix = ops.drop_last();
        seq_preserves_inv(s, prefix);
        step_preserves_inv(apply_seq(s, prefix), ops.last());
    }
}

/// Every step along a history takes an allowed edge.
pub open spec fn edges_valid(s: SpecTcb, ops: Seq<Op>) -> bool
    decreases ops.len(),
{
    if ops.len() == 0 {
        true
    } else {
        let prefix = ops.drop_last();
        edges_valid(s, prefix) && edge_valid(apply_seq(s, prefix).state, apply_seq(s, ops).state)
    }
}

pub proof fn seq_edges_valid(s: SpecTcb, ops: Seq<Op>)
    ensures edges_valid(s, ops),
    decreases ops.len(),
{
    if ops.len() == 0 {
    } else {
        let prefix = ops.drop_last();
        seq_edges_valid(s, prefix);
        step_edge_valid(apply_seq(s, prefix), ops.last());
    }
}

/// Terminal states stay terminal along any history.
pub proof fn seq_terminal_absorbing(s: SpecTcb, ops: Seq<Op>)
    requires s.state.spec_is_terminal(),
    ensures apply_seq(s, ops).state == s.state,
    decreases ops.len(),
{
    if ops.len() == 0 {
    } else {
        let prefix = ops.drop_last();
        seq_terminal_absorbing(s, prefix);
        step_terminal_absorbing(apply_seq(s, prefix), ops.last());
    }
}

/// The number of steps along a history at which the task enters `Succeeded`.
pub open spec fn success_count(s: SpecTcb, ops: Seq<Op>) -> nat
    decreases ops.len(),
{
    if ops.len() == 0 {
        0nat
    } else {
        let prefix = ops.drop_last();
        success_count(s, prefix) + if apply_seq(s, prefix).state != TaskState::Succeeded
            && apply_seq(s, ops).state == TaskState::Succeeded
        {
            1nat
        } else {
            0nat
        }
    }
}

/// Once the task entered `Succeeded`, it is still `Succeeded` at the end.
pub proof fn success_count_implies_succeeded(s: SpecTcb, ops: Seq<Op>)
    requires success_count(s, ops) >= 1,
    ensures apply_seq(s, ops).state == TaskState::Succeeded,
    decreases ops.len(),
{
    if ops.len() == 0 {
        assert(false);
    } else {
        let prefix = ops.drop_last();
        let crossed_last = apply_seq(s, prefix).state != TaskState::Succeeded
            && apply_seq(s, ops).state == TaskState::Succeeded;
        if crossed_last {
            assert(apply_seq(s, ops).state == TaskState::Succeeded);
        } else {
            assert(success_count(s, prefix) >= 1);
            success_count_implies_succeeded(s, prefix);
            assert(apply_seq(s, prefix).state == TaskState::Succeeded);
            step_terminal_absorbing(apply_seq(s, prefix), ops.last());
            assert(apply_seq(s, ops).state == TaskState::Succeeded);
        }
    }
}

/// One success per task: along any history, the task enters `Succeeded` at most
/// once.
pub proof fn at_most_one_success(s: SpecTcb, ops: Seq<Op>)
    ensures success_count(s, ops) <= 1,
    decreases ops.len(),
{
    if ops.len() == 0 {
        assert(success_count(s, ops) == 0nat);
    } else {
        let prefix = ops.drop_last();
        at_most_one_success(s, prefix);
        let crossed_last = apply_seq(s, prefix).state != TaskState::Succeeded
            && apply_seq(s, ops).state == TaskState::Succeeded;
        if crossed_last {
            if success_count(s, prefix) >= 1 {
                success_count_implies_succeeded(s, prefix);
                assert(apply_seq(s, prefix).state == TaskState::Succeeded);
                assert(!crossed_last);
                assert(false);
            }
            assert(success_count(s, prefix) == 0nat);
            assert(success_count(s, ops) == 1nat);
        } else {
            assert(success_count(s, ops) == success_count(s, prefix));
            assert(success_count(s, ops) <= 1);
        }
    }
}

// ---------------------------------------------------------------------------
// Executable operations, mirroring the production method bodies.
// ---------------------------------------------------------------------------

impl TaskControlBlockBase {
    /// Mirrors the creation paths: `TaskControlBlock::create` (task.rs:638, state
    /// `Ready` if the task has no parents, else `Pending`) and
    /// `TerminationTaskControlBlock::create` (task.rs:845, state `Ready`).
    fn new(initial_state: TaskState, max_num_instances: usize, max_num_retries: usize)
        -> (r: Self)
        requires initial_state == TaskState::Pending || initial_state == TaskState::Ready,
        ensures
            inv(view(r)),
            view(r).state == initial_state,
            r.instance_pool.max_num_instances >= 1,
            r.instance_pool.max_num_instances
                == (if max_num_instances >= 1 { max_num_instances } else { 1 }),
            r.retry_counter.retry_count == max_num_retries,
            r.retry_counter.max_num_retries_allowed == max_num_retries,
    {
        proof {
            reveal(view);
        }
        Self {
            state: initial_state,
            instance_pool: InstancePool::create(max_num_instances),
            retry_counter: RetryCounter::new(max_num_retries),
        }
    }

    /// Mirrors `TaskControlBlockBase::ensure_registrable` (task.rs:1005-1016),
    /// including the production order of the checks.
    fn ensure_registrable(&self) -> (result: Result<(), Error>)
        requires inv(view(*self)),
        ensures match result {
            Result::Ok(()) => {
                &&& !self.state.spec_is_terminal()
                &&& self.state.spec_is_ready_or_running()
                &&& self.instance_pool.instance_ids@.len() < self.instance_pool.max_num_instances
            },
            Result::Err(Error::TaskAlreadyTerminated(st)) => {
                &&& self.state.spec_is_terminal()
                &&& st == self.state
            },
            Result::Err(Error::TaskNotReady) => {
                &&& !self.state.spec_is_terminal()
                &&& !self.state.spec_is_ready_or_running()
            },
            Result::Err(Error::TaskInstanceLimitExceeded) => {
                &&& !self.state.spec_is_terminal()
                &&& self.state.spec_is_ready_or_running()
                &&& self.instance_pool.instance_ids@.len() >= self.instance_pool.max_num_instances
            },
            Result::Err(_) => false,
        },
    {
        if self.state.is_terminal() {
            return Err(Error::TaskAlreadyTerminated(self.state.clone()));
        }
        if !self.state.is_ready_or_running() {
            return Err(Error::TaskNotReady);
        }
        if self.instance_pool.is_full() {
            return Err(Error::TaskInstanceLimitExceeded);
        }
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::add_task_instance` (task.rs:1020-1023).
    /// Production calls it only after `ensure_registrable` admitted the
    /// registration, which is what makes the resulting edge a `Register` step.
    fn add_task_instance(&mut self, instance_id: u64)
        requires inv(view(*old(self))),
        ensures
            final(self).state == TaskState::Running,
            final(self).instance_pool.instance_ids@
                =~= old(self).instance_pool.instance_ids@.insert(instance_id),
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
    {
        proof {
            reveal(view);
        }
        let ghost old_pool: Set<u64> = self.instance_pool.instance_ids@;
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
        assert(old_pool.insert(instance_id).contains(instance_id));
        assert(!self.instance_pool.instance_ids@.is_empty());
    }

    /// Mirrors `TaskControlBlockBase::register_task_instance` (task.rs:989-993).
    fn register_task_instance(&mut self, instance_id: u64) -> (result: Result<(), Error>)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::Register(instance_id))),
            match result {
                Result::Ok(()) => {
                    &&& !old(self).state.spec_is_terminal()
                    &&& old(self).state.spec_is_ready_or_running()
                    &&& old(self).instance_pool.instance_ids@.len()
                        < old(self).instance_pool.max_num_instances
                },
                Result::Err(Error::TaskAlreadyTerminated(st)) => {
                    &&& old(self).state.spec_is_terminal()
                    &&& st == old(self).state
                    &&& final(self).state == old(self).state
                },
                Result::Err(Error::TaskNotReady) => {
                    &&& !old(self).state.spec_is_terminal()
                    &&& !old(self).state.spec_is_ready_or_running()
                    &&& final(self).state == old(self).state
                },
                Result::Err(Error::TaskInstanceLimitExceeded) => {
                    &&& !old(self).state.spec_is_terminal()
                    &&& old(self).state.spec_is_ready_or_running()
                    &&& old(self).instance_pool.instance_ids@.len()
                        >= old(self).instance_pool.max_num_instances
                    &&& final(self).state == old(self).state
                },
                Result::Err(_) => false,
            },
    {
        proof {
            reveal(view);
        }
        self.ensure_registrable()?;
        self.add_task_instance(instance_id);
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::admit_success` (task.rs:1038-1050).
    fn admit_success(&mut self, instance_id: u64) -> (result: Result<(), Error>)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::AdmitSuccess(instance_id))),
            match result {
                Result::Ok(()) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& old(self).state == TaskState::Running
                },
                Result::Err(Error::InvalidTaskInstanceId) => {
                    &&& !old(self).instance_pool.instance_ids@.contains(instance_id)
                },
                Result::Err(Error::TaskAlreadyTerminated(st)) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& old(self).state.spec_is_terminal()
                    &&& st == old(self).state
                },
                Result::Err(Error::TaskNotRunning) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !old(self).state.spec_is_terminal()
                    &&& old(self).state != TaskState::Running
                },
                Result::Err(_) => false,
            },
    {
        proof {
            reveal(view);
        }
        if !self.instance_pool.contains(instance_id) {
            return Err(Error::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            self.instance_pool.remove(instance_id);
            return Err(Error::TaskAlreadyTerminated(self.state.clone()));
        }
        if self.state != TaskState::Running {
            return Err(Error::TaskNotRunning);
        }
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::succeed_task_instance` (task.rs:1066-1078).
    fn succeed_task_instance(&mut self, instance_id: u64) -> (result: Result<(), Error>)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::Succeed(instance_id))),
            match result {
                Result::Ok(()) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& old(self).state == TaskState::Running
                    &&& final(self).state == TaskState::Succeeded
                },
                Result::Err(Error::InvalidTaskInstanceId) => {
                    &&& !old(self).instance_pool.instance_ids@.contains(instance_id)
                },
                Result::Err(Error::TaskAlreadyTerminated(st)) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& old(self).state.spec_is_terminal()
                    &&& st == old(self).state
                },
                Result::Err(Error::TaskNotRunning) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !old(self).state.spec_is_terminal()
                    &&& old(self).state != TaskState::Running
                },
                Result::Err(_) => false,
            },
    {
        proof {
            reveal(view);
        }
        if !self.instance_pool.remove(instance_id) {
            return Err(Error::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            return Err(Error::TaskAlreadyTerminated(self.state.clone()));
        }
        if self.state != TaskState::Running {
            return Err(Error::TaskNotRunning);
        }
        self.state = TaskState::Succeeded;
        Ok(())
    }

    /// Mirrors `TaskControlBlockBase::fail_task_instance` (task.rs:1103-1128).
    fn fail_task_instance(&mut self, instance_id: u64) -> (result: Result<TaskState, Error>)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::Fail(instance_id))),
            match result {
                Result::Ok(st) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& old(self).state == TaskState::Running
                    &&& st == final(self).state
                    &&& (st == TaskState::Failed <==> old(self).retry_counter.retry_count == 0)
                    &&& (st == TaskState::Ready ==> final(self).instance_pool.instance_ids@.is_empty())
                    &&& (st == TaskState::Running
                        ==> !final(self).instance_pool.instance_ids@.is_empty())
                },
                Result::Err(Error::InvalidTaskInstanceId) => {
                    &&& !old(self).instance_pool.instance_ids@.contains(instance_id)
                },
                Result::Err(Error::TaskAlreadyTerminated(st)) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& old(self).state.spec_is_terminal()
                    &&& st == old(self).state
                },
                Result::Err(Error::TaskNotRunning) => {
                    &&& old(self).instance_pool.instance_ids@.contains(instance_id)
                    &&& !old(self).state.spec_is_terminal()
                    &&& old(self).state != TaskState::Running
                },
                Result::Err(_) => false,
            },
    {
        proof {
            reveal(view);
        }
        if !self.instance_pool.remove(instance_id) {
            return Err(Error::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            return Err(Error::TaskAlreadyTerminated(self.state.clone()));
        }
        if self.state != TaskState::Running {
            return Err(Error::TaskNotRunning);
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
        Ok(self.state.clone())
    }

    /// Mirrors `TaskControlBlockBase::force_remove_task_instance` (task.rs:1138-1150).
    fn force_remove_task_instance(&mut self, instance_id: u64) -> (existed: bool)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::ForceRemove(instance_id))),
            existed == old(self).instance_pool.instance_ids@.contains(instance_id),
    {
        proof {
            reveal(view);
        }
        let ghost old_pool: Set<u64> = self.instance_pool.instance_ids@;
        let existed = self.instance_pool.remove(instance_id);
        if existed && self.state == TaskState::Running && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
        } else {
            proof {
                if !existed {
                    lemma_remove_absent(old_pool, instance_id);
                }
                if self.state == TaskState::Ready || self.state == TaskState::Pending {
                    lemma_remove_absent(old_pool, instance_id);
                }
            }
        }
        existed
    }

    /// Mirrors `TaskControlBlockBase::cancel_non_terminal` (task.rs:1153-1157).
    fn cancel_non_terminal(&mut self)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.instance_ids@ =~= old(self).instance_pool.instance_ids@,
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::Cancel)),
    {
        proof {
            reveal(view);
        }
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }

    /// Mirrors the parent-completion child update (task.rs:597-606): a child
    /// whose last unfinished parent just completed becomes `Ready`.
    fn become_ready(&mut self)
        requires inv(view(*old(self))),
        ensures
            final(self).instance_pool.instance_ids@ =~= old(self).instance_pool.instance_ids@,
            final(self).instance_pool.max_num_instances
                == old(self).instance_pool.max_num_instances,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            final(self).retry_counter.max_num_retries_allowed
                == old(self).retry_counter.max_num_retries_allowed,
            inv(view(*final(self))),
            spec_eq(view(*final(self)), step(view(*old(self)), Op::BecomeReady)),
    {
        proof {
            reveal(view);
        }
        if self.state == TaskState::Pending {
            self.state = TaskState::Ready;
        }
    }
}

// ---------------------------------------------------------------------------
// Executable scenario proofs (verified, and runnable as plain Rust via
// examples/scenarios.rs).
// ---------------------------------------------------------------------------

/// C6: a terminal task accepts no new instance.
fn scenario_terminal_accepts_no_new_instance(
    tcb: &mut TaskControlBlockBase,
    instance_id: u64,
)
    requires
        tcb.state.spec_is_terminal(),
        inv(view(*old(tcb))),
    ensures
        final(tcb).state == old(tcb).state,
        spec_eq(view(*final(tcb)), view(*old(tcb))),
{
    proof {
        reveal(view);
    }
    let ghost pre_state: TaskState = tcb.state;
    let r = tcb.register_task_instance(instance_id);
    match r {
        Result::Ok(()) => {
            assert(false);
        },
        Result::Err(Error::TaskAlreadyTerminated(st)) => {
            assert(st == pre_state);
        },
        Result::Err(_) => {
            assert(false);
        },
    }
}

/// C6: an unknown instance is rejected by every report path, and the state is
/// untouched.
fn scenario_unknown_instance_is_rejected(tcb: &mut TaskControlBlockBase, instance_id: u64)
    requires
        !tcb.instance_pool.instance_ids@.contains(instance_id),
        inv(view(*old(tcb))),
    ensures spec_eq(view(*final(tcb)), view(*old(tcb))),
{
    proof {
        reveal(view);
    }
    let r1 = tcb.admit_success(instance_id);
    match r1 {
        Result::Ok(()) => {
            assert(false);
        },
        Result::Err(Error::InvalidTaskInstanceId) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    let r2 = tcb.succeed_task_instance(instance_id);
    match r2 {
        Result::Ok(()) => {
            assert(false);
        },
        Result::Err(Error::InvalidTaskInstanceId) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    let r3 = tcb.fail_task_instance(instance_id);
    match r3 {
        Result::Ok(_) => {
            assert(false);
        },
        Result::Err(Error::InvalidTaskInstanceId) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    let removed = tcb.force_remove_task_instance(instance_id);
    assert(!removed);
}

/// One success per task: after the first success report, no other report can
/// succeed the task, and no new instance can be registered.
fn scenario_one_success_per_task(
    tcb: &mut TaskControlBlockBase,
    instance_id_1: u64,
    instance_id_2: u64,
)
    requires
        instance_id_1 != instance_id_2,
        tcb.state == TaskState::Running,
        tcb.instance_pool.instance_ids@.contains(instance_id_1),
        tcb.instance_pool.instance_ids@.contains(instance_id_2),
        inv(view(*old(tcb))),
    ensures
        final(tcb).state == TaskState::Succeeded,
        view(*final(tcb)).state == TaskState::Succeeded,
{
    proof {
        reveal(view);
    }
    let r1 = tcb.succeed_task_instance(instance_id_1);
    match r1 {
        Result::Ok(()) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Succeeded);

    // A success report from a surviving instance is rejected: the task is
    // already terminal.
    let r2 = tcb.succeed_task_instance(instance_id_2);
    match r2 {
        Result::Err(Error::TaskAlreadyTerminated(st)) => {
            assert(st == TaskState::Succeeded);
        },
        _ => {
            assert(false);
        },
    }

    // A duplicate report for the instance that succeeded is rejected: the
    // instance was removed from the pool.
    let r3 = tcb.succeed_task_instance(instance_id_1);
    match r3 {
        Result::Err(Error::InvalidTaskInstanceId) => {
        },
        _ => {
            assert(false);
        },
    }

    // And a terminal task accepts no new instance.
    let r4 = tcb.register_task_instance(instance_id_2);
    match r4 {
        Result::Err(Error::TaskAlreadyTerminated(st)) => {
            assert(st == TaskState::Succeeded);
        },
        _ => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Succeeded);
}

/// The retry cycle `Running → Ready → Running` and its exhaustion: with one
/// retry allowed, the first failure returns the task to `Ready`, the second
/// failure leaves it `Failed`, and no further registration is admitted.
fn scenario_retry_then_terminal(
    tcb: &mut TaskControlBlockBase,
    instance_id_1: u64,
    instance_id_2: u64,
    instance_id_3: u64,
)
    requires
        tcb.state == TaskState::Ready,
        tcb.instance_pool.max_num_instances >= 1,
        tcb.retry_counter.retry_count == 1,
        inv(view(*old(tcb))),
    ensures final(tcb).state == TaskState::Failed,
{
    proof {
        reveal(view);
    }
    let r1 = tcb.register_task_instance(instance_id_1);
    match r1 {
        Result::Ok(()) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Running);
    let f1 = tcb.fail_task_instance(instance_id_1);
    match f1 {
        Result::Ok(st) => {
            assert(st == TaskState::Ready);
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Ready);
    let r2 = tcb.register_task_instance(instance_id_2);
    match r2 {
        Result::Ok(()) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Running);
    let f2 = tcb.fail_task_instance(instance_id_2);
    match f2 {
        Result::Ok(st) => {
            assert(st == TaskState::Failed);
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Failed);
    let r3 = tcb.register_task_instance(instance_id_3);
    match r3 {
        Result::Err(Error::TaskAlreadyTerminated(st)) => {
            assert(st == TaskState::Failed);
        },
        _ => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Failed);
}

/// The parent-completion edge: a Pending child whose last unfinished parent
/// completed becomes `Ready`, and it can then run.
fn scenario_pending_becomes_ready(tcb: &mut TaskControlBlockBase, instance_id: u64)
    requires
        tcb.state == TaskState::Pending,
        tcb.instance_pool.max_num_instances >= 1,
        inv(view(*old(tcb))),
    ensures final(tcb).state == TaskState::Running,
{
    proof {
        reveal(view);
    }
    tcb.become_ready();
    assert(tcb.state == TaskState::Ready);
    let r = tcb.register_task_instance(instance_id);
    match r {
        Result::Ok(()) => {
        },
        Result::Err(_) => {
            assert(false);
        },
    }
    assert(tcb.state == TaskState::Running);
}

/// Runs every executable scenario proof against the model at runtime.
/// The scenarios are verified statically; this entry point exists so they can
/// also be exercised as plain code (see examples/scenarios.rs). Returns true.
pub fn run_all_scenarios() -> (all_passed: bool) {
    proof {
        reveal(view);
    }
    let mut tcb_retry = TaskControlBlockBase::new(TaskState::Ready, 1, 1);
    scenario_retry_then_terminal(&mut tcb_retry, 1, 2, 3);

    let mut tcb_pending = TaskControlBlockBase::new(TaskState::Pending, 1, 1);
    scenario_pending_becomes_ready(&mut tcb_pending, 4);

    let mut tcb_success = TaskControlBlockBase::new(TaskState::Ready, 3, 1);
    let _ = tcb_success.register_task_instance(5);
    let _ = tcb_success.register_task_instance(6);
    scenario_one_success_per_task(&mut tcb_success, 5, 6);

    let mut tcb_unknown = TaskControlBlockBase::new(TaskState::Ready, 1, 1);
    let _ = tcb_unknown.register_task_instance(7);
    scenario_unknown_instance_is_rejected(&mut tcb_unknown, 99);

    let mut tcb_terminal = TaskControlBlockBase::new(TaskState::Ready, 1, 1);
    let _ = tcb_terminal.register_task_instance(8);
    let _ = tcb_terminal.succeed_task_instance(8);
    scenario_terminal_accepts_no_new_instance(&mut tcb_terminal, 9);
    true
}

} // verus!
