//! Graph-wide predecessor counts, including reports partway through the real child-handle list.

use vstd::prelude::*;

use super::lifecycle::TaskLifecycle;
use super::task_graph_nodes::{Task, consistent, indexed};

verus! {

/// A cursor counts the child notifications whose `finish_parent` decrement has occurred, even if
/// the report then returns an error. Only one success can start a parent traversal.
spec fn waiting(graph: Seq<Task>, cursors: Seq<nat>, child: int) -> Set<usize> {
    graph[child].parents().to_set().filter(|p: usize|
        !graph[p as int].children().take(cursors[p as int] as int).contains(child as usize))
}

spec fn accounted<P>(graph: Seq<Task>, states: Seq<TaskLifecycle<P>>, cursors: Seq<nat>) -> bool {
    &&& consistent(graph)
    &&& graph.len() == states.len() == cursors.len()
    &&& forall|i: int| 0 <= i < graph.len() ==> #[trigger] cursors[i] <= graph[i].children().len()
    &&& forall|i: int| 0 <= i < graph.len() ==>
        #[trigger] states[i].unfinished() == waiting(graph, cursors, i).len()
}

/// The constructors initialize each lifecycle from its submitted node's distinct parent list.
proof fn initial<P>(graph: Seq<Task>, states: Seq<TaskLifecycle<P>>)
    requires consistent(graph), graph.len() == states.len(),
        forall|c: int| 0 <= c < graph.len() ==>
            #[trigger] states[c].unfinished() == graph[c].parents().len(),
    ensures accounted(graph, states, Seq::<nat>::new(graph.len(), |_i| 0)),
{
    let zeros = Seq::<nat>::new(graph.len(), |_i| 0);
    assert forall|c: int| 0 <= c < graph.len() implies
        #[trigger] states[c].unfinished() == waiting(graph, zeros, c).len() by {
        assert(zeros[c] == 0);
        assert(indexed(graph[c], c, graph.len()));
        assert(waiting(graph, zeros, c) =~= graph[c].parents().to_set());
        graph[c].parents().unique_seq_to_set();
    }
}

/// A task operation other than parent notification preserves the relation at every node.
proof fn other_operation<P>(graph: Seq<Task>, states: Seq<TaskLifecycle<P>>, cursors: Seq<nat>,
    i: int, after: TaskLifecycle<P>, accepted: bool)
    requires accounted(graph, states, cursors), 0 <= i < states.len(),
        after.instance_step(states[i], accepted),
    ensures accounted(graph, states.update(i, after), cursors),
{
}

/// Any parent may advance its own traversal by one edge. This includes interleavings of sibling
/// reports and reports that stop mid-traversal. The precondition on `after` is the actual
/// `finish_parent` counter postcondition, not a claim that this is a fresh notification.
proof fn next_edge<P>(graph: Seq<Task>, states: Seq<TaskLifecycle<P>>, cursors: Seq<nat>,
    parent: int, child: int, after: TaskLifecycle<P>)
    requires accounted(graph, states, cursors), 0 <= parent < graph.len(),
        cursors[parent] < graph[parent].children().len(),
        child == graph[parent].children()[cursors[parent] as int],
        after.unfinished() == (if states[child].unfinished() == 0 { 0int }
            else { states[child].unfinished() - 1 }),
    ensures
        states[child].unfinished() > 0,
        accounted(graph, states.update(child, after),
            cursors.update(parent, (cursors[parent] + 1) as nat)),
{
    let pos = cursors[parent] as int;
    let children = graph[parent].children();
    let advanced = cursors.update(parent, (pos + 1) as nat);
    assert(indexed(graph[parent], parent, graph.len()));
    assert(children.contains(child as usize));
    assert(graph[child].parents().contains(parent as usize));
    assert(!children.take(pos).contains(child as usize));
    children.lemma_take_succ_push(pos);
    assert(parent < child < graph.len());
    assert(waiting(graph, cursors, child).contains(parent as usize));
    vstd::seq_lib::seq_to_set_is_finite(graph[child].parents());
    vstd::set_lib::lemma_set_subset_finite(graph[child].parents().to_set(),
        waiting(graph, cursors, child));
    assert(waiting(graph, cursors, child).len() > 0);
    assert(states[child].unfinished() == waiting(graph, cursors, child).len());
    assert forall|c: int| 0 <= c < graph.len() implies
        #[trigger] states.update(child, after)[c].unfinished()
            == waiting(graph, advanced, c).len() by {
        assert(cursors[c] <= graph[c].children().len());
        assert(states[c].unfinished() == waiting(graph, cursors, c).len());
        assert(advanced[c] <= graph[c].children().len());
        vstd::seq_lib::lemma_seq_contains_after_push(
            children.take(pos), child as usize, c as usize,
        );
        if c == child {
            assert(waiting(graph, advanced, c)
                =~= waiting(graph, cursors, c).remove(parent as usize));
        } else {
            assert(waiting(graph, advanced, c) =~= waiting(graph, cursors, c));
        }
    }
}

/// At quiescence every successful parent's report has visited all of its children. Only then does
/// the live counter equal the number of predecessors that have not succeeded.
proof fn drained<P>(graph: Seq<Task>, states: Seq<TaskLifecycle<P>>, cursors: Seq<nat>, child: int)
    requires accounted(graph, states, cursors), 0 <= child < graph.len(),
        forall|p: int| 0 <= p < graph.len() ==> #[trigger] cursors[p] ==
            (if states[p].phase() is Succeeded { graph[p].children().len() } else { 0 }),
    ensures states[child].unfinished() == graph[child].parents().to_set().filter(
        |p: usize| !(states[p as int].phase() is Succeeded)).len(),
{
    let parents = graph[child].parents().to_set();
    assert(indexed(graph[child], child, graph.len()));
    assert(waiting(graph, cursors, child) =~= parents.filter(
        |p: usize| !(states[p as int].phase() is Succeeded))) by {
        assert forall|p: usize| parents.contains(p) implies {
            (#[trigger] graph[p as int].children().take(cursors[p as int] as int)
                .contains(child as usize))
                == (states[p as int].phase() is Succeeded)
        } by {
            assert(graph[child].parents().contains(p));
            assert(p < child);
            assert(graph[(child as usize) as int].parents().contains(p));
            assert(graph[p as int].children().contains(child as usize));
            if states[p as int].phase() is Succeeded {
                assert(graph[p as int].children().take(cursors[p as int] as int)
                    =~= graph[p as int].children());
            }
        }
    }
}

}
