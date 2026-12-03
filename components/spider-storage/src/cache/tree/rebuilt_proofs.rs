verus! {
impl RecoveredRow {
    pub closed spec fn row_id(self) -> JobId { self.id }

    pub closed spec fn tree_root(self) -> JobId {
        match self.lineage { Some(l) => l.root_id, None => self.id }
    }

    pub closed spec fn base_node(self) -> TreeNode {
        TreeNode {
            state: self.state,
            parent: match self.lineage { Some(l) => Some(l.parent_id), None => None },
            has_commit: self.has_commit,
            has_cleanup: self.has_cleanup,
            num_active_children: 0,
        }
    }
    pub(super) proof fn expose(&self)
        ensures self.row_id() == self.id,
            self.tree_root() == match self.lineage { Some(l) => l.root_id, None => self.id },
            self.base_node() == (TreeNode {
                state:self.state,
                parent:match self.lineage { Some(l) => Some(l.parent_id), None => None },
                has_commit:self.has_commit, has_cleanup:self.has_cleanup, num_active_children:0,
            }),
    {}

}

impl<J> RecoveredTree<J> {
    pub closed spec fn tree_root(self) -> JobId { self.root_id }
    pub closed spec fn entries(self) -> Seq<(RecoveredRow, J)> { self.rows@ }
}

pub open spec fn row_values<J>(rows: Seq<(RecoveredRow, J)>) -> Seq<RecoveredRow> {
    rows.map_values(|p: (RecoveredRow, J)| p.0)
}

/// Uses the last description for an ID. SQL primary keys rule out duplicate descriptions.
pub open spec fn descriptions(rows: Seq<RecoveredRow>) -> Map<JobId, TreeNode>
    decreases rows.len(),
{
    if rows.len() == 0 { Map::empty() } else {
        let r = rows.last();
        descriptions(rows.drop_last()).insert(r.row_id(), r.base_node())
    }
}

pub open spec fn active_count(rows: Seq<RecoveredRow>, id: JobId, n: int) -> nat {
    rows.take(n).filter(|r: RecoveredRow|
        r.base_node().parent == Some(id) && !(r.base_node().state is CleanupReady)).len()
}

pub open spec fn counted(nodes: Map<JobId, TreeNode>, rows: Seq<RecoveredRow>, n: int) -> bool {
    let base = descriptions(rows);
    &&& nodes.dom() == base.dom()
    &&& forall|k:JobId| #[trigger] nodes.contains_key(k) ==> {
        &&& nodes[k].num_active_children == active_count(rows, k, n)
        &&& (TreeNode { num_active_children: 0, ..nodes[k] }) == base[k]
    }
}

pub open spec fn row_ids(rows: Seq<RecoveredRow>) -> Seq<JobId> {
    rows.map_values(|r: RecoveredRow| r.row_id())
}

pub open spec fn active_rows(rows: Seq<RecoveredRow>, parent: JobId) -> Seq<RecoveredRow> {
    rows.filter(|r: RecoveredRow| r.base_node().parent == Some(parent)
        && !(r.base_node().state is CleanupReady))
}

pub open spec fn active_children(nodes: Map<JobId,TreeNode>, parent: JobId) -> Set<JobId> {
    nodes.dom().filter(|k: JobId| nodes[k].parent == Some(parent)
        && !(nodes[k].state is CleanupReady))
}

