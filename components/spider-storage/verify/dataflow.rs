use super::counter::CompletionReport;
use vstd::resource::Loc;
use vstd::resource::map::GhostSubmap;
use vstd::set_lib::{lemma_int_range, lemma_subset_equality, set_int_range};

verus! {

spec fn ranks(reports: Seq<CompletionReport>) -> Seq<int> {
    reports.map_values(|r: CompletionReport| r.remaining())
}

/// Collects the distinct rank permissions returned by actual atomic decrements.
proof fn collect_ranks(tracked mut reports: Seq<CompletionReport>, id: Loc)
    -> (tracked collected: GhostSubmap<int, ()>)
    requires
        reports.len() > 0,
        forall|i: int| 0 <= i < reports.len() ==> (#[trigger] reports[i]).ranks() == id,
    ensures
        collected.id() == id,
        collected.dom() == ranks(reports).to_set(),
        collected.dom().len() == reports.len(),
    decreases reports.len(),
{
    let ghost all = reports;
    let tracked report = reports.tracked_pop();
    let tracked point = report.into_rank();
    let tracked mut collected;
    if reports.len() == 0 {
        collected = point.submap();
        assert(all[0] == report);
        assert(ranks(all) =~= seq![report.remaining()]);
        assert(Seq::<int>::empty().to_set() =~= Set::empty());
        Seq::<int>::empty().lemma_push_to_set_commute(report.remaining());
        assert(collected.dom() =~= ranks(all).to_set());
    } else {
        collected = collect_ranks(reports, id);
        collected.combine_points_to(point);
        assert(ranks(all) =~= ranks(reports).push(report.remaining()));
        ranks(reports).lemma_push_to_set_commute(report.remaining());
    }
    collected
}

/// Any complete collection of one job's `n` reports contains exactly one final reporter, regardless
/// of the ordering in which handlers obtained their results.
proof fn unique_final_report(tracked reports: Seq<CompletionReport>, n: usize, id: Loc)
    requires
        n > 0, reports.len() == n,
        forall|i: int| 0 <= i < n ==> {
            let r = #[trigger] reports[i];
            r.valid() && r.size() == n && r.ranks() == id
        },
    ensures
        exists|last: int| 0 <= last < n && #[trigger] reports[last].last()
            && forall|i: int| 0 <= i < n && #[trigger] reports[i].last() ==> i == last,
{
    let tracked collected = collect_ranks(reports, id);
    let observed = ranks(reports);
    observed.lemma_no_dup_set_cardinality();
    lemma_int_range(0, n as int);
    assert(observed.to_set().subset_of(set_int_range(0, n as int))) by {
        assert forall|k: int| #[trigger] observed.to_set().contains(k) implies 0 <= k < n by {
            let i = choose|i: int| 0 <= i < n && observed[i] == k;
            assert(reports[i].valid());
        }
    }
    lemma_subset_equality(observed.to_set(), set_int_range(0, n as int));
    assert(observed.to_set().contains(0));
    let last = choose|i: int| 0 <= i < n && observed[i] == 0;
    assert(reports[last].last());
    assert forall|i: int| 0 <= i < n && #[trigger] reports[i].last() implies i == last by {
        assert(observed[i] == 0);
    }
}

}
