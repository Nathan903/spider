use vstd::prelude::*;

verus! {

// A sequential, per-TCB abstraction of TaskControlBlockBase and the state-changing
// parts of SharedTaskControlBlock. The fields are ghost state: this is a proof model,
// not a replacement implementation.
pub enum TaskState {
    Pending,
    Ready,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

pub struct Model {
    pub ghost state: TaskState,
    pub ghost live_instances: Set<int>,
    pub ghost retries_left: nat,
    pub ghost unfinished_parents: nat,
    // Proof-only history counter. It counts successful state transitions, not reports.
    pub ghost successes: nat,
}

pub open spec fn terminal(s: TaskState) -> bool {
    s == TaskState::Succeeded || s == TaskState::Failed || s == TaskState::Cancelled
}

pub open spec fn registerable(s: TaskState) -> bool {
    s == TaskState::Ready || s == TaskState::Running
}

// Reachable-state invariant. `successes` is ghost instrumentation used to express
// “one success per task” precisely.
pub open spec fn c6_invariant(m: Model) -> bool {
    &&& m.successes <= 1
    &&& (m.successes == 1 ==> m.state == TaskState::Succeeded)
    &&& (m.state == TaskState::Succeeded ==> m.successes == 1)
}

pub open spec fn initial(num_parents: nat, retries: nat) -> Model {
    Model {
        state: if num_parents == 0 { TaskState::Ready } else { TaskState::Pending },
        live_instances: Set::<int>::empty(),
        retries_left: retries,
        unfinished_parents: num_parents,
        successes: 0,
    }
}

// State edges implemented by the TCB, including state-preserving bookkeeping calls.
// Cancellation is allowed from all three nonterminal states, as in cancel_non_terminal.
pub open spec fn implementation_edge(from: TaskState, to: TaskState) -> bool {
    ||| from == to
    ||| from == TaskState::Pending && to == TaskState::Ready
    ||| from == TaskState::Pending && to == TaskState::Cancelled
    ||| from == TaskState::Ready && to == TaskState::Running
    ||| from == TaskState::Ready && to == TaskState::Cancelled
    ||| from == TaskState::Running && to == TaskState::Running
    ||| from == TaskState::Running && to == TaskState::Ready
    ||| from == TaskState::Running && to == TaskState::Succeeded
    ||| from == TaskState::Running && to == TaskState::Failed
    ||| from == TaskState::Running && to == TaskState::Cancelled
}

// Strict reading of the transition chain in the C6 table (with self-loops omitted).
// It does not list cancellation from Pending or Ready.
pub open spec fn c6_table_edge(from: TaskState, to: TaskState) -> bool {
    ||| from == TaskState::Pending && to == TaskState::Ready
    ||| from == TaskState::Ready && to == TaskState::Running
    ||| from == TaskState::Running && to == TaskState::Ready
    ||| from == TaskState::Running && to == TaskState::Succeeded
    ||| from == TaskState::Running && to == TaskState::Failed
    ||| from == TaskState::Running && to == TaskState::Cancelled
}

// register_task_instance / ensure_registrable / add_task_instance.
pub open spec fn register(m: Model, id: int, has_capacity: bool) -> (Model, bool) {
    if terminal(m.state) || !registerable(m.state) || !has_capacity {
        (m, false)
    } else {
        (Model {
            state: TaskState::Running,
            live_instances: m.live_instances.insert(id),
            ..m
        }, true)
    }
}

// admit_success: a bad output count is checked before this operation; when a known
// instance reports after the task became terminal, it is removed but the report fails.
pub open spec fn admit_success(m: Model, id: int, outputs_match: bool) -> (Model, bool) {
    if !outputs_match {
        (m, false)
    } else if !m.live_instances.contains(id) {
        (m, false)
    } else if terminal(m.state) {
        (Model { live_instances: m.live_instances.remove(id), ..m }, false)
    } else if m.state != TaskState::Running {
        (m, false)
    } else {
        (m, true)
    }
}

// succeed_task_instance: output-count validation happens before the base method;
// the base method removes a known instance before checking terminal/running state.
pub open spec fn succeed(m: Model, id: int, outputs_match: bool) -> (Model, bool) {
    if !outputs_match {
        (m, false)
    } else if !m.live_instances.contains(id) {
        (m, false)
    } else {
        let without_id = Model { live_instances: m.live_instances.remove(id), ..m };
        if terminal(m.state) {
            (without_id, false)
        } else if m.state != TaskState::Running {
            (without_id, false)
        } else {
            (Model {
                state: TaskState::Succeeded,
                successes: m.successes + 1,
                ..without_id
            }, true)
        }
    }
}

// fail_task_instance: retry() decides between retry and Failed; a retry with any
// other live instance leaves the task Running, otherwise it makes it Ready.
pub open spec fn fail(m: Model, id: int) -> (Model, bool) {
    if !m.live_instances.contains(id) {
        (m, false)
    } else {
        let without_id = Model { live_instances: m.live_instances.remove(id), ..m };
        if terminal(m.state) {
            (without_id, false)
        } else if m.state != TaskState::Running {
            (without_id, false)
        } else if m.retries_left > 0 {
            (Model {
                state: if without_id.live_instances.is_empty() {
                    TaskState::Ready
                } else {
                    TaskState::Running
                },
                retries_left: (m.retries_left - 1) as nat,
                ..without_id
            }, true)
        } else {
            (Model { state: TaskState::Failed, ..without_id }, true)
        }
    }
}

// force_remove_task_instance, used by timeout/dead-EM cleanup.
pub open spec fn force_remove(m: Model, id: int) -> (Model, bool) {
    let existed = m.live_instances.contains(id);
    let without_id = Model { live_instances: m.live_instances.remove(id), ..m };
    if existed && m.state == TaskState::Running && without_id.live_instances.is_empty() {
        (Model { state: TaskState::Ready, ..without_id }, true)
    } else {
        (without_id, existed)
    }
}

// cancel_non_terminal.
pub open spec fn cancel(m: Model) -> Model {
    if terminal(m.state) {
        m
    } else {
        Model { state: TaskState::Cancelled, ..m }
    }
}

// The child-side state change made when one parent succeeds. The model keeps the
// parent counter so that the last parent is the only one that makes a Pending task Ready.
pub open spec fn parent_succeeded(m: Model) -> Model {
    if m.unfinished_parents == 0 {
        m
    } else if m.unfinished_parents == 1 {
        let after_decrement = Model { unfinished_parents: 0, ..m };
        if terminal(m.state) {
            after_decrement
        } else {
            Model { state: TaskState::Ready, ..after_decrement }
        }
    } else {
        Model { unfinished_parents: (m.unfinished_parents - 1) as nat, ..m }
    }
}

pub proof fn initial_satisfies_c6(num_parents: nat, retries: nat)
    ensures c6_invariant(initial(num_parents, retries))
{
}

pub proof fn register_preserves_c6(m: Model, id: int, has_capacity: bool)
    requires c6_invariant(m)
    ensures
        c6_invariant(register(m, id, has_capacity).0),
        implementation_edge(m.state, register(m, id, has_capacity).0.state),
        terminal(m.state) ==> !register(m, id, has_capacity).1,
        terminal(m.state) ==> register(m, id, has_capacity).0.state == m.state,
{
}

pub proof fn admit_success_preserves_c6(m: Model, id: int, outputs_match: bool)
    requires c6_invariant(m)
    ensures
        c6_invariant(admit_success(m, id, outputs_match).0),
        implementation_edge(m.state, admit_success(m, id, outputs_match).0.state),
        !m.live_instances.contains(id) ==> !admit_success(m, id, outputs_match).1,
        !m.live_instances.contains(id) ==> admit_success(m, id, outputs_match).0.state == m.state,
{
}

pub proof fn succeed_preserves_c6(m: Model, id: int, outputs_match: bool)
    requires c6_invariant(m)
    ensures
        c6_invariant(succeed(m, id, outputs_match).0),
        implementation_edge(m.state, succeed(m, id, outputs_match).0.state),
        !m.live_instances.contains(id) ==> !succeed(m, id, outputs_match).1,
        !m.live_instances.contains(id) ==> succeed(m, id, outputs_match).0.state == m.state,
        succeed(m, id, outputs_match).1 ==> succeed(m, id, outputs_match).0.state == TaskState::Succeeded,
{
}

pub proof fn fail_preserves_c6(m: Model, id: int)
    requires c6_invariant(m)
    ensures
        c6_invariant(fail(m, id).0),
        implementation_edge(m.state, fail(m, id).0.state),
        !m.live_instances.contains(id) ==> !fail(m, id).1,
        !m.live_instances.contains(id) ==> fail(m, id).0.state == m.state,
{
}

pub proof fn force_remove_preserves_c6(m: Model, id: int)
    requires c6_invariant(m)
    ensures
        c6_invariant(force_remove(m, id).0),
        implementation_edge(m.state, force_remove(m, id).0.state),
{
}

pub proof fn cancel_preserves_c6(m: Model)
    requires c6_invariant(m)
    ensures
        c6_invariant(cancel(m)),
        implementation_edge(m.state, cancel(m).state),
        terminal(m.state) ==> cancel(m).state == m.state,
{
}

pub proof fn parent_success_preserves_c6(m: Model)
    requires c6_invariant(m)
    ensures
        c6_invariant(parent_succeeded(m)),
        implementation_edge(m.state, parent_succeeded(m).state),
{
}

// Once one report succeeds, every later report is rejected because Succeeded is
// terminal. A late known instance may be removed as cleanup, but the state and
// success count cannot change.
pub proof fn succeeded_task_rejects_later_work(m: Model, id: int, has_capacity: bool, outputs_match: bool)
    requires
        c6_invariant(m),
        m.state == TaskState::Succeeded,
    ensures
        !register(m, id, has_capacity).1,
        register(m, id, has_capacity).0.state == TaskState::Succeeded,
        !admit_success(m, id, outputs_match).1,
        admit_success(m, id, outputs_match).0.state == TaskState::Succeeded,
        !succeed(m, id, outputs_match).1,
        succeed(m, id, outputs_match).0.state == TaskState::Succeeded,
        !fail(m, id).1,
        fail(m, id).0.state == TaskState::Succeeded,
        succeed(m, id, outputs_match).0.successes == m.successes,
{
}

// Executable-to-spec correspondence is not checked here. This counterexample is
// to the literal edge list in the C6 table: a task with a parent starts Pending,
// and cancellation changes it directly to Cancelled.
pub proof fn pending_cancellation_is_not_in_literal_c6()
    ensures
        initial(1, 0).state == TaskState::Pending,
        cancel(initial(1, 0)).state == TaskState::Cancelled,
        !c6_table_edge(initial(1, 0).state, cancel(initial(1, 0)).state),
        implementation_edge(initial(1, 0).state, cancel(initial(1, 0)).state),
{
}

} // verus!

fn main() { }
