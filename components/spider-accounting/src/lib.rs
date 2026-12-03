//! Invariants of regular-task success accounting, for one initialized job graph.
//! `run` interleaves success acceptance, individual child notifications and job
//! decrements. A stopped report retains any decrements it did not perform.
//! Run `verus components/spider-accounting/src/lib.rs --crate-type lib --no-cheating`.

mod children;
mod completion_counter;
mod parents;
#[cfg(verus_only)]
pub mod protocol;

pub use children::{PropagatedSuccess, SuccessReport};
pub use completion_counter::{CompletionCounter, CompletionReceipt, CompletionToken};
pub use parents::ParentCounter;

#[cfg(verus_only)]
use protocol::*;
use vstd::prelude::*;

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
    partition_counts(g, trace);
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
    finish_accounting(g, trace);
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
    finish_accounting(g, trace);
}

/// Contract shared by ParentCounter::finish, CompletionToken::complete, and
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
