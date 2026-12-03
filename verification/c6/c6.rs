//! C6 for arbitrary finite sequences of operations on one task, excluding reset.

use vstd::prelude::*;

mod model;
use model::*;

verus! {

/// # Returns
/// Whether the unfinished-parent count can reach zero only from `Pending` or a terminal phase.
spec fn well_formed(t: Task) -> bool {
    !terminal(t.phase) ==> ((t.parents > 0) == (t.phase == Phase::Pending))
}

/// # Returns
/// Whether the operation explains the change of phase, including removal by the instance pool.
spec fn legal_edge(t: Task, op: Op, next: Phase) -> bool {
    t.phase == next || match next {
        Phase::Pending => false,
        Phase::Ready => match op {
            Op::ParentDone => t.phase == Phase::Pending && t.parents == 1,
            Op::Fail(id) => t.phase == Phase::Running && t.retries > 0
                && t.live.contains(id) && t.live.remove(id).len() == 0,
            Op::Remove(id) => t.phase == Phase::Running && t.live.contains(id)
                && t.live.remove(id).len() == 0,
            _ => false,
        },
        Phase::Running => t.phase == Phase::Ready && op is Register,
        Phase::Succeeded => t.phase == Phase::Running && op is Succeed,
        Phase::Failed => t.phase == Phase::Running && op is Fail && t.retries == 0,
        Phase::Cancelled => !terminal(t.phase) && op is Cancel,
    }
}

/// Checks C6 at every operation, including errors that consume a known instance.
proof fn c6_step(t: Task, op: Op)
    requires well_formed(t),
    ensures
        well_formed(step(t, op).0),
        legal_edge(t, op, step(t, op).0.phase),
        terminal(t.phase) ==> step(t, op).0.phase == t.phase,
        terminal(t.phase) && op is Register ==> step(t, op) == (t, Reply::Terminal),
        match op {
            Op::Admit(id) | Op::Succeed(id) | Op::Fail(id) => {
                &&& !t.live.contains(id) ==> step(t, op) == (t, Reply::Unknown)
                &&& t.live.contains(id) && terminal(t.phase) ==> {
                    &&& step(t, op).1 == Reply::Terminal
                    &&& step(t, op).0.live == t.live.remove(id)
                }
                &&& step(t, op).1 == Reply::Ok <==> t.live.contains(id) && t.phase == Phase::Running
            },
            _ => true,
        },
        (op is Succeed && step(t, op).1 == Reply::Ok) <==>
            (t.phase != Phase::Succeeded && step(t, op).0.phase == Phase::Succeeded),
{
    match op {
        Op::Register(_) => {}, Op::Admit(_) => {}, Op::Succeed(_) => {}, Op::Fail(_) => {},
        Op::Remove(_) => {}, Op::Cancel => {}, Op::ParentDone => {},
    }
}

/// # Returns
/// The final task and the number of successful completion operations in its history.
spec fn run(t: Task, ops: Seq<Op>) -> (Task, nat)
    decreases ops.len(),
{
    if ops.len() == 0 { (t, 0) }
    else {
        let (before, n) = run(t, ops.drop_last());
        let (after, reply) = step(before, ops.last());
        (after, n + if ops.last() is Succeed && reply == Reply::Ok { 1nat } else { 0nat })
    }
}

/// A success contributes one to the count exactly once, regardless of instance IDs or operation order.
proof fn c6_history(parents: nat, limit: nat, retries: nat, ops: Seq<Op>)
    ensures ({
        let (t, successes) = run(initial(parents, limit, retries), ops);
        well_formed(t) && successes == (if t.phase == Phase::Succeeded { 1nat } else { 0nat })
    }),
    decreases ops.len(),
{
    if ops.len() != 0 {
        c6_history(parents, limit, retries, ops.drop_last());
        let (before, _) = run(initial(parents, limit, retries), ops.drop_last());
        c6_step(before, ops.last());
    }
}

/// With no retries configured, removing the only instance still makes the task ready again.
proof fn removal_without_retry(id: u64)
    ensures ({
        let (running, registered) = step(initial(0, 1, 0), Op::Register(id));
        let (ready, removed) = step(running, Op::Remove(id));
        registered == Reply::Ok && running.phase == Phase::Running && removed == Reply::Ok
            && ready.phase == Phase::Ready && ready.retries == 0
    }),
{
    assert(Set::<u64>::empty().insert(id).remove(id) =~= Set::<u64>::empty());
}

/// A repeated report from the winner and a late report from a different live instance both lose.
proof fn duplicate_and_straggler(winner: u64, other: u64)
    requires winner != other,
    ensures ({
        let first = step(initial(0, 2, 0), Op::Register(winner)).0;
        let both = step(first, Op::Register(other)).0;
        let (done, accepted) = step(both, Op::Succeed(winner));
        accepted == Reply::Ok && done.phase == Phase::Succeeded
            && step(done, Op::Succeed(winner)) == (done, Reply::Unknown)
            && step(done, Op::Succeed(other)).1 == Reply::Terminal
            && step(done, Op::Fail(other)).1 == Reply::Terminal
    }),
{}

/// Cancellation does not require a task ever to have run.
proof fn cancel_before_dispatch()
    ensures
        step(initial(1, 1, 0), Op::Cancel).0.phase == Phase::Cancelled,
        step(initial(0, 1, 0), Op::Cancel).0.phase == Phase::Cancelled,
{}

} // verus!
