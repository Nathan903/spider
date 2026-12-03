// C6 of notionsdoc.md §7.2: the task state machine, and one success per task.
//
// The model mirrors the task control block (TCB) in
// components/spider-storage/src/cache/task.rs. It covers the state machine and the checks
// that decide each transition. It leaves out output and input payloads, prepared children,
// hooks, async, and the tokio mutex (each method body runs under the TCB lock).
// `SharedTaskControlBlock::reset` is excluded: it is assumed never to run.
// A termination TCB is the same model with no parents and no outputs.
//
// Trusted, not proved here: vstd's specifications of `std::collections::HashSet` and of
// `obeys_key_model` / `builds_valid_hashers`, and the mutual exclusion of the TCB lock.

use std::collections::HashSet;

use vstd::prelude::*;

verus! {

broadcast use vstd::std_specs::hash::group_hash_axioms;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

// The failure messages of `Failed` are not modeled: no check reads them.
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Rejection {
    TaskAlreadyTerminated,
    TaskInstanceLimitExceeded,
    InvalidTaskInstanceId,
    TaskNotReady,
    TaskNotRunning,
    TaskGraphCorrupted,
    OutputsLengthMismatch,
    // The error of `fetch_inputs`, whose cause is not modeled.
    InputsUnavailable,
}

pub open spec fn terminal(s: TaskState) -> bool {
    s is Succeeded || s is Failed || s is Cancelled
}

// The allowed state changes of a task. `Cancelled` is reachable from any non-terminal state.
pub open spec fn legal_edge(pre: TaskState, post: TaskState) -> bool {
    pre == post || (pre is Pending && post is Ready) || (pre is Ready && post is Running)
        || (pre is Running && (post is Succeeded || post is Failed || post is Ready))
        || (!terminal(pre) && post is Cancelled)
}

impl TaskState {
    fn is_terminal(&self) -> (r: bool)
        ensures
            r == terminal(*self),
    {
        match *self {
            TaskState::Succeeded | TaskState::Failed | TaskState::Cancelled => true,
            TaskState::Pending | TaskState::Ready | TaskState::Running => false,
        }
    }
}

// The instance pool. `instance_ids` is the production `HashSet<TaskInstanceId>`.
pub struct InstancePool {
    pub instance_ids: HashSet<u64>,
    pub max_num_instances: usize,
}

impl InstancePool {
    fn is_full(&self) -> bool {
        self.instance_ids.len() >= self.max_num_instances
    }

    fn add(&mut self, instance_id: u64)
        ensures
            final(self).instance_ids@ == old(self).instance_ids@.insert(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.insert(instance_id);
    }

    fn remove(&mut self, instance_id: u64) -> (removed: bool)
        ensures
            removed == old(self).instance_ids@.contains(instance_id),
            final(self).instance_ids@ == old(self).instance_ids@.remove(instance_id),
            final(self).max_num_instances == old(self).max_num_instances,
    {
        self.instance_ids.remove(&instance_id)
    }

    fn contains(&self, instance_id: u64) -> (found: bool)
        ensures
            found == self.instance_ids@.contains(instance_id),
    {
        self.instance_ids.contains(&instance_id)
    }

    fn is_empty(&self) -> (empty: bool)
        ensures
            empty == self.instance_ids@.is_empty(),
    {
        self.instance_ids.is_empty()
    }
}

pub struct RetryCounter {
    pub max_num_retries_allowed: usize,
    pub retry_count: usize,
}

impl RetryCounter {
    // Returns the number of retries left before this call, or 0 when none are left.
    fn retry(&mut self) -> (left: usize)
        ensures
            old(self).retry_count == 0 ==> (left == 0 && final(self).retry_count == 0),
            old(self).retry_count > 0 ==> (left == old(self).retry_count && final(self).retry_count == old(self).retry_count - 1),
            final(self).max_num_retries_allowed == old(self).max_num_retries_allowed,
    {
        if self.retry_count == 0 {
            return 0;
        }
        let left = self.retry_count;
        self.retry_count = self.retry_count - 1;
        left
    }
}

pub struct TaskControlBlockBase {
    pub state: TaskState,
    pub instance_pool: InstancePool,
    pub retry_counter: RetryCounter,
}

impl TaskControlBlockBase {
    // The invariant of every reachable base TCB.
    pub open spec fn wf(&self) -> bool {
        &&& self.instance_pool.max_num_instances >= 1
        &&& self.retry_counter.retry_count <= self.retry_counter.max_num_retries_allowed
        &&& (self.state is Running) ==> !self.instance_pool.instance_ids@.is_empty()
        &&& (self.state is Pending || self.state is Ready) ==> self.instance_pool.instance_ids@.is_empty()
    }

    pub open spec fn cfg(&self) -> (usize, usize) {
        (self.instance_pool.max_num_instances, self.retry_counter.max_num_retries_allowed)
    }

    pub open spec fn snapshot(&self) -> (TaskState, Set<u64>, usize) {
        (self.state, self.instance_pool.instance_ids@, self.retry_counter.retry_count)
    }

    // Mirrors `TaskControlBlockBase::ensure_registrable`.
    fn ensure_registrable(&self) -> (r: Result<(), Rejection>)
        ensures
            match r {
                Ok(()) => !terminal(self.state) && (self.state is Ready || self.state is Running),
                Err(Rejection::TaskAlreadyTerminated) => terminal(self.state),
                Err(Rejection::TaskNotReady) => self.state is Pending,
                Err(Rejection::TaskInstanceLimitExceeded) => self.state is Ready || self.state is Running,
                Err(_) => false,
            },
    {
        if self.state.is_terminal() {
            return Err(Rejection::TaskAlreadyTerminated);
        }
        match self.state {
            TaskState::Ready | TaskState::Running => {}
            _ => return Err(Rejection::TaskNotReady),
        }
        if self.instance_pool.is_full() {
            return Err(Rejection::TaskInstanceLimitExceeded);
        }
        Ok(())
    }

    // Mirrors `TaskControlBlockBase::add_task_instance`.
    fn add_task_instance(&mut self, instance_id: u64)
        requires
            self.wf(),
            self.state is Ready || self.state is Running,
        ensures
            final(self).wf(),
            final(self).state is Running,
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.insert(instance_id),
            final(self).cfg() == old(self).cfg(),
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
    {
        self.instance_pool.add(instance_id);
        self.state = TaskState::Running;
    }

    // Mirrors `TaskControlBlockBase::admit_success`.
    fn admit_success(&mut self, instance_id: u64) -> (r: Result<(), Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            legal_edge(old(self).state, final(self).state),
            match r {
                Ok(()) => old(self).instance_pool.instance_ids@.contains(instance_id) && old(self).state is Running && final(self).snapshot() == old(self).snapshot(),
                Err(Rejection::InvalidTaskInstanceId) => !old(self).instance_pool.instance_ids@.contains(instance_id) && final(self).snapshot() == old(self).snapshot(),
                Err(Rejection::TaskAlreadyTerminated) => old(self).instance_pool.instance_ids@.contains(instance_id) && terminal(old(self).state) && final(self).state == old(self).state && final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id) && final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
                Err(_) => false,
            },
    {
        if !self.instance_pool.contains(instance_id) {
            return Err(Rejection::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            self.instance_pool.remove(instance_id);
            return Err(Rejection::TaskAlreadyTerminated);
        }
        match self.state {
            TaskState::Running => Ok(()),
            _ => Err(Rejection::TaskNotRunning),
        }
    }

    // Mirrors `TaskControlBlockBase::succeed_task_instance`.
    fn succeed_task_instance(&mut self, instance_id: u64) -> (r: Result<(), Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            legal_edge(old(self).state, final(self).state),
            match r {
                Ok(()) => old(self).instance_pool.instance_ids@.contains(instance_id) && old(self).state is Running && final(self).state is Succeeded && final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id),
                Err(Rejection::InvalidTaskInstanceId) => !old(self).instance_pool.instance_ids@.contains(instance_id) && final(self).snapshot() == old(self).snapshot(),
                Err(Rejection::TaskAlreadyTerminated) => old(self).instance_pool.instance_ids@.contains(instance_id) && terminal(old(self).state) && final(self).state == old(self).state && final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id),
                Err(_) => false,
            },
    {
        if !self.instance_pool.remove(instance_id) {
            return Err(Rejection::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            return Err(Rejection::TaskAlreadyTerminated);
        }
        match self.state {
            TaskState::Running => {
                self.state = TaskState::Succeeded;
                Ok(())
            }
            _ => Err(Rejection::TaskNotRunning),
        }
    }

    // Mirrors `TaskControlBlockBase::fail_task_instance`. The message is dropped.
    fn fail_task_instance(&mut self, instance_id: u64) -> (r: Result<TaskState, Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            legal_edge(old(self).state, final(self).state),
            match r {
                Ok(s) => old(self).state is Running && old(self).instance_pool.instance_ids@.contains(instance_id) && final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id) && s == final(self).state && (old(self).retry_counter.retry_count == 0 ==> (final(self).state is Failed && final(self).retry_counter.retry_count == 0)) && (old(self).retry_counter.retry_count > 0 ==> (final(self).retry_counter.retry_count == old(self).retry_counter.retry_count - 1 && (final(self).instance_pool.instance_ids@.is_empty() ==> final(self).state is Ready) && (!final(self).instance_pool.instance_ids@.is_empty() ==> final(self).state is Running))),
                Err(Rejection::InvalidTaskInstanceId) => !old(self).instance_pool.instance_ids@.contains(instance_id) && final(self).snapshot() == old(self).snapshot(),
                Err(Rejection::TaskAlreadyTerminated) => old(self).instance_pool.instance_ids@.contains(instance_id) && terminal(old(self).state) && final(self).state == old(self).state && final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id) && final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
                Err(_) => false,
            },
    {
        if !self.instance_pool.remove(instance_id) {
            return Err(Rejection::InvalidTaskInstanceId);
        }
        if self.state.is_terminal() {
            return Err(Rejection::TaskAlreadyTerminated);
        }
        match self.state {
            TaskState::Running => {}
            _ => return Err(Rejection::TaskNotRunning),
        }
        if self.retry_counter.retry() != 0 {
            self.state = if self.instance_pool.is_empty() { TaskState::Ready } else { TaskState::Running };
        } else {
            self.state = TaskState::Failed;
        }
        Ok(self.state)
    }

    // Mirrors `TaskControlBlockBase::force_remove_task_instance`.
    fn force_remove_task_instance(&mut self, instance_id: u64) -> (removed: bool)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            legal_edge(old(self).state, final(self).state),
            removed == old(self).instance_pool.instance_ids@.contains(instance_id),
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@.remove(instance_id),
            (removed && old(self).state is Running && final(self).instance_pool.instance_ids@.is_empty()) ==> final(self).state is Ready,
            !(removed && old(self).state is Running && final(self).instance_pool.instance_ids@.is_empty()) ==> final(self).state == old(self).state,
    {
        let removed = self.instance_pool.remove(instance_id);
        let running = match self.state {
            TaskState::Running => true,
            _ => false,
        };
        if removed && running && self.instance_pool.is_empty() {
            self.state = TaskState::Ready;
        }
        removed
    }

    // Mirrors `TaskControlBlockBase::cancel_non_terminal`.
    fn cancel_non_terminal(&mut self)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).instance_pool.instance_ids@ == old(self).instance_pool.instance_ids@,
            final(self).retry_counter.retry_count == old(self).retry_counter.retry_count,
            legal_edge(old(self).state, final(self).state),
            terminal(old(self).state) ==> final(self).state == old(self).state,
            !terminal(old(self).state) ==> final(self).state is Cancelled,
    {
        if !self.state.is_terminal() {
            self.state = TaskState::Cancelled;
        }
    }
}

