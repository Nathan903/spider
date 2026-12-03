//! Verus proof of invariant C6 of `notionsdoc.md` §7.2 for the task control blocks of
//! `spider-storage`'s job cache.
//!
//! C6: "**Task state machine, and one success per task.** `Pending → Ready → Running →
//! `Succeeded`, `Failed` or `Cancelled`, with `Running → Ready` on a retry. A terminal task
//! accepts no new instance, and an unknown instance is rejected."
//!
//! # What is proved
//!
//! Every operation below carries [`inv`] (the C6 invariant) as a `requires`/`ensures` pair,
//! so `inv` holds from [`TaskStateMachine::create`] through any sequence of operations:
//!
//! * `inv.history` is a walk of the machine's edges that starts in an initial state
//!   ([`c6_is_path`]): every state change is a planned move ([`c6_move`]), and a rejected
//!   operation leaves the state unchanged.
//! * [`proof_terminal_state_is_final`]: once the history enters a terminal state, every later
//!   entry is that same state.
//! * [`proof_at_most_one_success_transition`]: the `Running → Succeeded` move occurs at most
//!   once in any history. [`TaskStateMachine::succeed_task_instance`] is the only operation
//!   that admits a success, it does so only as that move, and it increments
//!   `num_successes` only then — hence at most one success report per task is ever admitted
//!   ("one success per task").
//! * Registration on a terminal task is rejected and changes nothing; a success or failure
//!   report from an instance id that is not in the live-instance pool is rejected and
//!   changes nothing ("a terminal task accepts no new instance, and an unknown instance is
//!   rejected").
//! * As a by-product, the number of live instances never exceeds the task's instance limit
//!   (the task-level part of C9).
//!
//! # Correspondence with `components/spider-storage/src/cache/task.rs`
//!
//! [`TaskStateMachine`] is a sequential model of one task control block. The real code
//! serializes every operation on a task through the `tokio::sync::Mutex` around that task's
//! control block (`SharedTaskControlBlock::inner`), so the interleaving of distinct tasks
//! does not affect one task's state machine, and the model is the per-task sequential object
//! that the mutex produces. This serialization is an assumption of the proof (see the crate
//! README).
//!
//! | Model | Real code |
//! | --- | --- |
//! | [`TaskState`] | `spider_core::task::TaskState` |
//! | `TaskStateMachine.state` | `TaskControlBlockBase::state` |
//! | `TaskStateMachine.live` | `InstancePool::instance_ids` |
//! | `TaskStateMachine.max_instances` | `InstancePool::max_num_instances` |
//! | `TaskStateMachine.retries_left` | `RetryCounter::retry_count` |
//! | `TaskStateMachine.num_unfinished_parents` | `TaskControlBlock::num_unfinished_parents` |
//! | [`TaskStateMachine::create`] | the constructors of `SharedTaskControlBlock` and `SharedTerminationTaskControlBlock` |
//! | [`TaskStateMachine::ensure_registrable`] | `TaskControlBlockBase::ensure_registrable` |
//! | [`TaskStateMachine::add_task_instance`] | `TaskControlBlockBase::add_task_instance` |
//! | [`TaskStateMachine::register_task_instance`] | `TaskControlBlockBase::register_task_instance` |
//! | [`TaskStateMachine::admit_success`] | `TaskControlBlockBase::admit_success` |
//! | [`TaskStateMachine::succeed_task_instance`] | `TaskControlBlockBase::succeed_task_instance` |
//! | [`TaskStateMachine::fail_task_instance`] | `TaskControlBlockBase::fail_task_instance` |
//! | [`TaskStateMachine::force_remove_task_instance`] | `TaskControlBlockBase::force_remove_task_instance` |
//! | [`TaskStateMachine::cancel_non_terminal`] | `TaskControlBlockBase::cancel_non_terminal` |
//! | [`TaskStateMachine::notify_parent_success`] | the per-child block of `SharedTaskControlBlock::succeed_task_instance` |
//! | [`TaskStateMachine::consume_retry`] | `RetryCounter::retry` |
//! | [`TaskStateMachineError`] | the variants of `StaleStateError` and `InternalError` that these methods return |
//!
//! `SharedTaskControlBlock::reset` is excluded: it moves a terminal task back to
//! `Pending`/`Ready` and clears the live-instance pool, which would break C6. It has no
//! callers in the repository, and the proof assumes it never runs.
//!
//! The fields and steps that the state machine never inspects are left out of the model: the
//! TDL context, the timeout policy, the input readers and output writers, and the prepared
//! children. `TaskState::Failed(String)` is modeled as `Failed(u64)`; no operation inspects
//! the message, and every property below is independent of the payload.

use vstd::prelude::*;

