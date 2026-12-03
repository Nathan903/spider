//! Success-report protocol for a fixed regular-task graph.
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::set_lib::{lemma_len_subset, lemma_set_disjoint_lens, lemma_set_subset_finite};

#[cfg(verus_only)]
use crate::decremented;

verus! {

pub type Task = usize;
pub type Reporter = nat;

// One running job's regular graph. Commit and cleanup have separate handlers.
pub struct Job {
    // For an edge A -> B, A's reporter visits B in children[A], and A
    // contributes one to B's initial count because A belongs to predecessors[B].
    // Child order matters because a report can pause partway through this list.
    pub children: Map<Task, Seq<Task>>,
    pub predecessors: Map<Task, Set<Task>>,
}

impl Job {
    pub open spec fn tasks(self) -> Set<Task> { self.children.dom() }

    // These are assumptions about the input graph. For example, visiting B
    // twice in A's child list would debit B twice for its one predecessor A.
    // `&&&` joins requirements. `forall` means every value satisfying the
    // premise, and `#[trigger]` helps the solver decide when to use that fact.
    pub open spec fn well_formed(self) -> bool {
        &&& self.tasks().finite()
        &&& self.tasks().len() <= usize::MAX
        &&& self.predecessors.dom() == self.tasks()
        &&& forall|c| self.tasks().contains(c) ==>
            (#[trigger] self.predecessors[c]).subset_of(self.tasks())
        &&& forall|p| self.tasks().contains(p) ==> #[trigger] self.children[p].no_duplicates()
        &&& forall|p, c| self.tasks().contains(p) ==>
            (#[trigger] self.children[p].contains(c) <==>
                self.tasks().contains(c) && self.predecessors[c].contains(p))
    }
}

// The cursor is proof bookkeeping for how far one task's reporter has run.
// In this two-task job A -> B, each row follows A's call one step further.
//
//   Event                          A's cursor    job_left    parents_left[B]
//   Neither task has succeeded         -1            2              1
//   A records success                   0            2              1
//   A's reporter updates B              1            2              0
//   A's reporter updates the job        2            1              0
//
// In general, cursors from 0 through len count child decrements already
// applied. At len the job decrement is still owed. At len+1 it is complete.
pub struct Call {
    pub cursor: int,
    pub reporter: Reporter,
    pub stopped: bool,
}

pub struct State {
    pub succeeded: Set<Task>,
    pub calls: Map<Task, Call>,
    pub job_left: int,
    pub parents_left: Map<Task, int>,
    // Log a reporter ID once per decrement that observes zero. A sequence
    // would expose a second observation even if it came from the same ID.
    pub zero_observers: Seq<Reporter>,
}

pub open spec fn initial(g: Job) -> State {
    State {
        succeeded: Set::empty(),
        calls: g.tasks().mk_map(|_task| Call { cursor: -1, reporter: 0, stopped: false }),
        job_left: g.tasks().len() as int,
        parents_left: g.tasks().mk_map(|c| g.predecessors[c].len() as int),
        zero_observers: Seq::empty(),
    }
}

// Which tasks still contribute one to the stored job counter? This includes
// both tasks awaiting success and successful tasks whose job decrement is owed.
pub open spec fn uncharged(g: Job, s: State) -> Set<Task> {
    g.tasks().filter(|p| s.calls[p].cursor <= g.children[p].len())
}

// A child at index i has been visited once its parent's cursor passes i.
// Equality matters here. At cursor 0 the first child still awaits its update.
pub open spec fn unnotified(g: Job, s: State, child: Task) -> Set<Task> {
    g.predecessors[child].filter(|p| s.calls[p].cursor <= g.children[p].index_of(child))
}

// Drained means every accepted success has finished its counter updates. Even
// a newly initialized job is drained. An abandoned report with work owed
// keeps the job from being drained even after its handler has stopped running.
pub open spec fn drained(g: Job, s: State) -> bool {
    forall|p| g.tasks().contains(p) ==>
        (#[trigger] s.calls[p].cursor < 0 || s.calls[p].cursor > g.children[p].len())
}

// This is the invariant we maintain across every step. The first clauses keep
// the task IDs, success flags and cursors consistent. The last three connect
// that bookkeeping to the two stored counts and the history of zero observations.
pub open spec fn accounting(g: Job, s: State) -> bool {
    &&& s.calls.dom() == g.tasks()
    &&& s.parents_left.dom() == g.tasks()
    &&& s.succeeded.subset_of(g.tasks())
    &&& forall|p| g.tasks().contains(p) ==>
        -1 <= #[trigger] s.calls[p].cursor <= g.children[p].len() + 1
    &&& forall|p| g.tasks().contains(p) ==>
        (s.succeeded.contains(p) <==> #[trigger] s.calls[p].cursor >= 0)
    &&& s.job_left == uncharged(g, s).len()
    &&& forall|c| g.tasks().contains(c) ==>
        #[trigger] s.parents_left[c] == unnotified(g, s, c).len()
    &&& s.zero_observers.len() == (if g.tasks().len() > 0 && s.job_left == 0 { 1int } else { 0int })
}

// A trace can schedule an attempt for any task or let an earlier report take
// one more step. The bool summarizes the handler's other eligibility checks,
// such as whether the reported instance exists.
pub enum Event {
    Attempt(Task, Reporter, bool),
    Resume(Task, Reporter),
    Abandon(Task, Reporter),
    Idle,
}

// dispatch decides what an event actually does to the counters and task state.
// A second attempt on a successful task, for instance, produces Idle.
pub enum Effect {
    Flip(Task, Reporter),
    Child(Task, Task),
    Job(Task),
    Stop(Task),
    Idle,
}

// Project execution at the handler's three mutation sites. A rejected attempt,
// an await or a stop performs no accounting. Dropping a partial report can
// leave its cursor parked indefinitely. Finishing the updates is a condition.
pub open spec fn dispatch(g: Job, s: State, event: Event) -> Effect {
    match event {
        Event::Attempt(t, r, eligible) =>
            if g.tasks().contains(t) { if !s.succeeded.contains(t) && eligible { Effect::Flip(t, r) } else { Effect::Idle } }
            else { Effect::Idle },
        Event::Resume(t, r) => {
            if g.tasks().contains(t) && s.calls[t].reporter == r && !s.calls[t].stopped {
                let i = s.calls[t].cursor;
                if crate::children::has_next(i, g.children[t].len()) { Effect::Child(t, g.children[t][i]) }
                else if i == g.children[t].len() { Effect::Job(t) }
                else { Effect::Idle }
            } else { Effect::Idle }
        },
        Event::Abandon(t, r) => {
            if g.tasks().contains(t) && s.calls[t].reporter == r
                && 0 <= s.calls[t].cursor <= g.children[t].len() {
                Effect::Stop(t)
            } else { Effect::Idle }
        },
        Event::Idle => Effect::Idle,
    }
}

pub open spec fn advance(s: State, t: Task) -> Map<Task, Call> {
    s.calls.insert(t, Call { cursor: s.calls[t].cursor + 1, ..s.calls[t] })
}

pub open spec fn step(g: Job, s: State, event: Event) -> State {
    match dispatch(g, s, event) {
        Effect::Idle => s,
        Effect::Stop(t) => State {
            calls: s.calls.insert(t, Call { stopped: true, ..s.calls[t] }), ..s
        },
        Effect::Flip(t, reporter) => State {
            succeeded: s.succeeded.insert(t),
            calls: s.calls.insert(t, Call { cursor: 0, reporter, stopped: false }),
            ..s
        },
        Effect::Child(t, child) => State {
            calls: advance(s, t),
            parents_left: s.parents_left.insert(child, decremented(s.parents_left[child])),
            ..s
        },
        Effect::Job(t) => State {
            calls: advance(s, t),
            job_left: decremented(s.job_left),
            zero_observers: if decremented(s.job_left) == 0 {
                s.zero_observers.push(s.calls[t].reporter)
            } else { s.zero_observers },
            ..s
        },
    }
}

// Connect the child's view ("p is my predecessor") to the parent's loop
// ("c occurs at exactly this index"). This lets a single cursor tell us
// whether p has already applied its decrement to this particular child.
proof fn edge_position(g: Job, p: Task, c: Task)
    requires g.well_formed(), g.tasks().contains(c), g.predecessors[c].contains(p),
    ensures ({
        let children = g.children[p];
        let i = children.index_of(c);
        &&& g.tasks().contains(p)
        &&& 0 <= i < children.len()
        &&& children[i] == c
        &&& forall|j: int| 0 <= j < children.len() ==> (#[trigger] children[j] == c <==> j == i)
    }),
{
    assert(g.predecessors[c].subset_of(g.tasks()));
    assert(g.tasks().contains(p));
    let children = g.children[p];
    assert(children.contains(c));
    assert(children[children.index_of(c)] == c);
    assert(children.no_duplicates());
}

// Base case. Initially every task awaits its job decrement, and each child
// awaits every predecessor. For sets, `=~=` means both sides have the same members.
proof fn initial_accounting(g: Job)
    requires g.well_formed(),
    ensures accounting(g, initial(g)),
{
    let s = initial(g);
    assert(uncharged(g, s) =~= g.tasks());
    assert forall|c| g.tasks().contains(c) implies
        #[trigger] s.parents_left[c] == unnotified(g, s, c).len() by {
        assert forall|p| g.predecessors[c].contains(p) implies unnotified(g, s, c).contains(p) by {
            edge_position(g, p, c);
        }
        assert(unnotified(g, s, c) =~= g.predecessors[c]);
    }
}

// Every decrement is licensed by one distinct element of a finite set. This
// bounds the previous value and excludes both checked and wrapping underflow.
proof fn debit(g: Job, pending: Set<Task>, p: Task)
    requires g.well_formed(), pending.subset_of(g.tasks()), pending.contains(p),
    ensures 0 < pending.len() <= usize::MAX, pending.remove(p).len() + 1 == pending.len(),
{
    lemma_set_subset_finite(g.tasks(), pending);
    lemma_len_subset(pending, g.tasks());
    vstd::set::axiom_set_remove_len(pending, p);
}

// Induction step. Assume the current counters match the sets in accounting.
// Show that one event changes each counter by exactly as much as its set
// changes. The extra postconditions justify machine-word subtraction and
// identify the reporter whose atomic decrement changes the job count to zero.
proof fn step_accounting(g: Job, s: State, e: Event)
    requires g.well_formed(), accounting(g, s),
    ensures accounting(g, step(g, s, e)),
        match dispatch(g, s, e) {
            Effect::Child(p, c) => {
                let n = step(g, s, e);
                &&& 0 < s.parents_left[c] <= usize::MAX
                &&& crate::applied(unnotified(g, s, c), p, unnotified(g, n, c), n.parents_left[c])
            },
            Effect::Job(p) => {
                let n = step(g, s, e);
                &&& crate::applied(uncharged(g, s), p, uncharged(g, n), n.job_left)
                &&& 0 < s.job_left <= usize::MAX
                &&& decremented(s.job_left) == n.job_left
                &&& (decremented(s.job_left) == 0 <==> s.job_left == 1)
                &&& n.zero_observers == (if s.job_left == 1 {
                    s.zero_observers.push(s.calls[p].reporter)
                } else { s.zero_observers })
            },
            _ => true,
        },
{
    let n = step(g, s, e);
    match dispatch(g, s, e) {
        Effect::Idle => {},
        Effect::Stop(_) => {
            // Abandoning a call freezes its cursor. Its outstanding decrements
            // still contribute to the same job and child counters.
            assert(uncharged(g, n) =~= uncharged(g, s));
            assert forall|c| g.tasks().contains(c) implies
                #[trigger] n.parents_left[c] == unnotified(g, n, c).len() by {
                assert(unnotified(g, n, c) =~= unnotified(g, s, c));
            }
        },
        Effect::Flip(p, _) => {
            // A success moves p from "awaiting success" to "owes a decrement".
            // It still contributes one to the job and to each of its children.
            assert(s.calls[p].cursor == -1);
            assert(n.calls.dom() =~= g.tasks());
            assert(uncharged(g, n) =~= uncharged(g, s));
            assert forall|c| g.tasks().contains(c) implies
                #[trigger] n.parents_left[c] == unnotified(g, n, c).len() by {
                if g.predecessors[c].contains(p) { edge_position(g, p, c); }
                assert(unnotified(g, n, c) =~= unnotified(g, s, c));
            }
        },
        Effect::Child(p, child) => {
            // Only this child's set loses p. Since p was a member, debit proves
            // that its removal explains a decrease of one from a positive count.
            assert(g.children[p].contains(child));
            edge_position(g, p, child);
            let pending = unnotified(g, s, child);
            assert(pending.contains(p));
            assert(g.predecessors[child].subset_of(g.tasks()));
            debit(g, pending, p);
            assert(unnotified(g, n, child) =~= pending.remove(p));
            assert(crate::applied(pending, p, unnotified(g, n, child), n.parents_left[child]));
            assert(uncharged(g, n) =~= uncharged(g, s));
            assert forall|c| g.tasks().contains(c) implies
                #[trigger] n.parents_left[c] == unnotified(g, n, c).len() by {
                if g.predecessors[c].contains(p) { edge_position(g, p, c); }
                if c == child {
                    assert(unnotified(g, n, c) =~= pending.remove(p));
                } else {
                    assert(unnotified(g, n, c) =~= unnotified(g, s, c));
                }
            }
        },
        Effect::Job(p) => {
            // All of p's children have been visited. Taking p out of the job's
            // set explains the final decrement for this task. If p was the last
            // member, the old count was one and this reporter observes zero.
            let pending = uncharged(g, s);
            assert(pending.contains(p));
            debit(g, pending, p);
            assert(uncharged(g, n) =~= pending.remove(p));
            assert forall|c| g.tasks().contains(c) implies
                #[trigger] n.parents_left[c] == unnotified(g, n, c).len() by {
                if g.predecessors[c].contains(p) { edge_position(g, p, c); }
                assert(unnotified(g, n, c) =~= unnotified(g, s, c));
            }
        },
    }
    assert(n.calls.dom() =~= g.tasks());
    assert(n.parents_left.dom() =~= g.tasks());
    assert(n.succeeded.subset_of(g.tasks()));
    assert forall|t| g.tasks().contains(t) implies
        -1 <= #[trigger] n.calls[t].cursor <= g.children[t].len() + 1 by {
        assert(-1 <= s.calls[t].cursor <= g.children[t].len() + 1);
    }
    assert forall|t| g.tasks().contains(t) implies
        (n.succeeded.contains(t) <==> #[trigger] n.calls[t].cursor >= 0) by {
        assert(s.succeeded.contains(t) <==> s.calls[t].cursor >= 0);
    }
}

