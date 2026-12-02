// Permutation, stability and termination of the deepest-first grouping.

verus! {
    broadcast use vstd::seq_lib::group_to_multiset_ensures;
    type Ranked = (u32, Transition);

    pub(super) proof fn project_permutation(a: Seq<Ranked>, b: Seq<Ranked>)
        requires a.to_multiset() == b.to_multiset(),
        ensures changes(a).to_multiset() == changes(b).to_multiset(),
        decreases a.len(),
    {
        if a.len() > 0 {
            let x = a.last();
            let j = b.index_of(x);
            assert(a.to_multiset().count(x) > 0);
            assert(a.drop_last() =~= a.remove(a.len()-1));
            project_permutation(a.drop_last(), b.remove(j));
            assert(changes(a.drop_last()) =~= changes(a).remove(a.len()-1));
            assert(changes(b.remove(j)) =~= changes(b).remove(j));
            let u = changes(a); let v = changes(b);
            let last = a.len() - 1;
            assert(0 <= j < b.len() && b[j] == x);
            assert(u[last] == x.1 && v[j] == x.1);
            vstd::seq_lib::to_multiset_remove(u, last);
            vstd::seq_lib::to_multiset_remove(v, j);
            assert(u.contains(x.1) && v.contains(x.1));
            assert(u.to_multiset().count(x.1) > 0 && v.to_multiset().count(x.1) > 0);
            let l = u.to_multiset(); let r = v.to_multiset();
            assert(l.remove(x.1) == r.remove(x.1));
            assert forall|e: Transition| #[trigger] l.count(e) == r.count(e) by {
                assert(l.remove(x.1).count(e) == r.remove(x.1).count(e));
            }
            assert(l =~= r);
        } else {
            assert(b.to_multiset().len() == 0);
            assert(changes(a) =~= changes(b));
        }
    }

    /// A stable partition preserves multiplicities and the order within each depth.
    proof fn partition(rows: Seq<Ranked>, level: u32, d: u32)
        ensures ({
            let at = rows.filter(|r: Ranked| r.0 == level);
            let rest = rows.filter(|r: Ranked| r.0 != level);
            &&& at.to_multiset().add(rest.to_multiset()) == rows.to_multiset()
            &&& at.len() + rest.len() == rows.len()
            &&& at_depth(at, d) == if d == level { at_depth(rows, d) } else { Seq::empty() }
            &&& at_depth(rest, d) == if d != level { at_depth(rows, d) } else { Seq::empty() }
        }),
        decreases rows.len(),
    {
        broadcast use vstd::seq_lib::group_to_multiset_ensures;
        broadcast use Seq::lemma_filter_push;
        if rows.len() > 0 {
            let pre = rows.drop_last();
            let last = rows.last();
            partition(pre, level, d);
            assert(pre.push(last) =~= rows);
            let group = pre.filter(|r: Ranked| r.0 == level);
            let rest = pre.filter(|r: Ranked| r.0 != level);
            if last.0 == level {
                assert(rows.filter(|r: Ranked| r.0 == level) =~= group.push(last));
                group.lemma_filter_push(last, |r: Ranked| r.0 == d);
            } else {
                assert(rows.filter(|r: Ranked| r.0 != level) =~= rest.push(last));
                rest.lemma_filter_push(last, |r: Ranked| r.0 == d);
            }
            pre.lemma_filter_push(last, |r: Ranked| r.0 == d);
        } else {
            reveal(Seq::filter);
        }
        let at = rows.filter(|r: Ranked| r.0 == level);
        let rest = rows.filter(|r: Ranked| r.0 != level);
        assert(at.to_multiset().add(rest.to_multiset()) =~= rows.to_multiset());

        assert(at.len() + rest.len() == rows.len());
    }

    proof fn after_level(prior: Seq<Ranked>, rows: Seq<Ranked>, level: u32)
        requires
            descending(prior),
            forall|i:int,j:int| 0 <= i < prior.len() && 0 <= j < rows.len()
                ==> prior[i].0 > rows[j].0,
            forall|j:int| 0 <= j < rows.len() ==> rows[j].0 <= level,
            exists|j:int| 0 <= j < rows.len() && rows[j].0 == level,
        ensures ({
            let at = rows.filter(|r: Ranked| r.0 == level);
            let rest = rows.filter(|r: Ranked| r.0 != level);
            let now = prior + at;
            &&& now.to_multiset().add(rest.to_multiset())
                == prior.to_multiset().add(rows.to_multiset())
            &&& descending(now)
            &&& forall|i:int,j:int| 0 <= i < now.len() && 0 <= j < rest.len()
                ==> now[i].0 > rest[j].0
            &&& forall|d:u32| #[trigger] at_depth(now, d) + at_depth(rest, d)
                == at_depth(prior, d) + at_depth(rows, d)
            &&& rest.len() < rows.len()
        }),
    {
        broadcast use vstd::seq_lib::group_to_multiset_ensures;
        broadcast use Seq::filter_distributes_over_add;
        let at = rows.filter(|r: Ranked| r.0 == level);
        let rest = rows.filter(|r: Ranked| r.0 != level);
        let now = prior + at;
        broadcast use vstd::seq_lib::group_filter_ensures;
        partition(rows, level, level);
        let max_i = choose|j:int| 0 <= j < rows.len() && rows[j].0 == level;
        rows.lemma_filter_contains(|r: Ranked| r.0 == level, max_i);
        assert forall|i:int,j:int| 0 <= i < j < now.len() implies now[i].0 >= now[j].0 by {
            if j >= prior.len() { assert(now[j] == at[j-prior.len()]); }
            if i >= prior.len() { assert(now[i] == at[i-prior.len()]); }
        }
        assert forall|i:int,j:int| 0 <= i < now.len() && 0 <= j < rest.len()
            implies now[i].0 > rest[j].0 by {
            if i >= prior.len() { assert(now[i] == at[i-prior.len()]); }
            assert(rest.contains(rest[j]));
            rows.lemma_filter_contains_rev(|r: Ranked| r.0 != level, rest[j]);
        }
        vstd::seq_lib::lemma_multiset_commutative(prior, at);
        assert(now.to_multiset().add(rest.to_multiset())
            =~= prior.to_multiset().add(rows.to_multiset()));
        assert forall|d:u32| #[trigger] at_depth(now, d) + at_depth(rest, d)
            == at_depth(prior, d) + at_depth(rows, d) by {
            partition(rows, level, d);
            assert(at_depth(now,d) + at_depth(rest,d) =~= at_depth(prior,d) + at_depth(rows,d));
        }
    }
}