// The regular TCB. The termination TCB is this type with `num_parents == 0`
// and `num_outputs == 0`.
pub struct TaskControlBlock {
    pub base: TaskControlBlockBase,
    pub num_parents: usize,
    pub num_unfinished_parents: usize,
    pub num_outputs: usize,
}

impl TaskControlBlock {
    // The invariant of every reachable TCB. The parent counter is positive only while the
    // task waits (`Pending`) or was cancelled.
    pub open spec fn wf(&self) -> bool {
        &&& self.base.wf()
        &&& self.num_unfinished_parents <= self.num_parents
        &&& self.num_unfinished_parents > 0 ==> (self.base.state is Pending || self.base.state is Cancelled)
        &&& self.base.state is Pending ==> self.num_unfinished_parents > 0
    }

    pub open spec fn cfg(&self) -> (usize, usize, (usize, usize)) {
        (self.num_parents, self.num_outputs, self.base.cfg())
    }

    // Mirrors `TaskControlBlock` creation and `InstancePool::create` /
    // `RetryCounter::new`.
    pub fn new(
        num_parents: usize,
        max_num_instances: usize,
        max_num_retries_allowed: usize,
        num_outputs: usize,
    ) -> (tcb: TaskControlBlock)
        ensures
            tcb.wf(),
            num_parents == 0 ==> tcb.base.state is Ready,
            num_parents > 0 ==> tcb.base.state is Pending,
            tcb.num_parents == num_parents,
            tcb.num_outputs == num_outputs,
    {
        let state = if num_parents == 0 { TaskState::Ready } else { TaskState::Pending };
        let max_instances = if max_num_instances >= 1 { max_num_instances } else { 1 };
        TaskControlBlock {
            base: TaskControlBlockBase {
                state,
                instance_pool: InstancePool {
                    instance_ids: HashSet::new(),
                    max_num_instances: max_instances,
                },
                retry_counter: RetryCounter {
                    max_num_retries_allowed,
                    retry_count: max_num_retries_allowed,
                },
            },
            num_parents,
            num_unfinished_parents: num_parents,
            num_outputs,
        }
    }