/// Forward simulation at a counter mutation. Supply the concrete before/after
/// sets from ParentCounter::finish or CompletionToken::complete. Agreement
/// before the operation implies agreement on the affected set and value after it.
pub proof fn debit_refines_protocol(
    g: Job, s: State, e: Event, task: usize, before: Set<usize>, after: Set<usize>, value: usize,
)
    requires
        g.well_formed(), accounting(g, s), crate::applied(before, task, after, value as int),
        match dispatch(g, s, e) {
            Effect::Child(p, c) => task == p && before == unnotified(g, s, c),
            Effect::Job(p) => task == p && before == uncharged(g, s),
            _ => false,
        },
    ensures ({
        let n = step(g, s, e);
        match dispatch(g, s, e) {
            Effect::Child(_, c) => after == unnotified(g, n, c) && value == n.parents_left[c],
            Effect::Job(_) => after == uncharged(g, n) && value == n.job_left,
            _ => false,
        }
    }),
{
    step_accounting(g, s, e);
}

pub open spec fn run(g: Job, trace: Seq<Event>) -> State
    decreases trace.len(),
{
    if trace.len() == 0 { initial(g) }
    else { step(g, run(g, trace.drop_last()), trace.last()) }
}

// Induct on the length of an arbitrary finite trace. drop_last() supplies the
// shorter trace and step_accounting covers the last event, whoever issued it.
// This is how a proof about one action covers reporters taking turns.
proof fn every_interleaving(g: Job, trace: Seq<Event>)
    requires g.well_formed(),
    ensures accounting(g, run(g, trace)),
    decreases trace.len(),
{
    if trace.len() == 0 { initial_accounting(g); }
    else {
        every_interleaving(g, trace.drop_last());
        step_accounting(g, run(g, trace.drop_last()), trace.last());
    }
}