pub open spec fn row_exact(nodes: Map<JobId,TreeNode>, rows: Seq<RecoveredRow>) -> bool {
    &&& nodes.dom() == row_ids(rows).to_set()
    &&& row_ids(rows).no_duplicates() ==> {
        &&& forall|i:int| 0 <= i < rows.len() ==> {
            let node = nodes[#[trigger] rows[i].row_id()];
            (TreeNode {num_active_children: 0, ..node}) == rows[i].base_node()
        }
        &&& forall|k:JobId| #[trigger] nodes.contains_key(k) ==>
            nodes[k].num_active_children == active_children(nodes,k).len()
    }
}

pub open spec fn built_from(tree: TreeStructure, root: JobId, rows: Seq<RecoveredRow>) -> bool {
    &&& tree.root() == root
    &&& counted(tree.table(), rows, rows.len() as int)
    &&& row_exact(tree.table(), rows)
}

proof fn describe_domain(rows: Seq<RecoveredRow>)
    ensures descriptions(rows).dom() == row_ids(rows).to_set(),
        row_ids(rows).no_duplicates() ==> forall|i:int| 0 <= i < rows.len() ==>
            descriptions(rows)[#[trigger] rows[i].row_id()] == rows[i].base_node(),
    decreases rows.len(),
{
    if rows.len() > 0 {
        let pre = rows.drop_last(); let r = rows.last();
        assert(row_ids(rows) =~= row_ids(pre).push(r.row_id()));
        assert(row_ids(pre) =~= row_ids(rows).drop_last());
        row_ids(pre).lemma_push_to_set_commute(r.row_id());
        describe_domain(pre);
        assert(descriptions(rows).dom() =~= row_ids(rows).to_set());
        if row_ids(rows).no_duplicates() {
            assert(row_ids(pre).no_duplicates());
            assert forall|i:int| 0 <= i < rows.len() implies
                descriptions(rows)[#[trigger] rows[i].row_id()] == rows[i].base_node() by {
                if i < pre.len() {
                    assert(row_ids(rows)[i] != row_ids(rows).last());
                    assert(pre[i] == rows[i]);
                }
            }
        }
    } else { assert(descriptions(rows).dom() =~= row_ids(rows).to_set()); }
}

proof fn active_ids(rows: Seq<RecoveredRow>, parent: JobId)
    requires row_ids(rows).no_duplicates(),
    ensures row_ids(active_rows(rows,parent)).no_duplicates(),
        row_ids(active_rows(rows,parent)).to_set().subset_of(row_ids(rows).to_set()),
    decreases rows.len(),
{
    if rows.len() > 0 {
        let pre = rows.drop_last(); let r = rows.last();
        assert(row_ids(rows) =~= row_ids(pre).push(r.row_id()));
        assert(row_ids(pre) =~= row_ids(rows).drop_last());
        assert(row_ids(pre).no_duplicates());
        assert(!row_ids(pre).contains(r.row_id())) by {
            if row_ids(pre).contains(r.row_id()) {
                let i = row_ids(pre).index_of(r.row_id());
                assert(0 <= i < pre.len() && row_ids(rows)[i] == row_ids(rows).last());
                assert(i != rows.len()-1);
            }
        }
        active_ids(pre,parent);
        let a = active_rows(pre,parent);
        assert(pre.push(r) =~= rows);
        pre.lemma_filter_push(r, |row: RecoveredRow| row.base_node().parent == Some(parent)
            && !(row.base_node().state is CleanupReady));
        if r.base_node().parent == Some(parent) && !(r.base_node().state is CleanupReady) {
            assert(row_ids(active_rows(rows,parent)) =~= row_ids(a).push(r.row_id()));
            assert(!row_ids(a).to_set().contains(r.row_id()));
            row_ids(a).lemma_push_to_set_commute(r.row_id());
        }
        row_ids(pre).lemma_push_to_set_commute(r.row_id());
    } else { reveal(Seq::filter); }
}

proof fn recover_cardinality(nodes: Map<JobId,TreeNode>, rows: Seq<RecoveredRow>)
    requires counted(nodes, rows, rows.len() as int),
    ensures row_exact(nodes, rows),
{
    describe_domain(rows);
    if !row_ids(rows).no_duplicates() { return; }
    assert forall|i:int| 0 <= i < rows.len() implies {
        let n = nodes[#[trigger] rows[i].row_id()];
        (TreeNode {num_active_children:0, ..n}) == rows[i].base_node()
    } by {
        assert(row_ids(rows).contains(row_ids(rows)[i]));
        assert(nodes.contains_key(rows[i].row_id()));
    }
    assert forall|p:JobId| #[trigger] nodes.contains_key(p) implies
        nodes[p].num_active_children == active_children(nodes,p).len() by {
        let a = active_rows(rows,p);
        let pred = |r: RecoveredRow| r.base_node().parent == Some(p)
            && !(r.base_node().state is CleanupReady);
        assert(rows.take(rows.len() as int) =~= rows);
        assert(a.len() == active_count(rows,p,rows.len() as int));
        active_ids(rows,p);
        row_ids(a).unique_seq_to_set();
        assert forall|k:JobId| #[trigger] active_children(nodes,p).contains(k)
            == row_ids(a).to_set().contains(k) by {
            if active_children(nodes,p).contains(k) {
                assert(row_ids(rows).to_set().contains(k));
                let i = row_ids(rows).index_of(k);
                assert(0 <= i < rows.len() && rows[i].row_id() == k);
                rows.lemma_filter_contains(pred,i);
                let j = a.index_of(rows[i]);
                assert(0 <= j < a.len() && row_ids(a)[j] == k);
            }
            if row_ids(a).to_set().contains(k) {
                let j = row_ids(a).index_of(k);
                assert(0 <= j < a.len() && a[j].row_id() == k);
                rows.lemma_filter_pred(pred,j);
                assert(a.contains(a[j]));
                rows.lemma_filter_contains_rev(pred,a[j]);
                let i = rows.index_of(a[j]);
                assert(0 <= i < rows.len() && rows[i].row_id() == k);
                assert(nodes.contains_key(k));
            }
        }
        assert(active_children(nodes,p) =~= row_ids(a).to_set());
    }
}

proof fn descriptions_are_zero(rows: Seq<RecoveredRow>)
    ensures forall|k:JobId| #[trigger] descriptions(rows).contains_key(k)
        ==> descriptions(rows)[k].num_active_children == 0,
    decreases rows.len(),
{
    if rows.len() > 0 { descriptions_are_zero(rows.drop_last()); }
}

proof fn count_step(before: Map<JobId, TreeNode>, after: Map<JobId, TreeNode>,
    rows: Seq<RecoveredRow>, i: int)
    requires 0 <= i < rows.len(), counted(before, rows, i),
        after == match rows[i].base_node().parent {
            Some(id) if !(rows[i].base_node().state is CleanupReady) && before.contains_key(id) =>
                before.insert(id, TreeNode { num_active_children:
                    (before[id].num_active_children + 1) as usize, ..before[id] }),
            _ => before,
        },
        rows.len() <= usize::MAX,
    ensures counted(after, rows, i + 1),
{
    let base = descriptions(rows);
    rows.lemma_take_succ_push(i);
    assert(after.dom() =~= before.dom());
    assert forall|k:JobId| #[trigger] after.contains_key(k) implies {
        &&& after[k].num_active_children == active_count(rows, k, i+1)
        &&& (TreeNode { num_active_children: 0, ..after[k] }) == base[k]
    } by {
        assert(before.contains_key(k));
        let active = |r: RecoveredRow| r.base_node().parent == Some(k)
            && !(r.base_node().state is CleanupReady);
        rows.take(i).lemma_filter_len(active);
        rows.take(i).lemma_filter_push(rows[i], active);
        assert(active_count(rows,k,i) <= i);
    }
}

/// Each recursive step uses a strictly smaller parent ID, even if other links form a cycle.
pub open spec fn parent_depth(table: Map<JobId, TreeNode>, id: JobId) -> nat
    decreases id.number(),
{
    if !table.contains_key(id) { 0 } else {
        match table[id].parent {
            None => 0,
            Some(p) if p.number() < id.number() && table.contains_key(p) => {
                1 + parent_depth(table, p)
            },
            Some(_) => 1,
        }
    }
}

/// Each hop to a loaded parent decreases its ID. The walk visits at most the resident jobs.
proof fn depth_bound(table: Map<JobId, TreeNode>, id: JobId)
    requires table.dom().finite(),
    ensures
        parent_depth(table, id) <= table.dom().filter(|k: JobId| k.number() <= id.number()).len(),
        parent_depth(table, id) <= table.dom().len(),
    decreases id.number(),
{
    let below = table.dom().filter(|k: JobId| k.number() <= id.number());
    vstd::set_lib::lemma_set_subset_finite(table.dom(), below);
    vstd::set_lib::lemma_len_subset(below, table.dom());
    if table.contains_key(id) {
        assert(below.contains(id));
        assert(below.len() > 0);
        if let Some(p) = table[id].parent {
            if table.contains_key(p) && p.number() < id.number() {
                depth_bound(table,p);
                let lower = table.dom().filter(|k: JobId| k.number() <= p.number());
                assert(lower.subset_of(below));
                lower.lemma_subset_not_in_lt(below,id);
            }
        }
    }
}

/// A loaded path starts at a root and follows recorded parent links in increasing ID order.
pub open spec fn loaded_path(table: Map<JobId, TreeNode>, path: Seq<JobId>) -> bool {
    &&& path.len() > 0
    &&& table[path[0]].parent.is_none()
    &&& forall|i:int| 0 <= i < path.len() ==> table.contains_key(#[trigger] path[i])
    &&& forall|i:int| 0 < i < path.len() ==> {
        &&& table[#[trigger] path[i]].parent == Some(path[i-1])
        &&& path[i-1].number() < path[i].number()
    }
}

/// Computes the actual edge count when every ancestor is loaded, as for a registering child.
pub proof fn depth_on_path(table: Map<JobId,TreeNode>, path: Seq<JobId>)
    requires loaded_path(table, path),
    ensures parent_depth(table, path.last()) == path.len() - 1,
    decreases path.len(),
{
    let i = path.len() - 1;
    assert(table.contains_key(path[i]));
    if i > 0 {
        let prefix = path.drop_last();
        assert(prefix.last() == path[i-1]);
        assert forall|j:int| 0 < j < prefix.len() implies {
            &&& table[#[trigger] prefix[j]].parent == Some(prefix[j-1])
            &&& prefix[j-1].number() < prefix[j].number()
        } by {
            assert(prefix[j-1] == path[j-1]);
            assert(prefix[j] == path[j]);
        }
        depth_on_path(table, prefix);
    }
}

pub open spec fn ordered_rows<J>(rows: Seq<(RecoveredRow,J)>) -> bool {
    forall|i:int,j:int| 0 <= i < j < rows.len() ==> {
        let a = #[trigger] rows[i].0; let b = #[trigger] rows[j].0;
        a.tree_root().number() < b.tree_root().number() ||
            (a.tree_root() == b.tree_root()
                            && a.row_id().number() <= b.row_id().number())
    }
}

pub open spec fn flattened<J>(trees: Seq<RecoveredTree<J>>) -> Seq<(RecoveredRow,J)> {
    trees.map_values(|t: RecoveredTree<J>| t.entries()).flatten()
}

pub open spec fn tree_ok<J>(t: RecoveredTree<J>) -> bool {
    &&& t.entries().len() > 0
    &&& forall|j:int| 0 <= j < t.entries().len() ==> #[trigger] t.entries()[j].0.tree_root()
        == t.tree_root()
}

pub open spec fn homogeneous<J>(trees: Seq<RecoveredTree<J>>) -> bool {
    forall|k:int| 0 <= k < trees.len() ==> tree_ok(#[trigger] trees[k])
}

pub open spec fn ordered_trees<J>(trees: Seq<RecoveredTree<J>>) -> bool {
    &&& forall|i:int,j:int| 0 <= i < j < trees.len() ==>
        #[trigger] trees[i].tree_root().number() < #[trigger] trees[j].tree_root().number()
    &&& forall|i:int| 0 <= i < trees.len() ==> ordered_rows(#[trigger] trees[i].entries())
}

pub open spec fn grouped_prefix<J>(done: Seq<RecoveredTree<J>>, current: Option<RecoveredTree<J>>,
    rows: Seq<(RecoveredRow,J)>) -> bool {
    &&& homogeneous(done)
    &&& match current {
        Some(t) => tree_ok(t) && flattened(done) + t.entries() == rows,
        None => done.len() == 0 && rows.len() == 0,
    }
}

pub open spec fn ordered_prefix<J>(done: Seq<RecoveredTree<J>>, current: Option<RecoveredTree<J>>)
    -> bool
{
    &&& ordered_trees(done)
    &&& match current {
        Some(t) => ordered_rows(t.entries()) &&
            forall|i:int| 0 <= i < done.len() ==> (#[trigger] done[i]).tree_root().number()
                < t.tree_root().number(),
        None => true,
    }
}

proof fn flatten_push<J>(done: Seq<RecoveredTree<J>>, t: RecoveredTree<J>)
    ensures flattened(done.push(t)) == flattened(done) + t.entries(),
{
    let parts = done.map_values(|t: RecoveredTree<J>| t.entries());
    assert(done.push(t).map_values(|t: RecoveredTree<J>| t.entries()) =~= parts.push(t.entries()));
    parts.lemma_flatten_push(t.entries());
}

proof fn group_step<J>(old_done: Seq<RecoveredTree<J>>, before: Option<RecoveredTree<J>>,
    done: Seq<RecoveredTree<J>>, current: Option<RecoveredTree<J>>, pre: Seq<(RecoveredRow,J)>,
    pair: (RecoveredRow,J))
    requires grouped_prefix(old_done,before,pre), current is Some,
        current->Some_0.tree_root() == pair.0.tree_root(),
        match before {
            Some(t) if t.tree_root() == pair.0.tree_root() =>
                done == old_done && current->Some_0.entries() == t.entries().push(pair),
            Some(t) => done == old_done.push(t) && current->Some_0.entries() == seq![pair],
            None => done == old_done && current->Some_0.entries() == seq![pair],
        },
    ensures grouped_prefix(done,current,pre.push(pair)),
        ordered_rows(pre.push(pair)) && ordered_prefix(old_done,before)
            ==> ordered_prefix(done,current),
{
    let t = current->Some_0;
    if before is None {
        assert(flattened(old_done) =~= Seq::empty());
        assert(flattened(done) + t.entries() =~= pre.push(pair));
    }
    if let Some(prior) = before {
        assert(pre.last() == prior.entries().last());
        assert(prior.entries().last().0.tree_root() == prior.tree_root());
        if prior.tree_root() == pair.0.tree_root() {
            assert(flattened(done) + t.entries() =~= pre.push(pair));
            if ordered_rows(pre.push(pair)) {
                assert forall|i:int,j:int| 0 <= i < j < t.entries().len() implies {
                    let a = #[trigger] t.entries()[i].0; let b = #[trigger] t.entries()[j].0;
                    a.tree_root().number() < b.tree_root().number() ||
                        (a.tree_root() == b.tree_root()
                            && a.row_id().number() <= b.row_id().number())
                } by {
                    let full = pre.push(pair); let offset = flattened(done).len();
                    assert(full[offset+i] == t.entries()[i]);
                    assert(full[offset+j] == t.entries()[j]);
                }
            }
        } else {
            flatten_push(old_done,prior);
            assert(homogeneous(done));
            assert(tree_ok(t));
            assert(flattened(done) + t.entries() =~= pre.push(pair));
            if ordered_rows(pre.push(pair)) {
                assert(pre.push(pair)[pre.len()-1] == prior.entries().last());
                assert(pre.push(pair)[pre.len() as int] == pair);
                assert(prior.tree_root().number() < pair.0.tree_root().number());
            }
        }
    }
}
}
