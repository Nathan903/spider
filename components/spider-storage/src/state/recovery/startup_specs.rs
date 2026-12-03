verus! {
impl<S> JobsToBuild<S> {
    pub closed spec fn tree(self) -> TreeStructure { self.structure }
    pub closed spec fn input(self) -> Seq<RecoveryRow<S>> { self.rows@ }
}

pub open spec fn contexts<S>(tree: RecoveredTree<RecoveryRow<S>>) -> Seq<RecoveryRow<S>> {
    tree.entries().map_values(|p: (crate::cache::tree::RecoveredRow, RecoveryRow<S>)| p.1)
}

pub open spec fn aligned<S>(tree: RecoveredTree<RecoveryRow<S>>) -> bool {
    forall|i:int| 0 <= i < tree.entries().len() ==> (#[trigger] tree.entries()[i]).0.row_id()
        == tree.entries()[i].1.identity()
}

impl<Handles, Receivers> TreeJobs<Handles, Receivers> {
    pub closed spec fn tree(self) -> TreeStructure { self.structure }
    pub closed spec fn handles(self) -> Handles { self.jobs }
    pub closed spec fn channels(self) -> Receivers { self.receivers }

    pub closed spec fn with_handles<New>(self, jobs: New) -> TreeJobs<New, Receivers> {
        TreeJobs { structure: self.structure, jobs, receivers: self.receivers }
    }
}

pub open spec fn buildable<S, J, E, F, B>(tree: TreeStructure, rows: Seq<RecoveryRow<S>>, build:B) -> bool
    where F: Future<Output=Result<J,E>>, B: Fn(RecoveryRow<S>, u32)->F,
{
    forall|i:int| 0 <= i < rows.len() ==> {
        let row = #[trigger] rows[i];
        let depth = parent_depth(tree.table(), row.identity());
        &&& tree.table().dom().len() <= u32::MAX || depth <= u32::MAX
        &&& tree.table().contains_key(row.identity()) ==> build.requires((row, depth as u32))
    }
}

#[verifier::prophetic]
pub open spec fn observed_job<S, J, E, F, B>(
    tree: TreeStructure, row: RecoveryRow<S>, build: B, result: Result<J, E>,
) -> bool where F: Future<Output = Result<J, E>>, B: Fn(RecoveryRow<S>, u32) -> F {
    &&& tree.table().contains_key(row.identity())
    &&& exists|f: F| #[trigger] build.ensures((row, parent_depth(tree.table(), row.identity()) as u32), f)
        && f.awaited() && f@ == result
}

#[verifier::prophetic]
pub open spec fn built_prefix<S, J, E, F, B>(
    tree: TreeStructure, rows: Seq<RecoveryRow<S>>, build: B, jobs: Seq<(JobId,J)>,
) -> bool where F: Future<Output = Result<J, E>>, B: Fn(RecoveryRow<S>, u32) -> F {
    &&& jobs.len() <= rows.len()
    &&& forall|i: int| 0 <= i < jobs.len() ==>
        (#[trigger] jobs[i]).0 == rows[i].identity() && observed_job(tree, rows[i], build, Ok(jobs[i].1))
}

#[verifier::prophetic]
pub open spec fn failed_at<S, J, E, F, B>(
    tree: TreeStructure, row: RecoveryRow<S>, build: B, error: Failure<E>,
) -> bool where F: Future<Output = Result<J, E>>, B: Fn(RecoveryRow<S>, u32) -> F {
    match error {
        Failure::Missing(id) => id == row.identity() && !tree.table().contains_key(id),
        Failure::Build(id, source) => id == row.identity() && observed_job(tree, row, build, Err(source)),
    }
}
}

verus! {
pub open spec fn started_tree<H:Clone,R,S:Fn(TreeJobs<InstalledJobs<H>,R>)>(
    current:Map<JobId,H>, tree:TreeJobs<Vec<(JobId,H)>,R>, jobs:InstalledJobs<H>, start:S,
) -> bool {
    let batch = tree.handles()@;
    let ids = batch.map_values(|p: (JobId,H)| p.0);
    &&& start.ensures((tree.with_handles(jobs),), ())
    &&& ids.no_duplicates() && jobs.residents().dom() == ids.to_set()
    &&& forall|j:int| 0 <= j < batch.len() ==> {
        let p = #[trigger] batch[j];
        &&& current.contains_key(p.0) && jobs.residents()[p.0] == p.1
        &&& vstd::pervasive::cloned(p.1, current[p.0])
    }
}

/// Membership common to the cache and exactly the successful recovered trees. Later trees cannot
/// overwrite an earlier tree's handle or share a job ID with an earlier committer.
pub open spec fn started<H: Clone,R,S: Fn(TreeJobs<InstalledJobs<H>,R>)>(
    initial: Map<JobId,H>, current: Map<JobId,H>, trees: Seq<TreeJobs<Vec<(JobId,H)>,R>>,
    done: Seq<InstalledJobs<H>>, start: S,
) -> bool {
    &&& done.len() <= trees.len()
    &&& initial.submap_of(current)
    &&& forall|id: JobId| #[trigger] current.contains_key(id) <==>
        initial.contains_key(id) || exists|i:int| 0 <= i < done.len() && done[i].residents().contains_key(id)
    &&& forall|i:int| 0 <= i < done.len() ==> (
        initial.dom().disjoint((#[trigger] done[i]).residents().dom())
        && started_tree(current, trees[i], done[i], start))
    &&& forall|i:int,j:int| 0 <= i < j < done.len() ==>
        #[trigger] done[i].residents().dom().disjoint(#[trigger] done[j].residents().dom())
}

pub open spec fn collision<H:Clone>(before:Map<JobId,H>, after:Map<JobId,H>,
    jobs: Seq<(JobId,H)>, id:JobId) -> bool {
    exists|n:int, part:Map<JobId,H>| #[trigger] recovered::installed(before, after, part, jobs, n)
        && n < jobs.len() && jobs[n].0 == id && after.contains_key(id)
}

proof fn add_started<H:Clone,R,S:Fn(TreeJobs<InstalledJobs<H>,R>)>(
    initial:Map<JobId,H>, middle:Map<JobId,H>, after:Map<JobId,H>, trees:Seq<TreeJobs<Vec<(JobId,H)>,R>>,
    done:Seq<InstalledJobs<H>>, jobs:InstalledJobs<H>, start:S,
)
    requires
        started(initial,middle,trees,done,start), done.len() < trees.len(),
        recovered::installed(middle,after,jobs.residents(),trees[done.len() as int].handles()@,trees[done.len() as int].handles()@.len() as int),
        start.ensures((trees[done.len() as int].with_handles(jobs),), ()),
    ensures started(initial,after,trees,done.push(jobs),start),
{
    let all = done.push(jobs);
    assert forall|id:JobId| #[trigger] after.contains_key(id) <==>
        initial.contains_key(id) || exists|i:int| 0 <= i < all.len() && all[i].residents().contains_key(id) by {
        if jobs.residents().contains_key(id) { assert(all[done.len() as int] == jobs); }
        if middle.contains_key(id) && !initial.contains_key(id) {
            let i = choose|i:int| 0 <= i < done.len() && done[i].residents().contains_key(id);
            assert(all[i] == done[i]);
        }
        if exists|i:int| 0 <= i < all.len() && all[i].residents().contains_key(id) {
            let i = choose|i:int| 0 <= i < all.len() && all[i].residents().contains_key(id);
            if i < done.len() { assert(done[i].residents().contains_key(id)); }
        }
    }
    assert(initial.submap_of(after));
    assert forall|i:int| 0 <= i < all.len() implies (
        initial.dom().disjoint((#[trigger] all[i]).residents().dom())
        && started_tree(after, trees[i], all[i], start)) by {
        if i < done.len() {
            assert(started_tree(middle, trees[i], done[i], start));
            assert forall|j:int| 0 <= j < trees[i].handles()@.len() implies
                after[(#[trigger] trees[i].handles()@[j]).0] == middle[trees[i].handles()@[j].0] by {
                let id = trees[i].handles()@[j].0;
                assert(middle.dom().contains(id));
                assert(after.dom().contains(id));
                assert(middle.submap_of(after));
            }
        } else {
            assert(all[i] == jobs);
            let batch = trees[i].handles()@;
            assert(batch.take(batch.len() as int) =~= batch);
        }
    }
    assert forall|i:int,j:int| 0 <= i < j < all.len() implies
        #[trigger] all[i].residents().dom().disjoint(#[trigger] all[j].residents().dom()) by {
        if j == done.len() {
            assert(all[i].residents().dom().subset_of(middle.dom())) by {
                assert forall|id:JobId| all[i].residents().contains_key(id) implies middle.contains_key(id) by {
                    assert(done[i].residents().contains_key(id));
                }
            }
        }
    }
}

pub open spec fn ids<H>(batch:Seq<(JobId,H)>) -> Seq<JobId> {
    batch.map_values(|p:(JobId,H)| p.0)
}

pub open spec fn forest_ids<H,R>(trees: Seq<TreeJobs<Vec<(JobId,H)>,R>>) -> Set<JobId> {
    Set::new(|k:JobId| exists|i:int| 0 <= i < trees.len()
        && #[trigger] ids(trees[i].handles()@).contains(k))
}

pub open spec fn fresh_forest<H,R>(initial:Map<JobId,H>,trees: Seq<TreeJobs<Vec<(JobId,H)>,R>>) -> bool {
    &&& forall|i:int| 0 <= i < trees.len() ==> {
        let ks = ids((#[trigger] trees[i]).handles()@);
        ks.no_duplicates() && initial.dom().disjoint(ks.to_set())
    }
    &&& forall|i:int,j:int| 0 <= i < j < trees.len() ==>
        ids((#[trigger] trees[i]).handles()@).to_set().disjoint(ids((#[trigger] trees[j]).handles()@).to_set())
}

proof fn whole_cache<H:Clone,R,S:Fn(TreeJobs<InstalledJobs<H>,R>)>(
    initial:Map<JobId,H>, current:Map<JobId,H>, trees: Seq<TreeJobs<Vec<(JobId,H)>,R>>,
    done:Seq<InstalledJobs<H>>,start:S)
    requires started(initial,current,trees,done,start), done.len()==trees.len(),
    ensures current.dom() == initial.dom().union(forest_ids(trees)), fresh_forest(initial,trees),
{
    assert forall|k:JobId| #[trigger] current.contains_key(k) <==>
        initial.contains_key(k) || forest_ids(trees).contains(k) by {
        if current.contains_key(k) && !initial.contains_key(k) {
            let i = choose|i:int| 0 <= i < done.len() && done[i].residents().contains_key(k);
            assert(started_tree(current,trees[i],done[i],start));
            assert(ids(trees[i].handles()@).contains(k));
        }
        if forest_ids(trees).contains(k) {
            let i = choose|i:int| 0 <= i < trees.len() && #[trigger] ids(trees[i].handles()@).contains(k);
            assert(started_tree(current,trees[i],done[i],start));
            assert(done[i].residents().contains_key(k));
        }
    }
    assert(current.dom() =~= initial.dom().union(forest_ids(trees)));
    assert forall|i:int| 0 <= i < trees.len() implies {
        let ks = ids((#[trigger] trees[i]).handles()@);
        ks.no_duplicates() && initial.dom().disjoint(ks.to_set())
    } by { assert(started_tree(current,trees[i],done[i],start)); }
    assert forall|i:int,j:int| 0 <= i < j < trees.len() implies
        ids((#[trigger] trees[i]).handles()@).to_set().disjoint(ids((#[trigger] trees[j]).handles()@).to_set()) by {
        assert(started_tree(current,trees[i],done[i],start));
        assert(started_tree(current,trees[j],done[j],start));
    }
}

/// Identifies why a failing insertion cannot occur for distinct loaded DB primary keys in an empty cache.
proof fn not_fresh<H:Clone,R,S:Fn(TreeJobs<InstalledJobs<H>,R>)>(
    initial:Map<JobId,H>, middle:Map<JobId,H>, after:Map<JobId,H>,
    trees:Seq<TreeJobs<Vec<(JobId,H)>,R>>, done:Seq<InstalledJobs<H>>, start:S, id:JobId)
    requires started(initial,middle,trees,done,start), done.len() < trees.len(),
        collision(middle,after,trees[done.len() as int].handles()@,id),
    ensures !fresh_forest(initial,trees),
{
    let g = done.len() as int;
    let batch = trees[g].handles()@;
    let (n, part) = choose|n:int,part:Map<JobId,H>| #[trigger] recovered::installed(middle,after,part,batch,n)
        && n < batch.len() && batch[n].0 == id && after.contains_key(id);
    let ks = ids(batch);
    assert(ks[n] == id && ks.contains(id));
    if part.contains_key(id) {
        let pre = ids(batch.take(n));
        assert(pre =~= ks.take(n));
        assert(pre.contains(id));
        let j = pre.index_of(id);
        assert(0 <= j < n && ks[j] == ks[n]);
    } else if !initial.contains_key(id) {
        assert(middle.contains_key(id));
        let j = choose|j:int| 0 <= j < done.len() && done[j].residents().contains_key(id);
        assert(started_tree(middle,trees[j],done[j],start));
        assert(ids(trees[j].handles()@).to_set().contains(id));
    }
}

}