// Each stored count partitions into tasks yet to succeed and successes whose
// corresponding decrement has not run. The latter may include an abandoned call.
proof fn split_pending(group: Set<Task>, pending: Set<Task>, succeeded: Set<Task>)
    requires group.finite(), pending.subset_of(group), group.difference(succeeded).subset_of(pending),
    ensures pending.len() == group.difference(succeeded).len() + pending.intersect(succeeded).len(),
{
    let waiting = group.difference(succeeded);
    let owed = pending.intersect(succeeded);
    lemma_set_subset_finite(group, pending);
    assert(waiting.disjoint(owed));
    assert(waiting.union(owed) =~= pending);
    lemma_set_disjoint_lens(waiting, owed);
}

// Read the first equation as "job counter = still awaiting success + succeeded
// but still owing the job a decrement". Apply the same split to each child's
// predecessors. Just after A succeeds in A -> B, the job equation is 2 = 1 + 1
// and B's parent equation is 1 = 0 + 1.
pub(super) proof fn partition_counts(g: Job, trace: Seq<Event>)
    requires g.well_formed(),
    ensures ({
        let s = run(g, trace);
        &&& s.job_left == g.tasks().difference(s.succeeded).len()
            + uncharged(g, s).intersect(s.succeeded).len()
        &&& forall|c| g.tasks().contains(c) ==> #[trigger] s.parents_left[c] ==
            g.predecessors[c].difference(s.succeeded).len()
                + unnotified(g, s, c).intersect(s.succeeded).len()
    }),
{
    every_interleaving(g, trace);
    let s = run(g, trace);
    assert forall|p| g.tasks().difference(s.succeeded).contains(p)
        implies #[trigger] uncharged(g, s).contains(p) by { assert(s.calls[p].cursor == -1); }
    split_pending(g.tasks(), uncharged(g, s), s.succeeded);
    assert forall|c| g.tasks().contains(c) implies #[trigger] s.parents_left[c] ==
        g.predecessors[c].difference(s.succeeded).len()
            + unnotified(g, s, c).intersect(s.succeeded).len() by {
        lemma_set_subset_finite(g.tasks(), g.predecessors[c]);
        assert forall|p| g.predecessors[c].difference(s.succeeded).contains(p)
            implies #[trigger] unnotified(g, s, c).contains(p) by {
            edge_position(g, p, c);
            assert(s.calls[p].cursor == -1);
        }
        split_pending(g.predecessors[c], unnotified(g, s, c), s.succeeded);
    }
}

