//! Linear completion permits for the regular tasks of one job.

use std::sync::Arc;

#[cfg(verus_keep_ghost)]
use spider_core::task::TaskState;
use vstd::atomic_ghost::AtomicInvariantPredicate;
use vstd::atomic_ghost::AtomicUsize;
use vstd::atomic_ghost::atomic_with_ghost;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
use vstd::prelude::*;
use vstd::resource::Loc;
use vstd::resource::map::GhostMapAuth;
use vstd::resource::map::GhostPointsTo;
use vstd::resource::map::GhostSubmap;
#[cfg(verus_keep_ghost)]
use vstd::set_lib::lemma_int_range;
#[cfg(verus_keep_ghost)]
use vstd::set_lib::set_int_range;

use super::completion::AfterTaskSuccess;
use super::completion::after_task_success;
use super::lifecycle::TaskLifecycle;
use super::lifecycle::{self};

verus! {

/// `pending` contains the task indices whose success has not reached the atomic decrement. `ranks`
/// reserves a distinct returned count for each decrement still to come.
tracked struct Accounting {
    _pending: GhostMapAuth<int, ()>,
    _ranks: GhostSubmap<int, ()>,
    ghost _retired: Seq<int>,
}

struct Counts;

impl AtomicInvariantPredicate<(Loc, Loc, usize), usize, Accounting> for Counts {
    closed spec fn atomic_inv(ids: (Loc, Loc, usize), count: usize, g: Accounting) -> bool {
        &&& g._pending.id() == ids.0
        &&& g._ranks.id() == ids.1
        &&& g._pending.dom().subset_of(set_int_range(0, ids.2 as int))
        &&& g._pending.dom().finite()
        &&& g._pending.dom().len() == count
        &&& count <= ids.2
        &&& g._retired.len() + count == ids.2
        &&& g._retired.no_duplicates()
        &&& g._retired.to_set() == set_int_range(0, ids.2 as int).difference(g._pending.dom())
        &&& g._ranks.dom() == set_int_range(0, count as int)
    }
}

pub(super) struct CompletionCounter {
    atomic: AtomicUsize<(Loc, Loc, usize), Accounting, Counts>,
}

impl CompletionCounter {
    closed spec fn task_id(&self) -> Loc { self.atomic.constant().0 }
    closed spec fn rank_id(&self) -> Loc { self.atomic.constant().1 }
    closed spec fn size(&self) -> usize { self.atomic.constant().2 }

    #[cfg(test)]
    pub(super) fn remaining(&self) -> usize
        requires self.atomic.well_formed(),
    {
        atomic_with_ghost!(&self.atomic => load(); ghost _g => {})
    }
}

/// Issues each task's permit in reverse task-index order, as storage builds its TCBs.
pub(super) struct TaskPermits {
    counter: Arc<CompletionCounter>,
    next: usize,
    _unissued: Tracked<GhostSubmap<int, ()>>,
}

impl TaskPermits {
    pub(super) closed spec fn valid(&self) -> bool {
        &&& self.counter.atomic.well_formed()
        &&& self.next <= self.counter.size()
        &&& self._unissued@.id() == self.counter.task_id()
        &&& self._unissued@.dom() == set_int_range(0, self.next as int)
    }

    pub(super) closed spec fn size(&self) -> usize { self.counter.size() }
    pub(super) closed spec fn ranks(&self) -> Loc { self.counter.rank_id() }
    pub(super) closed spec fn len(&self) -> usize { self.next }
    pub(super) closed spec fn id(&self) -> Loc { self.counter.task_id() }

    pub(super) fn new(n: usize) -> (p: Self)
        ensures p.valid(), p.len() == n, p.size() == n,
    {
        let ghost indices = set_int_range(0, n as int);
        let tracked (pending, unissued) = GhostMapAuth::<int, ()>::new(indices.mk_map(|_index| ()));
        let tracked (_authority, ranks) = GhostMapAuth::<int, ()>::new(indices.mk_map(|_index| ()));
        proof {
            lemma_int_range(0, n as int);
            assert(Seq::<int>::empty().to_set() =~= indices.difference(indices));
        }
        let atomic = AtomicUsize::new(
            Ghost((pending.id(), ranks.id(), n)), n,
            Tracked(Accounting { _pending: pending, _ranks: ranks, _retired: Seq::empty() }),
        );
        Self {
            counter: Arc::new(CompletionCounter { atomic }),
            next: n,
            _unissued: Tracked(unissued),
        }
    }

    pub(super) fn next(&mut self) -> (r: Option<(usize, TaskPermit)>)
        requires old(self).valid(),
        ensures
            final(self).valid(), final(self).id() == old(self).id(),
            final(self).size() == old(self).size(), final(self).ranks() == old(self).ranks(),
            match r {
                Some((i, token)) => {
                    &&& final(self).len() + 1 == old(self).len()
                    &&& i == final(self).len()
                    &&& token.token().valid() && token.token().task() == i
                    &&& token.token().id() == old(self).id()
                    &&& token.token().size() == old(self).size()
                    &&& token.token().ranks() == old(self).ranks()
                },
                None => old(self).len() == 0 && final(self).len() == 0,
            },
    {
        if self.next == 0 { return None; }
        self.next -= 1;
        let tracked point = self._unissued.borrow_mut().split_points_to(self.next as int);
        proof {
            assert(self._unissued@.dom() =~= set_int_range(0, self.next as int));
        }
        Some((self.next, TaskPermit(CompletionToken {
            counter: Arc::clone(&self.counter), point: Tracked(point),
        })))
    }

    #[cfg(test)]
    pub(super) fn into_counter(self) -> Arc<CompletionCounter> { self.counter }
}

/// A freshly issued permit can only be installed in an initial task lifecycle.
pub(super) struct TaskPermit(CompletionToken);

impl TaskPermit {
    pub(super) closed spec fn token(&self) -> CompletionToken { self.0 }

    pub(super) fn bind(self, parents: usize, limit: usize, retries: usize)
        -> (task: TaskLifecycle<CompletionToken>)
        ensures task.valid(), task.permit() == Some(self.token()),
            task.live().is_empty(), task.unfinished() == parents,
            task.phase() == if parents == 0 { TaskState::Ready } else { TaskState::Pending },
    {
        lifecycle::new(parents, limit, retries, self.0)
    }
}

/// A regular task's single-use permission to decrement its own job's counter.
pub(super) struct CompletionToken {
    counter: Arc<CompletionCounter>,
    point: Tracked<GhostPointsTo<int, ()>>,
}

impl CompletionToken {
    pub(super) closed spec fn valid(&self) -> bool {
        self.counter.atomic.well_formed() && self.point@.id() == self.counter.task_id()
    }

    pub(super) closed spec fn id(&self) -> Loc { self.point@.id() }
    pub(super) closed spec fn size(&self) -> usize { self.counter.size() }
    pub(super) closed spec fn task(&self) -> int { self.point@.key() }
    pub(super) closed spec fn ranks(&self) -> Loc { self.counter.rank_id() }

}

/// A successful regular task whose output writes have completed.
pub(super) struct WrittenOutputs(CompletionToken);

impl WrittenOutputs {
    pub(super) closed spec fn token(&self) -> CompletionToken { self.0 }
}

/// A failed output write cannot release the task's completion permit.
pub(super) async fn after_outputs<ErrorType>(
    token: CompletionToken,
    writes: impl Future<Output = Result<(), ErrorType>>,
) -> (r: Result<WrittenOutputs, ErrorType>)
    ensures writes.awaited(),
        match (writes@, r) {
            (Ok(()), Ok(written)) => written.token() == token,
            (Err(err), Err(returned)) => err == returned,
            _ => false,
        },
{
    writes.await?;
    Ok(WrittenOutputs(token))
}

/// A successful task whose output writes and prepared-child handoff have completed.
pub(super) struct StoredChildren(CompletionToken);

impl StoredChildren {
    pub(super) closed spec fn token(self) -> CompletionToken { self.0 }
}

/// Stores the exact children released by applying the report's admitted charge. Reports without
/// children leave no prepared children. The output receipt is consumed before successor updates.
pub(super) fn store_children<Child, Prepared>(
    written: WrittenOutputs, prepared: Option<Prepared>, slot: &mut Vec<Child>,
    apply: impl FnOnce(Prepared) -> Vec<Child>,
) -> (receipt: StoredChildren)
    requires prepared matches Some(p) ==> apply.requires((p,)),
    ensures receipt.token() == written.token(),
        match prepared {
            Some(p) => apply.ensures((p,), *final(slot)),
            None => final(slot).len() == 0,
        },
{
    if let Some(prepared) = prepared {
        *slot = apply(prepared);
    } else {
        slot.clear();
    }
    StoredChildren(written.0)
}

/// An accepted task with its outputs written and successor notifications completed.
pub(super) struct CompletedEffects {
    token: CompletionToken,
    ready: Vec<usize>,
}

/// Releases the permit and the exact ready list produced by the successor updates.
pub(super) async fn after_successors<ErrorType>(
    stored: StoredChildren,
    successors: impl Future<Output = Result<Vec<usize>, ErrorType>>,
) -> (r: Result<CompletedEffects, ErrorType>)
    ensures successors.awaited(),
        match (successors@, r) {
            (Ok(indices), Ok(done)) => done.ready() == indices@ && done.token() == stored.token(),
            (Err(err), Err(returned)) => err == returned,
            _ => false,
        },
{
    Ok(CompletedEffects { token: stored.0, ready: successors.await? })
}

impl CompletedEffects {
    pub(super) closed spec fn token(&self) -> CompletionToken { self.token }
    pub(super) closed spec fn ready(&self) -> Seq<usize> { self.ready@ }

    /// TCB tests inspect notifications without running a job reporter.
    #[cfg(test)]
    pub(super) fn into_ready(self) -> (v: Vec<usize>)
        ensures v@ == self.ready(),
    { self.ready }

    /// Decrements once for this task and chooses the action at the atomic linearization point.
    pub(super) fn finish(self) -> (report: CompletionReport)
        requires self.token().valid(),
        ensures
            report.ranks() == self.token().ranks(), report.size() == self.token().size(),
            report.valid(), report.ready() == self.ready(),
            report.retired().last() == self.token().task(),
            report.retired().no_duplicates(),
            report.retired().len() + report.remaining() == report.size(),
            report.retired().to_set() ==
                set_int_range(0, report.size() as int).difference(report.pending()),
            report.last() ==> report.retired().to_set() == set_int_range(0, report.size() as int),
            !report.pending().contains(self.token().task()),
            report.remaining() == report.pending().len(),
            (report.decision() is CollectOutputs) ==
                (report.pending().is_empty() && self.ready().len() == 0),
            (report.decision() is ReadyTasksAfterCompletion) ==
                (report.pending().is_empty() && self.ready().len() > 0),
            (report.decision() is PublishReadyTasks) ==
                (!report.pending().is_empty() && self.ready().len() > 0),
            (report.decision() is WaitForTasks) ==
                (!report.pending().is_empty() && self.ready().len() == 0),
    {
        let CompletionToken { counter: owner, point: Tracked(point) } = self.token;
        let tracked rank;
        let ghost pending;
        let ghost retired;
        let previous = atomic_with_ghost!(
            &owner.atomic => fetch_sub(1);
            update prev -> next;
            returning ret;
            ghost g => {
                point.agree(&g._pending);
                assert(g._pending.dom().contains(point.key()));
                assert(g._pending.dom().len() > 0);
                let task = point.key();
                let before = g._retired;
                assert(!before.to_set().contains(task));
                assert(!before.contains(task));
                g._pending.delete_points_to(point);
                g._retired = before.push(task);
                before.lemma_push_to_set_commute(task);
                assert(g._retired.to_set() =~=
                    set_int_range(0, owner.size() as int).difference(g._pending.dom()));
                retired = g._retired;
                rank = g._ranks.split_points_to(next as int);
                assert(g._ranks.dom() =~= set_int_range(0, next as int));
                pending = g._pending.dom();
            }
        );
        CompletionReport {
            action: after_task_success(previous, !self.ready.is_empty()),
            ready: self.ready,
            _rank: Tracked(rank),
            _pending: Ghost(pending),
            _retired: Ghost(retired),
            _size: Ghost(owner.size()),
        }
    }
}

/// The action and the proof of its unique position in this job's atomic modification order.
pub(super) struct CompletionReport {
    action: AfterTaskSuccess,
    ready: Vec<usize>,
    _rank: Tracked<GhostPointsTo<int, ()>>,
    _pending: Ghost<Set<int>>,
    _retired: Ghost<Seq<int>>,
    _size: Ghost<usize>,
}

impl CompletionReport {
    pub(super) closed spec fn decision(&self) -> AfterTaskSuccess { self.action }

    pub(super) closed spec fn ready(&self) -> Seq<usize> { self.ready@ }

    pub(super) fn into_parts(self) -> (parts: (AfterTaskSuccess, Vec<usize>))
        ensures parts.0 == self.decision(), parts.1@ == self.ready(),
    { (self.action, self.ready) }

    pub(super) closed spec fn size(&self) -> usize { self._size@ }
    pub(super) closed spec fn remaining(&self) -> int { self._rank@.key() }
    pub(super) closed spec fn ranks(&self) -> Loc { self._rank@.id() }
    pub(super) closed spec fn retired(&self) -> Seq<int> { self._retired@ }
    pub(super) closed spec fn pending(&self) -> Set<int> { self._pending@ }

    pub(super) closed spec fn last(&self) -> bool {
        self.action is CollectOutputs || self.action is ReadyTasksAfterCompletion
    }

    pub(super) open spec fn valid(&self) -> bool {
        &&& self.last() == (self.remaining() == 0)
        &&& 0 <= self.remaining() < self.size()
    }

    pub(super) proof fn into_rank(tracked self) -> (tracked point: GhostPointsTo<int, ()>)
        ensures point.id() == self.ranks(), point.key() == self.remaining(),
    { self._rank.get() }

    /// Two reports from one counter cannot both have observed the final decrement.
    pub(super) proof fn distinct(tracked a: &mut Self, tracked b: &Self)
        requires old(a).valid(), b.valid(), old(a).ranks() == b.ranks(),
        ensures old(a).remaining() != b.remaining(), !(old(a).last() && b.last()),
    {
        a._rank.borrow_mut().disjoint(b._rank.borrow());
    }
}

}
