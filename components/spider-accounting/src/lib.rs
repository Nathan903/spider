//! Invariants of regular-task success accounting, for one initialized job graph.
//! `run` interleaves success acceptance, individual child notifications and job
//! decrements. A stopped report retains any decrements it did not perform.
//! Run `verus components/spider-accounting/src/lib.rs --crate-type lib --no-cheating`.
//!
//! Read each theorem's `requires` as its assumptions and its `ensures` as
//! the claim Verus checks. Here `s` is the state after any finite sequence
//! of handler steps. A success report can span several of those steps.

mod children;
mod completion_counter;
mod parents;
#[cfg(verus_only)]
pub mod protocol;

pub use children::SuccessReport;
pub use completion_counter::{
    CompletionCounter, CompletionReceipt, CompletionToken, PropagatedSuccess,
};
pub use parents::ParentCounter;

#[cfg(verus_only)]
use protocol::*;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::set_lib::lemma_set_subset_finite;

verus! {

/// During a report, each stored count includes successes still owed to that counter.
pub proof fn counters_match_in_flight(g: Job, trace: Seq<Event>)
    requires g.well_formed(),
    ensures ({
        let s = run(g, trace);
        &&& s.job_left == g.tasks().difference(s.succeeded).len()
            + uncharged(g, s).intersect(s.succeeded).len()
        &&& forall|child| g.tasks().contains(child) ==> #[trigger] s.parents_left[child]
            == g.predecessors[child].difference(s.succeeded).len()
            + unnotified(g, s, child).intersect(s.succeeded).len()
    }),
{
    every_interleaving(g, trace);
    let s = run(g, trace);
    // uncharged contains every task whose job decrement has yet to run.
    // Intersecting it with succeeded picks out just the reports between
    // recording success and applying that decrement. The two terms in the
    // first equation therefore count disjoint groups.
    assert forall|p| g.tasks().difference(s.succeeded).contains(p)
        implies #[trigger] uncharged(g, s).contains(p) by { assert(s.calls[p].cursor == -1); }
    split_pending(g.tasks(), uncharged(g, s), s.succeeded);
    // Repeat the split for one child at a time. A parent can already have
    // notified its first child while its second child still counts it.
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

/// Once every accepted report has applied its updates, both counts are exact.
pub proof fn counters_match_after_update(g: Job, trace: Seq<Event>)
    requires g.well_formed(), drained(g, run(g, trace)),
    ensures ({
        let s = run(g, trace);
        &&& s.job_left == g.tasks().difference(s.succeeded).len()
        &&& forall|child| g.tasks().contains(child) ==> #[trigger] s.parents_left[child]
            == g.predecessors[child].difference(s.succeeded).len()
    }),
{
    every_interleaving(g, trace);
    let s = run(g, trace);
    let pending = uncharged(g, s);
    // A job can be drained while tasks are still running. The assumption
    // means that every *accepted success* has finished its updates. That is
    // why every ID left in pending belongs to a task that has yet to succeed.
    assert(pending =~= g.tasks().difference(s.succeeded));
    assert forall|c| g.tasks().contains(c) implies
        #[trigger] s.parents_left[c] == g.predecessors[c].difference(s.succeeded).len() by {
        assert forall|p| #[trigger] g.predecessors[c].contains(p) implies
            (unnotified(g, s, c).contains(p) <==> !s.succeeded.contains(p)) by {
            edge_position(g, p, c);
        }
        assert(unnotified(g, s, c) =~= g.predecessors[c].difference(s.succeeded));
    }
}

/// Uniqueness is per counter: once for this job, and separately for each
/// child's parent notifications. A zero observation belongs to the report
/// that performs the 1-to-0 decrement. A counter initialized at zero has none.
/// The last parent can make its child ready while the job still has work left.
pub proof fn unique_zero_reporter(g: Job, trace: Seq<Event>)
    requires g.well_formed(),
    ensures ({
        let s = run(g, trace);
        &&& s.zero_observers.len() <= 1
        &&& (s.job_left == 0 <==> drained(g, s) && s.succeeded == g.tasks())
        &&& s.zero_observers.len() == (if g.tasks().len() > 0
            && drained(g, s) && s.succeeded == g.tasks() { 1int } else { 0int })
    }),
    forall|child: Task| #[trigger] g.tasks().contains(child) ==> {
        let s = run(g, trace);
        let observers = parent_zero_observers(g, trace, child);
        &&& observers.len() <= 1
        &&& (s.parents_left[child] == 0 <==> unnotified(g, s, child) == Set::<Task>::empty())
        &&& observers.len() == (if g.predecessors[child].len() > 0 && s.parents_left[child] == 0 {
            1int
        } else { 0int })
    },
    decreases trace.len(),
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
    } else if drained(g, s) && s.succeeded == g.tasks() {
        // This branch would have a positive count after every task succeeded
        // and every update finished. The drained-count theorem forces it to zero.
        counters_match_after_update(g, trace);
        assert(g.tasks().difference(s.succeeded) =~= Set::empty());
    }
    assert forall|child: Task| #[trigger] g.tasks().contains(child) implies {
        let s = run(g, trace);
        let observers = parent_zero_observers(g, trace, child);
        &&& observers.len() <= 1
        &&& (s.parents_left[child] == 0 <==> unnotified(g, s, child) == Set::<Task>::empty())
        &&& observers.len() == (if g.predecessors[child].len() > 0 && s.parents_left[child] == 0 {
            1int
        } else { 0int })
    } by {
        let n = run(g, trace);
        let pending = unnotified(g, n, child);
        lemma_set_subset_finite(g.tasks(), g.predecessors[child]);
        lemma_set_subset_finite(g.predecessors[child], pending);
        if pending.len() == 0 { pending.lemma_len0_is_empty(); }

        if trace.len() > 0 {
            let prefix = trace.drop_last();
            let s = run(g, prefix);
            let e = trace.last();
            unique_zero_reporter(g, prefix);
            every_interleaving(g, prefix);
            step_accounting(g, s, e);
            match dispatch(g, s, e) {
                Effect::Child(parent, c) if c == child => {
                    assert(unnotified(g, s, child).contains(parent));
                    assert(g.predecessors[child].contains(parent));
                    // The native notification contract gives this same new count.
                    assert(n.parents_left[child] == 0 <==> s.parents_left[child] == 1);
                },
                _ => { assert(n.parents_left[child] == s.parents_left[child]); },
            }
        }
    }
}

/// Contract shared by ParentCounter::finish, PropagatedSuccess::complete, and
/// the interleaving proof. The ID removed must be the reporting task itself.
pub open spec fn applied(
    before: Set<usize>, task: usize, after: Set<usize>, remaining: int,
) -> bool {
    &&& before.contains(task)
    &&& after == before.remove(task)
    &&& remaining == after.len()
    &&& remaining == decremented(before.len() as int)
}

/// Value at one successful counter update. Both executable implementations
/// must establish this relation against their actual pre- and post-state.
pub open spec fn decremented(previous: int) -> int { previous - 1 }

}