// When the reports drain, the owed terms are zero. The two counters now equal
// the counts obtained by inspecting task success directly. A nonempty job has
// exactly one zero observer when all its regular tasks succeed and their updates finish.
// An empty job starts at zero, so no reporter performs a 1-to-0 decrement.
pub(super) proof fn finish_accounting(g: Job, trace: Seq<Event>)
    requires g.well_formed(),
    ensures ({
        let s = run(g, trace);
        &&& s.zero_observers.len() <= 1
        &&& (s.job_left == 0 <==> drained(g, s) && s.succeeded == g.tasks())
        &&& drained(g, s) ==> s.job_left == g.tasks().difference(s.succeeded).len()
        &&& forall|c| drained(g, s) && g.tasks().contains(c) ==>
            #[trigger] s.parents_left[c] == g.predecessors[c].difference(s.succeeded).len()
        &&& s.zero_observers.len() == (if g.tasks().len() > 0
            && drained(g, s) && s.succeeded == g.tasks() { 1int } else { 0int })
    }),
{
    every_interleaving(g, trace);
    let s = run(g, trace);
    let pending = uncharged(g, s);
    if s.job_left == 0 {
        // An empty pending set means every regular task's job decrement ran.
        // That step comes after accepting success and visiting every child.
        lemma_set_subset_finite(g.tasks(), pending);
        pending.lemma_len0_is_empty();
        assert forall|p| g.tasks().contains(p) implies
            #[trigger] s.calls[p].cursor > g.children[p].len() by {
            assert(!pending.contains(p));
        }
        assert forall|p| g.tasks().contains(p) implies #[trigger] s.succeeded.contains(p) by {
            assert(s.calls[p].cursor > g.children[p].len());
        }
        assert(s.succeeded =~= g.tasks());
    }
    if drained(g, s) {
        assert(pending =~= g.tasks().difference(s.succeeded));
        if s.succeeded == g.tasks() { assert(pending =~= Set::empty()); }
        assert forall|c| g.tasks().contains(c) implies
            #[trigger] s.parents_left[c] == g.predecessors[c].difference(s.succeeded).len() by {
            assert forall|p| #[trigger] g.predecessors[c].contains(p) implies
                (unnotified(g, s, c).contains(p) <==> !s.succeeded.contains(p)) by {
                edge_position(g, p, c);
            }
            assert(unnotified(g, s, c) =~= g.predecessors[c].difference(s.succeeded));
        }
    }
}

