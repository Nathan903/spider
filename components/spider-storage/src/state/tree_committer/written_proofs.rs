// Specifications and composition lemmas for the write protocol.

verus! {
fn empty_history() -> (h: Ghost<Seq<Transition>>)
    ensures h@ == Seq::<Transition>::empty(),
{ Ghost(Seq::empty()) }

impl WritePlan {
    pub(super) closed spec fn arguments(self) -> Vec<JobStateUpdate> { self.updates }
    pub(super) open spec fn rows(self) -> Seq<JobStateUpdate> { self.arguments()@ }
    pub(super) closed spec fn batch(self) -> WrittenRound { self.round }
}
impl WrittenRound {
    pub(crate) closed spec fn order(self) -> Seq<(u32, Transition)> { self.ranked@ }
    pub(crate) closed spec fn history(self) -> Seq<Transition> { self.history@ }
    pub(crate) open spec fn consistent(self) -> bool {
        &&& 0 <= self.cursor() <= self.order().len()
        &&& self.history() == ordering::changes(self.order()).take(self.cursor())
    }
    pub(crate) closed spec fn cursor(self) -> int { self.next as int }
    pub(crate) closed spec fn hints(self) -> Seq<Publication> { self.publications@ }
    pub(crate) closed spec fn registers(self) -> bool { self.register_children }
}
impl CommittedTransition {
    pub(crate) closed spec fn batch(self) -> WrittenRound { self.0 }
    pub(crate) open spec fn current(self) -> Transition {
        self.batch().order()[self.batch().cursor()].1
    }
    pub(crate) open spec fn in_range(self) -> bool {
        0 <= self.batch().cursor() < self.batch().order().len()
    }
}
impl AppliedToJob {
    pub(crate) closed spec fn change(self) -> CommittedTransition { self.0 }
}
impl AppliedUpdates {
    pub(super) closed spec fn history(self) -> Seq<Transition> { self.history@ }
    pub(super) closed spec fn hints(self) -> Seq<Publication> { self.publications@ }
    pub(super) closed spec fn registers(self) -> bool { self.register_children }
}
impl ReadyToAnswer {
    pub(super) closed spec fn hints(self) -> Seq<Publication> { self.publications@ }
    pub(super) closed spec fn history(self) -> Seq<Transition> { self.history@ }
}
}

verus! {
    pub(super) open spec fn supports_hint(applied: Seq<Transition>, hint: Publication) -> bool {
        exists|j: int| 0 <= j < applied.len() && #[trigger] applied[j].job_id == hint.owner()
            && applied[j].to == hint.announced()
    }

    pub(super) open spec fn backed(hints: Seq<Publication>, applied: Seq<Transition>) -> bool {
        forall|k: int| 0 <= k < hints.len() ==> supports_hint(applied, #[trigger] hints[k])
    }

    proof fn carry_planned_hints(
        rows: Seq<JobStateUpdate>, hints: Seq<Publication>, ordered: Seq<Transition>,
    )
        requires crate::cache::tree::sound(rows, hints),
            ordered.to_multiset()
                == rows.map_values(|u: JobStateUpdate| ordering::project(u)).to_multiset(),
        ensures backed(hints, ordered),
    {
        broadcast use vstd::seq_lib::group_to_multiset_ensures;
        let projected = rows.map_values(|u: JobStateUpdate| ordering::project(u));
        assert forall|k: int| 0 <= k < hints.len() implies
            supports_hint(ordered, #[trigger] hints[k]) by {
            assert(crate::cache::tree::supported(hints[k], rows));
            let i = choose|i: int| 0 <= i < rows.len()
                && #[trigger] rows[i].job_id == hints[k].owner()
                && rows[i].to == hints[k].announced();
            assert(projected.contains(projected[i]));
            assert(projected[i] == ordering::project(rows[i]));
            assert(projected.to_multiset().count(projected[i]) > 0);
            assert(ordered.to_multiset().count(projected[i]) > 0);
            assert(ordered.contains(projected[i]));
            let j = ordered.index_of(projected[i]);
            assert(0 <= j < ordered.len() && ordered[j] == projected[i]);
            assert(ordered[j].job_id == hints[k].owner() && ordered[j].to == hints[k].announced());
        }
    }
}

verus! {
    #[verifier::prophetic]
    pub(super) open spec fn sent<Context, ErrorType, SendFuture, Sender>(
        context: Context, send: Sender, hint: Publication, result: Result<(), ErrorType>,
    ) -> bool where
        SendFuture: Future<Output = Result<(), ErrorType>>,
        Sender: Fn(Context, Publication) -> SendFuture,
    {
        exists|f: SendFuture| #[trigger] send.ensures((context, hint), f)
            && f.awaited() && f@ == result
    }

    #[verifier::prophetic]
    pub(super) open spec fn sent_prefix<Context, ErrorType, SendFuture, Sender>(
        context: Context, send: Sender, hints: Seq<Publication>, n: int,
    ) -> bool where
        SendFuture: Future<Output = Result<(), ErrorType>>,
        Sender: Fn(Context, Publication) -> SendFuture,
    {
        &&& 0 <= n <= hints.len()
        &&& forall|j: int| 0 <= j < n ==> sent(context, send, #[trigger] hints[j], Ok(()))
    }
}
