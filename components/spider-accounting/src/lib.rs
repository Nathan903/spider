//! Invariants of regular-task success accounting, for one initialized job graph.
//! `run` interleaves success acceptance, individual child notifications and job
//! decrements. A stopped report retains any decrements it did not perform.
//! Run `verus components/spider-accounting/src/lib.rs --crate-type lib --no-cheating`.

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

/// Once every accepted report has applied its updates, both counts are exact.
pub proof fn counters_match_when_drained(g: Job, trace: Seq<Event>)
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

/// At most one report performs the final decrement. Exactly one does so once
/// a nonempty graph has succeeded and all its counter updates have finished.
pub proof fn unique_zero_reporter(g: Job, trace: Seq<Event>)
    requires g.well_formed(),
    ensures ({
        let s = run(g, trace);
        &&& s.zero_observers.len() <= 1
        &&& (s.job_left == 0 <==> drained(g, s) && s.succeeded == g.tasks())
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
    } else if drained(g, s) && s.succeeded == g.tasks() {
        counters_match_when_drained(g, trace);
        assert(g.tasks().difference(s.succeeded) =~= Set::empty());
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