// A reachable witness for both sides of the crash window. A recovery that
// rebuilds a Running job creates a new initial counter for the same graph.
proof fn one_task_crash_window(t: Task, first: Reporter, retry: Reporter)
{
    let g = Job { children: map![t => Seq::empty()], predecessors: map![t => Set::empty()] };
    assert(g.tasks() =~= set![t]);
    assert(g.well_formed());
    let start = initial(g);
    assert(start.job_left == 1);
    let accepted = step(g, start, Event::Attempt(t, first, true));
    assert(accepted.succeeded.contains(t) && accepted.job_left == 1);
    // In this continuation the reporter stops before its decrement.
    // The task already succeeded, so a duplicate attempt cannot take over.
    let parked = step(g, accepted, Event::Abandon(t, first));
    assert(parked.calls[t].cursor == 0);
    assert(!drained(g, parked));
    assert(step(g, parked, Event::Resume(t, first)) == parked);
    assert(step(g, parked, Event::Attempt(t, retry, true)) == parked);

    // A different continuation starts at accepted and reaches zero. If a crash
    // then precedes durable completion, recovery can build a fresh counter.
    // Each counter in this example has one observer for the same logical job.
    let finished = step(g, accepted, Event::Resume(t, first));
    assert(finished.job_left == 0 && finished.zero_observers =~= seq![first]);
    let recovered = step(g, initial(g), Event::Attempt(t, retry, true));
    let finished_again = step(g, recovered, Event::Resume(t, retry));
    assert(finished_again.job_left == 0 && finished_again.zero_observers =~= seq![retry]);
}

} // verus!