    // Mirrors `SharedTaskControlBlock::register_task_instance`: ensure, fetch
    // the inputs, then add.
    fn register(&mut self, instance_id: u64, inputs_ready: bool) -> (r: Result<(), Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            legal_edge(old(self).base.state, final(self).base.state),
            r is Ok ==> ((old(self).base.state is Ready || old(self).base.state is Running) && final(self).base.state is Running && final(self).base.instance_pool.instance_ids@ == old(self).base.instance_pool.instance_ids@.insert(instance_id)),
            terminal(old(self).base.state) ==> r matches Err(Rejection::TaskAlreadyTerminated),
            r is Err ==> final(self).base.snapshot() == old(self).base.snapshot(),
    {
        match self.base.ensure_registrable() {
            Ok(()) => {}
            Err(e) => return Err(e),
        }
        if !inputs_ready {
            return Err(Rejection::InputsUnavailable);
        }
        self.base.add_task_instance(instance_id);
        Ok(())
    }

    // Mirrors `SharedTaskControlBlock::admit_task_instance_success`.
    fn admit_success(&mut self, instance_id: u64, num_task_outputs: usize) -> (r: Result<(), Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            legal_edge(old(self).base.state, final(self).base.state),
            r is Ok ==> (old(self).base.instance_pool.instance_ids@.contains(instance_id) && old(self).base.state is Running && final(self).base.snapshot() == old(self).base.snapshot()),
            r is Err ==> final(self).base.state == old(self).base.state,
    {
        if num_task_outputs != self.num_outputs {
            return Err(Rejection::OutputsLengthMismatch);
        }
        self.base.admit_success(instance_id)
    }

    // Mirrors `SharedTaskControlBlock::succeed_task_instance`, up to the
    // successor loop. The loop is modeled by `release_parent` on each child.
    fn succeed(&mut self, instance_id: u64, num_task_outputs: usize) -> (r: Result<(), Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).num_unfinished_parents == old(self).num_unfinished_parents,
            legal_edge(old(self).base.state, final(self).base.state),
            r is Ok ==> (old(self).base.instance_pool.instance_ids@.contains(instance_id) && old(self).base.state is Running && final(self).base.state is Succeeded),
            r is Err ==> final(self).base.state == old(self).base.state,
    {
        if num_task_outputs != self.num_outputs {
            return Err(Rejection::OutputsLengthMismatch);
        }
        self.base.succeed_task_instance(instance_id)
    }

    // Mirrors the body of the successor loop in `SharedTaskControlBlock::succeed_task_instance`,
    // applied to one child.
    fn release_parent(&mut self) -> (r: Result<bool, Rejection>)
        requires
            self.wf(),
        ensures
            final(self).wf(),
            final(self).cfg() == old(self).cfg(),
            final(self).base.instance_pool.instance_ids@ == old(self).base.instance_pool.instance_ids@,
            final(self).base.retry_counter.retry_count == old(self).base.retry_counter.retry_count,
            legal_edge(old(self).base.state, final(self).base.state),
            match r {
                Ok(true) => old(self).num_unfinished_parents == 1 && old(self).base.state is Pending && final(self).base.state is Ready && final(self).num_unfinished_parents == 0,
                Ok(false) => old(self).num_unfinished_parents > 1 && final(self).num_unfinished_parents == old(self).num_unfinished_parents - 1 && final(self).base.state == old(self).base.state,
                Err(Rejection::TaskGraphCorrupted) => final(self).base.state == old(self).base.state,
                Err(_) => false,
            },
    {
        if self.num_unfinished_parents == 0 {
            return Err(Rejection::TaskGraphCorrupted);
        }
        self.num_unfinished_parents = self.num_unfinished_parents - 1;
        if self.num_unfinished_parents != 0 {
            return Ok(false);
        }
        if self.base.state.is_terminal() {
            return Err(Rejection::TaskGraphCorrupted);
        }
        self.base.state = TaskState::Ready;
        Ok(true)
    }
}

// One operation on a TCB, as a caller of the report or scheduler paths issues it.
#[derive(Clone, Copy)]
pub enum Op {
    Register(u64, bool),
    Admit(u64, usize),
    Succeed(u64, usize),
    Fail(u64),
    ForceRemove(u64),
    Cancel,
    ReleaseParent,
}

// Runs any finite sequence of operations on one TCB and counts the successful `succeed`
// calls. Proves C6's "one success per task": the count is at most 1, and after a success the
// task is `Succeeded`.
pub fn run_trace(tcb: &mut TaskControlBlock, ops: &Vec<Op>) -> (successes: usize)
    requires
        tcb.wf(),
    ensures
        final(tcb).wf(),
        successes <= 1,
        successes == 1 ==> final(tcb).base.state is Succeeded,
{
    let mut successes: usize = 0;
    let mut i: usize = 0;
    while i < ops.len()
        invariant
            tcb.wf(),
            i <= ops.len(),
            successes <= 1,
            successes == 1 ==> tcb.base.state is Succeeded,
        decreases
            ops.len() - i,
    {
        match ops[i] {
            Op::Register(id, inputs_ready) => {
                let _ = tcb.register(id, inputs_ready);
            }
            Op::Admit(id, n) => {
                let _ = tcb.admit_success(id, n);
            }
            Op::Succeed(id, n) => {
                match tcb.succeed(id, n) {
                    Ok(()) => {
                        successes = successes + 1;
                    }
                    Err(_) => {}
                }
            }
            Op::Fail(id) => {
                let _ = tcb.base.fail_task_instance(id);
            }
            Op::ForceRemove(id) => {
                let _ = tcb.base.force_remove_task_instance(id);
            }
            Op::Cancel => {
                tcb.base.cancel_non_terminal();
            }
            Op::ReleaseParent => {
                let _ = tcb.release_parent();
            }
        }
        i = i + 1;
    }
    successes
}

} // verus!

fn main() {}