verus! {
mod task_state_machine {

    use vstd::hash_set::HashSetWithView;
    use vstd::prelude::*;
    use vstd::seq::Seq;

    /// Model of `spider_core::task::TaskState`.
    ///
    /// `Failed` carries the failure report's message as an opaque payload.
    pub enum TaskState {
        Pending,
        Ready,
        Running,
        Succeeded,
        Failed(u64),
        Cancelled,
    }

    /// Whether the state is one of the three terminal states, mirroring
    /// `TaskState::is_terminal`.
    pub open spec fn st_is_terminal(state: TaskState) -> bool {
        match state {
            TaskState::Succeeded => true,
            TaskState::Failed(_) => true,
            TaskState::Cancelled => true,
            _ => false,
        }
    }

    /// Exec-mode discriminator for [`st_is_terminal`].
    ///
    /// Verus cannot execute `==` on a custom enum, so the model's executable code discriminates
    /// through match expressions tied to the spec-level predicates by these wrappers.
    fn is_terminal(state: &TaskState) -> (result: bool)
        ensures result == st_is_terminal(*state)
    {
        match state {
            TaskState::Succeeded => true,
            TaskState::Failed(_) => true,
            TaskState::Cancelled => true,
            _ => false,
        }
    }

    /// Exec-mode discriminator for `state == TaskState::Running`.
    fn is_running(state: &TaskState) -> (result: bool)
        ensures result == (*state == TaskState::Running)
    {
        match state {
            TaskState::Running => true,
            _ => false,
        }
    }

    /// Exec-mode discriminator for `state == TaskState::Ready`.
    fn is_ready(state: &TaskState) -> (result: bool)
        ensures result == (*state == TaskState::Ready)
    {
        match state {
            TaskState::Ready => true,
            _ => false,
        }
    }

    /// The planned moves of the C6 machine:
    /// `Pending → Ready → Running → Succeeded`, `Failed` or `Cancelled`,
    /// with `Running → Ready` on a retry or on the removal of the last live instance.
    ///
    /// A non-terminal task can be cancelled from any of the three non-terminal states (§8.5: "A
    /// non-terminal task becomes `Cancelled`"). Terminal states have no outgoing moves.
    pub open spec fn c6_move(from: TaskState, to: TaskState) -> bool {
        match (from, to) {
            (TaskState::Pending, TaskState::Ready) => true,
            (TaskState::Ready, TaskState::Running) => true,
            (TaskState::Running, TaskState::Ready) => true,
            (TaskState::Running, TaskState::Succeeded) => true,
            (TaskState::Running, TaskState::Failed(_)) => true,
            (TaskState::Pending, TaskState::Cancelled) => true,
            (TaskState::Ready, TaskState::Cancelled) => true,
            (TaskState::Running, TaskState::Cancelled) => true,
            _ => false,
        }
    }

    /// A step of the machine: a planned move, or the no-op of an operation that was rejected or
    /// that does not change the state.
    ///
    /// Every operation appends the state it produced to the history, including operations that
    /// are rejected, so the walk in [`c6_is_path`] needs the reflexive case.
    pub open spec fn c6_step(from: TaskState, to: TaskState) -> bool {
        from == to || c6_move(from, to)
    }

    /// The states a task starts in: `Pending` when it has parents, else `Ready` (§8.5; a commit
    /// or cleanup task always starts `Ready`).
    pub open spec fn c6_is_initial(state: TaskState) -> bool {
        state == TaskState::Pending || state == TaskState::Ready
    }

    /// Whether a sequence of states is a walk of the machine from an initial state.
    pub open spec fn c6_is_path(history: Seq<TaskState>) -> bool {
        history.len() >= 1
        && c6_is_initial(history[0])
        && (forall|i: int| #![trigger history[i - 1], history[i]]
            1 <= i < history.len() ==> c6_step(history[i - 1], history[i]))
    }

    /// The rejections that the task checks under the task's lock can produce (§8.5), mapped to
    /// the error types of `crate::cache::error`.
    ///
    /// `AlreadyTerminal` models `StaleStateError::TaskAlreadyTerminated`, which carries the
    /// terminal state for diagnostics; the payload plays no role in the invariant, so the model
    /// drops it. `GraphCorrupted` models the two `InternalError::TaskGraphCorrupted` checks of
    /// the child-completion block.
    enum TaskStateMachineError {
        InstanceLimitExceeded,
        AlreadyTerminal,
        InvalidTaskInstanceId,
        NotReady,
        NotRunning,
        GraphCorrupted,
    }

    /// Sequential model of one task's control block: the `TaskControlBlockBase` state, instance
    /// pool and retry counter, plus the task's count of unfinished parents, which the real code
    /// keeps in the outer `TaskControlBlock`.
    ///
    /// `history` and `num_successes` are ghost bookkeeping that make C6's "always" claim
    /// checkable: `history` records the state after every operation, and `num_successes` counts
    /// the success reports the task has admitted.
    pub struct TaskStateMachine {
        pub state: TaskState,
        pub live: HashSetWithView<u64>,
        pub max_instances: usize,
        pub retries_left: usize,
        pub num_unfinished_parents: usize,
        pub history: Ghost<Seq<TaskState>>,
        pub num_successes: Ghost<int>,
    }

    /// The C6 invariant. `inv(m)` says:
    ///
    /// * `m.state`'s past (in `m.history`) is a walk of the machine that ends at `m.state`;
    /// * at most one success report was admitted, and one was admitted if and only if the task
    ///   is `Succeeded` ([`TaskStateMachine::succeed_task_instance`] is the only operation that
    ///   writes `Succeeded`);
    /// * a task with unfinished parents is `Pending`, or `Cancelled` (a cancel does not clear
    ///   the count), which is what makes the child-completion move fire only from `Pending`;
    /// * the number of live instances never exceeds the task's instance limit.
    ///
    /// The third conjunct is the part of C7 ("each task's count of unfinished parents equals its
    /// predecessors that have not succeeded") that C6's `Pending → Ready` edge depends on: a task
    /// whose parents have not all succeeded cannot be `Ready` or `Running`, so the only state
    /// the child-completion block can move to `Ready` is a `Pending` one.
    pub open spec fn inv(m: &TaskStateMachine) -> bool {
        m.max_instances >= 1
        && (0 <= m.num_successes@ && m.num_successes@ <= 1)
        && (m.num_successes@ == 1 <==> m.state == TaskState::Succeeded)
        && (m.num_unfinished_parents > 0
            ==> (m.state == TaskState::Pending || m.state == TaskState::Cancelled))
        && m.live@.finite()
        && m.live@.len() <= m.max_instances
        && c6_is_path(m.history@)
        && m.history@.last() == m.state
    }

    /// A step out of a terminal state is a no-op: terminal states have no outgoing moves in the
    /// C6 machine, so the only `c6_step` leaving one is the reflexive one.
    proof fn lemma_terminal_step_is_noop(from: TaskState, to: TaskState)
        requires st_is_terminal(from) && c6_step(from, to),
        ensures to == from
    {
    }

    /// Tail-recursive companion of [`proof_terminal_state_is_final`], proved by induction on the
    /// suffix.
    proof fn proof_terminal_state_is_final_aux(
        history: Seq<TaskState>,
        first: int,
        last: int,
    )
        requires
            c6_is_path(history),
            0 <= first <= last < history.len(),
            st_is_terminal(history[first]),
        ensures forall|later: int| first <= later <= last ==> history[later] == history[first],
        decreases last - first,
    {
        if last == first {
            return;
        }
        proof_terminal_state_is_final_aux(history, first, last - 1);
        assert(history[last - 1] == history[first]);
        assert(st_is_terminal(history[last - 1]));
        assert(c6_step(history[last - 1], history[last]));
        lemma_terminal_step_is_noop(history[last - 1], history[last]);
    }

    /// Every entry at or after a terminal entry of a walk repeats that entry.
    ///
    /// This is the task-level reading of "terminal states are final" that C6's "one success per
    /// task" implies: once a task enters `Succeeded`, `Failed` or `Cancelled`, no operation
    /// changes its state again, and nothing can move it back into a non-terminal state.
    proof fn proof_terminal_state_is_final(history: Seq<TaskState>, first: int)
        requires
            c6_is_path(history),
            0 <= first < history.len(),
            st_is_terminal(history[first]),
        ensures forall|later: int| first <= later < history.len()
            ==> history[later] == history[first],
    {
        proof_terminal_state_is_final_aux(history, first, history.len() - 1);
    }

    /// The `Running → Succeeded` move occurs at most once in a walk of the machine.
    ///
    /// Combined with [`TaskStateMachine::succeed_task_instance`]'s contract — the only operation
    /// that admits a success, and only as that move — this is C6's "one success per task": no
    /// sequence of reports, retries, cancels or instance-pool removals can ever admit a second
    /// success for the same task.
    proof fn proof_at_most_one_success_transition(history: Seq<TaskState>)
        requires c6_is_path(history),
        ensures
            forall|first: int, second: int|
                #![trigger history[first - 1], history[second - 1]]
                1 <= first < history.len()
                && 1 <= second < history.len()
                && history[first - 1] == TaskState::Running
                && history[first] == TaskState::Succeeded
                && history[second - 1] == TaskState::Running
                && history[second] == TaskState::Succeeded
                ==> first == second,
    {
        assert forall|first: int, second: int|
            #![trigger history[first - 1], history[second - 1]]
            1 <= first < history.len()
            && 1 <= second < history.len()
            && history[first - 1] == TaskState::Running
            && history[first] == TaskState::Succeeded
            && history[second - 1] == TaskState::Running
            && history[second] == TaskState::Succeeded
            implies first == second by {
            if first < second {
                assert(first <= second - 1);
                assert(st_is_terminal(history[first]));
                proof_terminal_state_is_final(history, first);
                assert(history[second - 1] == history[first]);
                assert(history[second - 1] == TaskState::Succeeded);
                assert(history[second - 1] != TaskState::Running);
                assert(false);
            } else if second < first {
                assert(second <= first - 1);
                assert(st_is_terminal(history[second]));
                proof_terminal_state_is_final(history, second);
                assert(history[first - 1] == history[second]);
                assert(history[first - 1] == TaskState::Succeeded);
                assert(history[first - 1] != TaskState::Running);
                assert(false);
            }
        };
    }

    /// Appending the state an operation produced to a walk yields a walk.
    ///
    /// Every operation proves its own `c6_step(previous, next)` — or leaves the state unchanged —
    /// and then applies this lemma through [`TaskStateMachine::record_step`], so
    /// `c6_is_path(history)` is inductive across the whole sequence of operations on the task.
    proof fn lemma_path_push(history: Seq<TaskState>, previous: TaskState, next: TaskState)
        requires c6_is_path(history) && history.last() == previous && c6_step(previous, next),
        ensures c6_is_path(history.push(next)) && history.push(next).last() == next
    {
        let extended = history.push(next);
        assert(extended.len() == history.len() + 1);
        assert(extended[history.len() as int] == next);
        assert forall|i: int|
            #![trigger extended[i - 1], extended[i]]
            1 <= i < extended.len() implies c6_step(extended[i - 1], extended[i]) by {
            if i < extended.len() - 1 {
                assert(extended[i] == history[i]);
                assert(extended[i - 1] == history[i - 1]);
            } else {
                assert(i == extended.len() - 1);
                assert(extended[i - 1] == history[history.len() - 1]);
                assert(history[history.len() - 1] == history.last());
            }
        }
    }

    /// Inserting an element that is not in the set and removing it again leaves the set
    /// unchanged.
    proof fn lemma_set_insert_remove_absent(s: vstd::set::Set<u64>, id: u64)
        requires !s.contains(id),
        ensures s.insert(id).remove(id) == s
    {
        assert forall|element: u64| #![auto]
            s.insert(id).remove(id).contains(element) == s.contains(element) by {
            if element == id {
                vstd::set::axiom_set_remove_same(s.insert(id), id);
            } else {
                vstd::set::axiom_set_remove_different(s.insert(id), element, id);
                vstd::set::axiom_set_insert_different(s, element, id);
            }
        }
        assert(s.insert(id).remove(id) =~= s);
    }

    /// Removing an element that is not in the set leaves the set unchanged.
        proof fn lemma_set_remove_absent(s: vstd::set::Set<u64>, id: u64)
            requires !s.contains(id),
            ensures s.remove(id) == s
        {
            assert forall|element: u64| #![auto]
                s.remove(id).contains(element) == s.contains(element) by {
                if element != id {
                    vstd::set::axiom_set_remove_different(s, element, id);
                } else {
                    vstd::set::axiom_set_remove_same(s, id);
                }
            }
            assert(s.remove(id) =~= s);
        }

        /// Reconstructs a value equal to the given state.
    ///
    /// The model needs a state value both stored in the machine and returned by
    /// [`TaskStateMachine::fail_task_instance`], and Verus code cannot derive `Clone`, so the
    /// operations copy through this match.
    fn copy_state(state: &TaskState) -> (copy: TaskState)
        ensures copy == *state
    {
        match state {
            TaskState::Pending => TaskState::Pending,
            TaskState::Ready => TaskState::Ready,
            TaskState::Running => TaskState::Running,
            TaskState::Succeeded => TaskState::Succeeded,
            TaskState::Failed(message) => TaskState::Failed(*message),
            TaskState::Cancelled => TaskState::Cancelled,
        }
    }

    impl TaskStateMachine {
        /// Creates a task in its initial state, mirroring the constructors of
        /// `SharedTaskControlBlock` and `SharedTerminationTaskControlBlock`:
        /// `Pending` if the task has parents, else `Ready`; an empty live-instance pool; the
        /// retry counter at `max_retries`; the count of unfinished parents at `num_parents`; and
        /// the instance limit raised to at least 1 (`InstancePool::create`).
        ///
        /// # Returns
        ///
        /// The task in a state that satisfies [`inv`], ready for any sequence of operations.
        fn create(
            num_parents: usize,
            max_instances: usize,
            max_retries: usize,
        ) -> (task: TaskStateMachine)
            ensures
                inv(&task),
                task.state == (if num_parents == 0 {
                    TaskState::Ready
                } else {
                    TaskState::Pending
                }),
                task.num_unfinished_parents == num_parents,
                task.max_instances == (if max_instances < 1 { 1 } else { max_instances }),
                task.retries_left == max_retries,
                task.live@.is_empty(),
                task.num_successes@ == 0,
        {
            proof {
                broadcast use vstd::std_specs::hash::axiom_u64_obeys_hash_table_key_model;
                broadcast use vstd::set::axiom_set_empty_finite::<u64>;
                broadcast use vstd::set::axiom_set_empty_len::<u64>;
            }
            let state = if num_parents == 0 {
                TaskState::Ready
            } else {
                TaskState::Pending
            };
            let max_instances = if max_instances < 1 { 1 } else { max_instances };
            let live = HashSetWithView::new();
            assert(live@ =~= vstd::set::Set::empty());
            TaskStateMachine {
                state,
                live,
                max_instances,
                retries_left: max_retries,
                num_unfinished_parents: num_parents,
                history: Ghost(Seq::empty().push(state)),
                num_successes: Ghost(0),
            }
        }

        /// Whether the live-instance pool is full, mirroring `InstancePool::is_full`.
        fn is_full(&self) -> (result: bool)
            ensures result == (self.live@.len() >= self.max_instances)
        {
            self.live.len() >= self.max_instances
        }

        /// Whether the live-instance pool is empty, mirroring `InstancePool::is_empty`.
        fn pool_is_empty(&self) -> (result: bool)
            ensures result == self.live@.is_empty()
        {
            self.live.is_empty()
        }

        /// Consumes one retry, mirroring `RetryCounter::retry`: returns the number of retries
        /// left before this call, or 0 when none were left, without going below 0.
        ///
        /// # Returns
        ///
        /// The number of retries left before the call, 0 if none were left.
        fn consume_retry(&mut self) -> (retries_left: usize)
            requires inv(self),
            ensures
                inv(final(self)),
                retries_left == (if old(self).retries_left == 0 {
                    0
                } else {
                    old(self).retries_left
                }),
                final(self).retries_left == (if old(self).retries_left == 0 {
                    0
                } else {
                    old(self).retries_left - 1
                }),
                final(self).state == old(self).state,
                final(self).live@ == old(self).live@,
                final(self).max_instances == old(self).max_instances,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
                final(self).history@ == old(self).history@,
                final(self).num_successes@ == old(self).num_successes@,
        {
            if self.retries_left == 0 {
                return 0;
            }
            let retries_left = self.retries_left;
            self.retries_left = retries_left - 1;
            retries_left
        }

        /// Records the state an operation produced in the ghost history.
        ///
        /// Every mutating operation calls this exactly once, with the state it produced, whether
        /// or not that state differs from the state it started from. The entry invariant gives
        /// `history.last() == the state at entry`, and the operation's own branches give the
        /// `c6_step` from the entry state to the produced state.
        fn record_step(&mut self)
            requires
                c6_is_path(old(self).history@),
                c6_step(old(self).history@.last(), old(self).state),
            ensures
                c6_is_path(final(self).history@),
                final(self).history@ == old(self).history@.push(final(self).state),
                final(self).history@.last() == final(self).state,
                final(self).state == old(self).state,
                final(self).live@ == old(self).live@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
                final(self).num_successes@ == old(self).num_successes@,
        {
            proof {
                lemma_path_push(self.history@, self.history@.last(), self.state);
                self.history = Ghost(self.history@.push(self.state));
            }
        }

        /// Checks that a new instance can be registered, mirroring
        /// `TaskControlBlockBase::ensure_registrable`: a terminal task rejects the registration,
        /// a task that is not `Ready` or `Running` (under the terminal check, a `Pending` task)
        /// is an internal error, and a full live-instance pool rejects the registration.
        ///
        /// # Returns
        ///
        /// `Ok(())` if a new instance can be registered.
        ///
        /// # Errors
        ///
        /// Returns an error if:
        ///
        /// * [`TaskStateMachineError::AlreadyTerminal`] if the task is in a terminal state.
        /// * [`TaskStateMachineError::NotReady`] if the task is `Pending`.
        /// * [`TaskStateMachineError::InstanceLimitExceeded`] if the instance limit is reached.
        ///
        /// C6: a terminal task accepts no new instance.
        fn ensure_registrable(&self) -> (result: Result<(), TaskStateMachineError>)
            requires inv(self),
            ensures
                result matches Ok(_) <==> (!st_is_terminal(self.state) && (self.state
                    == TaskState::Ready || self.state == TaskState::Running) && self.live@.len()
                    < self.max_instances),
                st_is_terminal(self.state) ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal),
                self.state == TaskState::Pending ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::NotReady),
                !st_is_terminal(self.state) && self.state != TaskState::Pending && self.live@.len()
                    >= self.max_instances ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::InstanceLimitExceeded),
        {
            if is_terminal(&self.state) {
                return Err(TaskStateMachineError::AlreadyTerminal);
            }
            if !is_ready(&self.state) && !is_running(&self.state) {
                return Err(TaskStateMachineError::NotReady);
            }
            if self.is_full() {
                return Err(TaskStateMachineError::InstanceLimitExceeded);
            }
            Ok(())
        }

        /// Adds an instance that [`Self::ensure_registrable`] admitted to the live-instance pool
        /// and moves the task to `Running`, mirroring `TaskControlBlockBase::add_task_instance`.
        ///
        /// The registration paths of the real code reach this only after the check passed, and
        /// after the input fetch of `SharedTaskControlBlock::register_task_instance`, which reads
        /// input slots and can fail without touching any state this model tracks.
        fn add_task_instance(&mut self, instance_id: u64)
            requires
                inv(self),
                !st_is_terminal(self.state),
                self.state == TaskState::Ready || self.state == TaskState::Running,
                self.live@.len() < self.max_instances,
            ensures
                inv(final(self)),
                final(self).state == TaskState::Running,
                final(self).live@ == old(self).live@.insert(instance_id),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                final(self).num_successes@ == old(self).num_successes@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
        {
            proof {
                vstd::set::axiom_set_insert_finite(self.live@, instance_id);
                vstd::set::axiom_set_insert_len(self.live@, instance_id);
            }
            self.live.insert(instance_id);
            self.state = TaskState::Running;
            self.record_step();
        }

        /// Registers a new task instance: the check of [`Self::ensure_registrable`] followed by
        /// the effect of [`Self::add_task_instance`], mirroring
        /// `TaskControlBlockBase::register_task_instance`.
        ///
        /// # Returns
        ///
        /// `Ok(())` once the instance is live and the task is `Running`.
        ///
        /// # Errors
        ///
        /// Forwards [`Self::ensure_registrable`]'s return values on failure. In every failure
        /// case the task's state and its live-instance pool are unchanged.
        ///
        /// C6: a terminal task accepts no new instance.
        fn register_task_instance(
            &mut self,
            instance_id: u64,
        ) -> (result: Result<(), TaskStateMachineError>)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                st_is_terminal(old(self).state) ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal) && final(self).state
                    == old(self).state && final(self).live@ == old(self).live@,
                old(self).state == TaskState::Pending ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::NotReady),
                result matches Ok(_) ==> final(self).state == TaskState::Running && final(self).live@
                    == old(self).live@.insert(instance_id),
                !st_is_terminal(old(self).state) && (old(self).state == TaskState::Ready || old(
                    self,
                ).state == TaskState::Running) && old(self).live@.len()
                    < old(self).max_instances ==> result matches Ok(_),
                result matches Err(_) ==> final(self).state == old(self).state && final(self).live@
                    == old(self).live@,
                final(self).num_successes@ == old(self).num_successes@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
        {
            let check = self.ensure_registrable();
            if let Err(error) = check {
                self.record_step();
                return Err(error);
            }
            self.add_task_instance(instance_id);
            Ok(())
        }

        /// Checks that the instance can succeed, mirroring `TaskControlBlockBase::admit_success`:
        /// an instance that is not in the live-instance pool is rejected, a terminal task's
        /// report is rejected and the instance leaves the pool, and a task that is not `Running`
        /// is an internal error. Otherwise nothing changes.
        ///
        /// # Returns
        ///
        /// `Ok(())` if the report can be admitted.
        ///
        /// # Errors
        ///
        /// Returns an error if:
        ///
        /// * [`TaskStateMachineError::InvalidTaskInstanceId`] if the instance is not live.
        /// * [`TaskStateMachineError::AlreadyTerminal`] if the task already terminated.
        /// * [`TaskStateMachineError::NotRunning`] if the task is `Ready`.
        ///
        /// C6: an unknown instance is rejected.
        fn admit_success(&mut self, instance_id: u64)
        -> (result: Result<(), TaskStateMachineError>)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                final(self).state == old(self).state,
                final(self).num_successes@ == old(self).num_successes@,
                !old(self).live@.contains(instance_id) ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::InvalidTaskInstanceId) && final(self).live@
                    == old(self).live@,
                st_is_terminal(old(self).state) && old(self).live@.contains(instance_id)
                    ==> result == Err::<(), TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal) && final(self).live@
                    == old(self).live@.remove(instance_id),
                old(self).state == TaskState::Running && old(self).live@.contains(instance_id)
                    ==> result matches Ok(_),
                result matches Ok(_) ==> old(self).state == TaskState::Running && final(self).live@
                    == old(self).live@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
        {
            if !self.live.contains(&instance_id) {
                self.record_step();
                return Err(TaskStateMachineError::InvalidTaskInstanceId);
            }
            if is_terminal(&self.state) {
                self.live.remove(&instance_id);
                self.record_step();
                return Err(TaskStateMachineError::AlreadyTerminal);
            }
            if !is_running(&self.state) {
                self.record_step();
                return Err(TaskStateMachineError::NotRunning);
            }
            self.record_step();
            Ok(())
        }

        /// Marks the instance as succeeded, mirroring `TaskControlBlockBase::succeed_task_instance`:
        /// the instance leaves the pool, a terminal task rejects the report, and a task that is
        /// not `Running` is an internal error; otherwise the task becomes `Succeeded`.
        ///
        /// # Returns
        ///
        /// `Ok(())` once the task is `Succeeded` and the instance has left the pool.
        ///
        /// # Errors
        ///
        /// Returns an error if:
        ///
        /// * [`TaskStateMachineError::InvalidTaskInstanceId`] if the instance is not live.
        /// * [`TaskStateMachineError::AlreadyTerminal`] if the task already terminated. On a
        /// terminal task, the reporting instance still leaves the pool with the rejection.
        /// * [`TaskStateMachineError::NotRunning`] if the task is `Ready`.
        ///
        /// C6: this is the only operation that admits a success, and it is admitted only once
        /// per task. `succeed_task_instance` returns `Ok` only as a `Running → Succeeded` move,
        /// and [`proof_at_most_one_success_transition`] bounds those moves to one, so a second
        /// report — a replay of the same instance id, which is no longer live, or a straggler
        /// instance of the terminated task — is always rejected.
        fn succeed_task_instance(
            &mut self,
            instance_id: u64,
        ) -> (result: Result<(), TaskStateMachineError>)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                st_is_terminal(old(self).state) ==> final(self).state == old(self).state,
                !old(self).live@.contains(instance_id) ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::InvalidTaskInstanceId) && final(self).state
                    == old(self).state && final(self).live@ == old(self).live@,
                st_is_terminal(old(self).state) && old(self).live@.contains(instance_id)
                    ==> result == Err::<(), TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal) && final(self).state
                    == old(self).state && final(self).live@
                    == old(self).live@.remove(instance_id),
                result matches Ok(_) ==> old(self).state == TaskState::Running && final(self).state
                    == TaskState::Succeeded && final(self).live@
                    == old(self).live@.remove(instance_id) && old(self).num_successes@ == 0
                    && final(self).num_successes@ == 1,
                old(self).state == TaskState::Running && old(self).live@.contains(instance_id)
                    ==> result matches Ok(_),
                result matches Err(_) ==> final(self).num_successes@ == old(self).num_successes@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
        {
            proof {
                vstd::set::axiom_set_remove_finite(self.live@, instance_id);
                vstd::set::axiom_set_remove_len(self.live@, instance_id);
            }
            if !self.live.remove(&instance_id) {
                proof {
                    lemma_set_remove_absent(old(self).live@, instance_id);
                }
                self.record_step();
                return Err(TaskStateMachineError::InvalidTaskInstanceId);
            }
            if is_terminal(&self.state) {
                self.record_step();
                return Err(TaskStateMachineError::AlreadyTerminal);
            }
            if !is_running(&self.state) {
                self.record_step();
                return Err(TaskStateMachineError::NotRunning);
            }
            self.state = TaskState::Succeeded;
            proof {
                self.num_successes = Ghost(self.num_successes@ + 1);
            }
            self.record_step();
            Ok(())
        }

        /// Marks the instance as failed, mirroring `TaskControlBlockBase::fail_task_instance`:
        /// the instance leaves the pool, a terminal task rejects the report, and a task that is
        /// not `Running` is an internal error; otherwise, with retries left the task goes back to
        /// `Ready` if the pool became empty or stays `Running` otherwise, and without retries the
        /// task becomes `Failed`.
        ///
        /// # Returns
        ///
        /// The task's new state on success.
        ///
        /// # Errors
        ///
        /// Returns an error if:
        ///
        /// * [`TaskStateMachineError::InvalidTaskInstanceId`] if the instance is not live.
        /// * [`TaskStateMachineError::AlreadyTerminal`] if the task already terminated.
        /// * [`TaskStateMachineError::NotRunning`] if the task is `Ready`.
        ///
        /// C6: the failure paths are the `Running → Ready` retry move and the `Running → Failed`
        /// terminal move.
        fn fail_task_instance(
            &mut self,
            instance_id: u64,
            error_message: u64,
        ) -> (result: Result<TaskState, TaskStateMachineError>)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                st_is_terminal(old(self).state) ==> final(self).state == old(self).state,
                !old(self).live@.contains(instance_id) ==> result
                    == Err::<TaskState, TaskStateMachineError>(TaskStateMachineError::InvalidTaskInstanceId) && final(self).state
                    == old(self).state && final(self).live@ == old(self).live@,
                st_is_terminal(old(self).state) && old(self).live@.contains(instance_id)
                    ==> result == Err::<TaskState, TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal) && final(self).state
                    == old(self).state && final(self).live@
                    == old(self).live@.remove(instance_id),
                result matches Ok(_) ==> result == Ok::<TaskState, TaskStateMachineError>(final(self).state) && final(self).live@
                    == old(self).live@.remove(instance_id),
                result matches Ok(_) && old(self).retries_left > 0 ==> (final(self).live@.is_empty()
                    ==> final(self).state == TaskState::Ready) && (!final(self).live@.is_empty()
                    ==> final(self).state == TaskState::Running),
                result matches Ok(_) && old(self).retries_left == 0 ==> final(self).state
                    == TaskState::Failed(error_message),
                result matches Ok(_) && old(self).retries_left > 0 ==> final(self).retries_left
                    == old(self).retries_left - 1,
                result matches Ok(_) && old(self).retries_left == 0 ==> final(self).retries_left
                    == 0,
                result matches Err(_) ==> final(self).retries_left == old(self).retries_left,
                final(self).max_instances == old(self).max_instances,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
                old(self).state == TaskState::Ready && old(self).live@.contains(instance_id)
                    ==> result
                    == Err::<TaskState, TaskStateMachineError>(TaskStateMachineError::NotRunning)
                    && final(self).state == old(self).state && final(self).live@
                    == old(self).live@.remove(instance_id),
                old(self).state == TaskState::Running && old(self).live@.contains(instance_id)
                    ==> result matches Ok(_),
                final(self).num_successes@ == old(self).num_successes@,
        {
            proof {
                vstd::set::axiom_set_remove_finite(self.live@, instance_id);
                vstd::set::axiom_set_remove_len(self.live@, instance_id);
            }
            if !self.live.remove(&instance_id) {
                proof {
                    lemma_set_remove_absent(old(self).live@, instance_id);
                }
                self.record_step();
                return Err(TaskStateMachineError::InvalidTaskInstanceId);
            }
            if is_terminal(&self.state) {
                self.record_step();
                return Err(TaskStateMachineError::AlreadyTerminal);
            }
            if !is_running(&self.state) {
                self.record_step();
                return Err(TaskStateMachineError::NotRunning);
            }
            if self.consume_retry() != 0 {
                let new_state = if self.pool_is_empty() {
                    TaskState::Ready
                } else {
                    TaskState::Running
                };
                self.state = copy_state(&new_state);
                self.record_step();
                return Ok(new_state);
            }
            let new_state = TaskState::Failed(error_message);
            self.state = copy_state(&new_state);
            self.record_step();
            Ok(new_state)
        }

        /// Forcefully removes an instance, mirroring
        /// `TaskControlBlockBase::force_remove_task_instance` (the instance pool's removal of a
        /// timed-out instance or an instance of a dead execution manager): a `Running` task whose
        /// last live instance was removed goes back to `Ready`; every other state is unchanged.
        ///
        /// # Returns
        ///
        /// Whether the instance was found and removed.
        ///
        /// C6: the only state change is the `Running → Ready` re-enqueue move.
        fn force_remove_task_instance(&mut self, instance_id: u64) -> (existed: bool)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                st_is_terminal(old(self).state) ==> final(self).state == old(self).state,
                existed == old(self).live@.contains(instance_id),
                final(self).live@ == old(self).live@.remove(instance_id),
                existed && old(self).state == TaskState::Running && final(self).live@.is_empty()
                    ==> final(self).state == TaskState::Ready,
                final(self).num_successes@ == old(self).num_successes@,
        {
            proof {
                vstd::set::axiom_set_remove_finite(self.live@, instance_id);
                vstd::set::axiom_set_remove_len(self.live@, instance_id);
            }
            let existed = self.live.remove(&instance_id);
            if existed && is_running(&self.state) && self.pool_is_empty() {
                self.state = TaskState::Ready;
            }
            self.record_step();
            existed
        }

        /// Cancels the task if it has not terminated, mirroring
        /// `TaskControlBlockBase::cancel_non_terminal` (a job's cancel, in the real code applied
        /// to every regular task and the commit task, each under its own lock).
        ///
        /// C6: the move into `Cancelled` comes from each of the three non-terminal states; a
        /// terminal task is unchanged.
        fn cancel_non_terminal(&mut self)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                st_is_terminal(old(self).state) ==> final(self).state == old(self).state,
                !st_is_terminal(old(self).state) ==> final(self).state
                    == TaskState::Cancelled,
                final(self).live@ == old(self).live@,
                final(self).num_successes@ == old(self).num_successes@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
                final(self).num_unfinished_parents == old(self).num_unfinished_parents,
        {
            if !is_terminal(&self.state) {
                self.state = TaskState::Cancelled;
            }
            self.record_step();
        }

        /// Applies a parent's success to this task, mirroring the per-child block of
        /// `SharedTaskControlBlock::succeed_task_instance`: a task that has no unfinished parents
        /// is a corrupt graph, the count of unfinished parents decreases by one, and the task
        /// whose count reached 0 becomes `Ready` — a terminal task is a corrupt graph, checked
        /// after the decrement, as in the real code.
        ///
        /// # Returns
        ///
        /// `Ok(())` once the count has decreased.
        ///
        /// # Errors
        ///
        /// Returns an error if:
        ///
        /// * [`TaskStateMachineError::GraphCorrupted`] if the task has no unfinished parents, or
        /// if the task whose count reached 0 is terminal.
        ///
        /// C6: the flip is the `Pending → Ready` move. The invariant supplies that a task with
        /// unfinished parents is `Pending` or `Cancelled`, and the terminal check rules out
        /// `Cancelled`, so the only state the flip moves is a `Pending` one.
        fn notify_parent_success(&mut self) -> (result: Result<(), TaskStateMachineError>)
            requires inv(self),
            ensures
                inv(final(self)),
                final(self).history@ == old(self).history@.push(final(self).state),
                c6_step(old(self).state, final(self).state),
                st_is_terminal(old(self).state) ==> final(self).state == old(self).state,
                old(self).num_unfinished_parents == 0 ==> result
                    == Err::<(), TaskStateMachineError>(TaskStateMachineError::GraphCorrupted) && final(self).state
                    == old(self).state && final(self).num_unfinished_parents
                    == old(self).num_unfinished_parents,
                old(self).num_unfinished_parents > 0 ==> final(self).num_unfinished_parents
                    == old(self).num_unfinished_parents - 1,
                old(self).num_unfinished_parents > 1 ==> (result matches Ok(_)) && final(self).state
                    == old(self).state,
                old(self).num_unfinished_parents == 1 && (result matches Ok(_)) ==> final(self).state
                    == TaskState::Ready && old(self).state == TaskState::Pending,
                old(self).num_unfinished_parents == 1 && st_is_terminal(old(self).state)
                    ==> result == Err::<(), TaskStateMachineError>(TaskStateMachineError::GraphCorrupted) && final(self).state
                    == old(self).state,
                old(self).num_unfinished_parents > 0
                    && !(old(self).num_unfinished_parents == 1
                        && st_is_terminal(old(self).state)) ==> result matches Ok(_),
                final(self).live@ == old(self).live@,
                final(self).num_successes@ == old(self).num_successes@,
                final(self).max_instances == old(self).max_instances,
                final(self).retries_left == old(self).retries_left,
        {
            if self.num_unfinished_parents == 0 {
                self.record_step();
                return Err(TaskStateMachineError::GraphCorrupted);
            }
            self.num_unfinished_parents -= 1;
            if self.num_unfinished_parents != 0 {
                self.record_step();
                return Ok(());
            }
            if is_terminal(&self.state) {
                self.record_step();
                return Err(TaskStateMachineError::GraphCorrupted);
            }
            self.state = TaskState::Ready;
            self.record_step();
            Ok(())
        }
    }

    /// A scenario check: a task with no parents goes `Ready → Running → Succeeded`, after which
    /// no registration is accepted, a replay of the report is rejected as an unknown instance,
    /// and no later history entry ever leaves `Succeeded`.
    fn witness_success_then_terminal_rejects_everything() {
        let mut task = TaskStateMachine::create(0, 1, 0);
        assert(task.state == TaskState::Ready);
        let registration = task.register_task_instance(7);
        assert(registration matches Ok(_));
        assert(task.state == TaskState::Running);
        let success = task.succeed_task_instance(7);
        assert(success matches Ok(_));
        assert(task.state == TaskState::Succeeded);
        assert(task.num_successes@ == 1);
        let replay = task.succeed_task_instance(7);
        assert(replay
            == Err::<(), TaskStateMachineError>(TaskStateMachineError::InvalidTaskInstanceId));
        let registration = task.register_task_instance(8);
        assert(registration
            == Err::<(), TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal));
        let failure = task.fail_task_instance(8, 0);
        assert(failure
            == Err::<TaskState, TaskStateMachineError>(
                TaskStateMachineError::InvalidTaskInstanceId,
            ));
        task.cancel_non_terminal();
        assert(task.state == TaskState::Succeeded);
        assert(task.num_successes@ == 1);
        proof {
            assert(c6_is_path(task.history@));
            assert(task.history@.last() == TaskState::Succeeded);
            proof_terminal_state_is_final(task.history@, task.history@.len() - 1);
            assert(forall|later: int|
                task.history@.len() - 1 <= later < task.history@.len()
                    && 0 <= later ==> task.history@[later] == TaskState::Succeeded);
            proof_at_most_one_success_transition(task.history@);
        }
    }

    /// A scenario check: a failure with a retry left goes `Running → Ready`; the retried
    /// instance's failure, with no retry left, terminates the task as `Failed`, and the
    /// terminal state is final.
    fn witness_failure_retry_then_terminated() {
        let mut task = TaskStateMachine::create(0, 1, 1);
        assert(task.retries_left == 1);
        let registration = task.register_task_instance(1);
        assert(registration matches Ok(_));
        assert(task.retries_left == 1);
        assert(task.state == TaskState::Running);
        let failure = task.fail_task_instance(1, 100);
        proof {
            broadcast use vstd::set::axiom_set_empty_len::<u64>;
            vstd::set::axiom_set_insert_same(vstd::set::Set::<u64>::empty(), 1);
            lemma_set_insert_remove_absent(vstd::set::Set::empty(), 1);
        }
        assert(failure == Ok::<TaskState, TaskStateMachineError>(TaskState::Ready));
        assert(task.state == TaskState::Ready);
        assert(task.retries_left == 0);
        let registration = task.register_task_instance(2);
        assert(registration matches Ok(_));
        assert(task.retries_left == 0);
        assert(task.state == TaskState::Running);
        let failure = task.fail_task_instance(2, 200);
        proof {
            vstd::set::axiom_set_insert_same(vstd::set::Set::<u64>::empty(), 2);
            lemma_set_insert_remove_absent(vstd::set::Set::empty(), 2);
        }
        assert(failure == Ok::<TaskState, TaskStateMachineError>(TaskState::Failed(200)));
        assert(task.state == TaskState::Failed(200));
        assert(task.num_successes@ == 0);
        proof {
            assert(c6_is_path(task.history@));
            assert(task.history@.last() == TaskState::Failed(200));
            proof_terminal_state_is_final(task.history@, task.history@.len() - 1);
        }
    }

    /// A scenario check: a straggler instance of a succeeded task — a second live instance
    /// whose report arrives after the task terminated — has its report rejected, and the
    /// rejection removes it from the pool.
    fn witness_straggler_of_succeeded_task_rejected() {
        let mut task = TaskStateMachine::create(0, 2, 0);
        let registration = task.register_task_instance(1);
        assert(registration matches Ok(_));
        let registration = task.register_task_instance(2);
        proof {
            broadcast use vstd::set::axiom_set_empty_finite::<u64>;
            broadcast use vstd::set::axiom_set_empty_len::<u64>;
            vstd::set::axiom_set_insert_same(vstd::set::Set::<u64>::empty(), 1);
            vstd::set::axiom_set_insert_len(vstd::set::Set::<u64>::empty(), 1);
        }
        assert(registration matches Ok(_));
        let success = task.succeed_task_instance(1);
        assert(success matches Ok(_));
        assert(task.state == TaskState::Succeeded);
        assert(task.num_successes@ == 1);
        let straggler = task.succeed_task_instance(2);
        assert(straggler
            == Err::<(), TaskStateMachineError>(TaskStateMachineError::AlreadyTerminal));
        assert(!task.live@.contains(2));
        assert(task.num_successes@ == 1);
    }

    /// A scenario check: a task with two parents stays `Pending` after the first parent
    /// succeeds and becomes `Ready` after the second (the `Pending → Ready` move), and a
    /// parent-success notification on a task with no unfinished parents is the corrupt-graph
    /// rejection.
    fn witness_parent_completion_flips_pending_to_ready() {
        let mut task = TaskStateMachine::create(2, 1, 0);
        assert(task.state == TaskState::Pending);
        let registration = task.register_task_instance(1);
        assert(registration == Err::<(), TaskStateMachineError>(TaskStateMachineError::NotReady));
        assert(task.num_unfinished_parents == 2);
        assert(!st_is_terminal(task.state));
        let notification = task.notify_parent_success();
        assert(notification matches Ok(_));
        assert(task.state == TaskState::Pending);
        assert(task.num_unfinished_parents == 1);
        let notification = task.notify_parent_success();
        assert(notification matches Ok(_));
        assert(task.state == TaskState::Ready);
        assert(task.num_unfinished_parents == 0);
        let registration = task.register_task_instance(1);
        assert(registration matches Ok(_));
        task.cancel_non_terminal();
        assert(task.state == TaskState::Cancelled);
        assert(task.num_unfinished_parents == 0);
        let notification = task.notify_parent_success();
        assert(notification
            == Err::<(), TaskStateMachineError>(TaskStateMachineError::GraphCorrupted));
        assert(task.state == TaskState::Cancelled);
    }

    /// A scenario check: the instance pool's removal of the only live instance takes a
    /// `Running` task back to `Ready`, the same re-enqueue move as a retry.
    fn witness_force_remove_re_enqueues() {
        let mut task = TaskStateMachine::create(0, 1, 0);
        let registration = task.register_task_instance(1);
        assert(registration matches Ok(_));
        let removed = task.force_remove_task_instance(1);
        assert(removed);
        assert(task.state == TaskState::Ready);
        let registration = task.register_task_instance(2);
        assert(registration matches Ok(_));
        let success = task.succeed_task_instance(2);
        assert(success matches Ok(_));
        assert(task.num_successes@ == 1);
    }

    }

fn main() {}
}
