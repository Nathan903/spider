//! Verified regular-task completion counting.

use std::sync::Arc;

use vstd::atomic_ghost::AtomicInvariantPredicate;
use vstd::atomic_ghost::AtomicUsize;
use vstd::atomic_ghost::atomic_with_ghost;
#[cfg(not(verus_only))]
use vstd::pcm::Loc;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::resource::Loc;
#[cfg(verus_only)]
use vstd::resource::map::GhostMapAuth;
#[cfg(verus_only)]
use vstd::resource::map::GhostPointsTo;
#[cfg(not(verus_only))]
use vstd::tokens::map::GhostMapAuth;
#[cfg(not(verus_only))]
use vstd::tokens::map::GhostPointsTo;

verus! {

broadcast use vstd::map::group_map_axioms;

/// Relates the executable counter to the authoritative set of unfinished tasks.
struct CounterPredicate;

#[cfg_attr(not(verus_only), allow(dead_code))]
tracked struct Ledger {
    // A key is a regular task ID whose job decrement is outstanding. It can
    // remain here after the task state changes to Succeeded. The unit value
    // carries no information beyond membership.
    auth: GhostMapAuth<usize, ()>,
    // Append once per transition to zero. Using a sequence would expose a
    // second transition even if it tried to append the same task ID again.
    ghost zeros: Seq<usize>,
}

impl AtomicInvariantPredicate<(usize, Loc), usize, Ledger> for CounterPredicate {
    closed spec fn atomic_inv(constant: (usize, Loc), value: usize, ledger: Ledger) -> bool {
        &&& ledger.auth.id() == constant.1
        &&& ledger.auth.dom().finite()
        &&& ledger.auth.dom().len() == value
        &&& value <= constant.0
        &&& forall|task: usize| ledger.auth.dom().contains(task) ==> task < constant.0
        &&& ledger.zeros.len() == (if constant.0 > 0 && value == 0 { 1int } else { 0int })
    }
}

/// The initialized task IDs are exactly 0 through n-1. This construction is
/// proof-only. Split the resulting map into tokens as the executable loop runs.
spec fn task_ids(n: usize) -> Set<usize> { Set::new(|i: usize| i < n) }

proof fn task_ids_len(n: usize)
    ensures task_ids(n).finite(), task_ids(n).len() == n,
    decreases n,
{
    if n == 0 {
        assert(task_ids(n) =~= Set::empty());
    } else {
        let last = (n - 1) as usize;
        task_ids_len(last);
        assert(task_ids(n) =~= task_ids(last).insert(last));
    }
}

/// An atomic count backed by linear authority for each unfinished regular task.
///
/// The atomic invariant equates the executable value with the cardinality of the authoritative
/// unfinished-task map. A decrement requires and consumes the corresponding task's token, which
/// proves that the value is positive before subtraction. Therefore the count cannot underflow, and
/// only the final token can produce a remaining count of zero.
pub struct CompletionCounter {
    atomic: AtomicUsize<(usize, Loc), Ledger, CounterPredicate>,
}

impl CompletionCounter {
    /// The mathematical initial number of regular tasks.
    pub closed spec fn num_tasks_spec(&self) -> usize {
        self.atomic.constant().0
    }

    /// The mathematical identity shared by the counter and its completion tokens.
    pub closed spec fn id_spec(&self) -> Loc {
        self.atomic.constant().1
    }

    /// Whether the executable value equals the cardinality of the authoritative unfinished-task
    /// map.
    pub closed spec fn invariant(&self) -> bool {
        self.atomic.well_formed()
    }

    /// Creates a shared counter and one completion token for each regular task.
    ///
    /// Every token retains the counter that created it. This prevents ordinary Rust callers from
    /// applying a valid token to a different counter, where Verus preconditions are not checked.
    ///
    /// # Returns
    ///
    /// The initialized counter and its completion tokens.
    #[must_use]
    pub fn new(num_tasks: usize) -> (result: (Arc<Self>, Vec<CompletionToken>))
        ensures
            result.0.invariant(),
            result.0.num_tasks_spec() == num_tasks,
            result.1@.len() == num_tasks,
            forall|i: int| 0 <= i < result.1@.len() ==> {
                &&& (#[trigger] result.1@[i]).invariant()
                &&& result.1@[i].counter_id_spec() == result.0.id_spec()
                &&& result.1@[i].task_spec() == num_tasks - 1 - i
            },
    {
        proof { task_ids_len(num_tasks); }
        // These are two proof resources for the same IDs. The atomic keeps
        // auth throughout the job. unissued supplies the individual rights
        // to remove a key later. Issuing a token leaves the job count intact.
        let tracked (auth, mut unissued) = GhostMapAuth::<usize, ()>::new(
            task_ids(num_tasks).mk_map(|_task| ()),
        );
        let ghost id = auth.id();
        let tracked ledger = Ledger { auth, zeros: Seq::empty() };
        let atomic = AtomicUsize::new(Ghost((num_tasks, id)), num_tasks, Tracked(ledger));
        let counter = Arc::new(Self { atomic });
        let mut tokens: Vec<CompletionToken> = Vec::with_capacity(num_tasks);
        let mut next = num_tasks;
        // Cache construction visits children before parents, in descending task order.
        // At the top of the loop, IDs below next still need tokens. IDs from
        // next through num_tasks - 1 already have exactly one in the vector.
        while next > 0
            invariant
                next <= num_tasks,
                tokens@.len() + next == num_tasks,
                unissued.id() == counter.id_spec(),
                unissued.dom() == task_ids(next),
                counter.invariant(),
                counter.num_tasks_spec() == num_tasks,
                forall|i: int| 0 <= i < tokens@.len() ==> {
                    &&& (#[trigger] tokens@[i]).invariant()
                    &&& tokens@[i].counter_id_spec() == counter.id_spec()
                    &&& tokens@[i].task_spec() == num_tasks - 1 - i
                },
            decreases next,
        {
            next -= 1;
            let tracked point = unissued.split_points_to(next);
            assert(unissued.dom() =~= task_ids(next));
            tokens.push(CompletionToken {
                counter: Arc::clone(&counter),
                task: next,
                point: Tracked(point),
            });
        }
        (counter, tokens)
    }

    /// Reads the atomic count without changing it.
    ///
    /// # Returns
    ///
    /// The current number of unfinished regular tasks.
    #[must_use]
    pub fn remaining(&self) -> (remaining: usize)
        requires
            self.invariant(),
        ensures
            remaining <= self.num_tasks_spec(),
    {
        atomic_with_ghost!(
            &self.atomic => load();
            returning ret;
            ghost auth => {}
        )
    }
}

/// Linear authority to report one regular task's successful completion.
///
/// A token retains the counter that created it. Consuming the token removes the same task from that
/// counter's authoritative unfinished set. Rust ownership prevents reuse.
pub struct CompletionToken {
    counter: Arc<CompletionCounter>,
    task: usize,
    point: Tracked<GhostPointsTo<usize, ()>>,
}

impl CompletionToken {
    /// Index to use when attaching this token to its regular task.
    #[must_use]
    pub const fn task_index(&self) -> (index: usize)
        ensures index == self.task_spec(),
    {
        self.task
    }

    /// The mathematical identity of this token's counter.
    pub closed spec fn counter_id_spec(&self) -> Loc {
        self.counter.id_spec()
    }

    /// The mathematical task index represented by this token.
    pub closed spec fn task_spec(&self) -> usize {
        self.task
    }

    /// The mathematical initial task count of this token's counter.
    pub closed spec fn num_tasks_spec(&self) -> usize {
        self.counter.num_tasks_spec()
    }

    /// Whether the token has valid authority for one task in its retained counter.
    pub closed spec fn invariant(&self) -> bool {
        &&& self.counter.invariant()
        &&& self.point@.id() == self.counter.id_spec()
        &&& self.point@.key() == self.task
        &&& self.task < self.counter.num_tasks_spec()
    }
}

/// Storage obtains this capability after exhausting a report's child notifications.
pub struct PropagatedSuccess {
    token: CompletionToken,
}

impl PropagatedSuccess {
    pub(super) const fn from_token(token: CompletionToken) -> (result: Self)
        ensures result.valid() == token.invariant(), result.task() == token.task_spec(),
    {
        Self { token }
    }

    pub closed spec fn valid(&self) -> bool { self.token.invariant() }
    pub closed spec fn task(&self) -> usize { self.token.task_spec() }

    /// Atomically remove this task and return the new count.
    #[must_use]
    pub fn complete(self) -> (receipt: CompletionReceipt)
        requires self.valid(),
        ensures
            receipt.task@ == self.task(),
            crate::applied(receipt.before@, receipt.task@, receipt.after@, receipt.remaining as int),
            receipt.zero_observers@.len() == (if receipt.remaining == 0 { 1int } else { 0int }),
            receipt.remaining == 0 ==> receipt.zero_observers@ == seq![receipt.task@],
    {
        let ghost task = self.task();
        let CompletionToken { counter: job_counter, point: Tracked(point), .. } = self.token;
        let ghost mut before = Set::empty();
        let ghost mut after = Set::empty();
        let ghost mut observers = Seq::empty();
        let previous = atomic_with_ghost!(
            &job_counter.atomic => fetch_sub(1);
            update prev -> next;
            returning ret;
            ghost ledger => {
                before = ledger.auth.dom();
                // The right inside this token and the shared ledger agree on
                // this task's ID. Its presence proves the old count is positive
                // even if every other reporter has already decremented it.
                point.agree(&ledger.auth);
                assert(before.contains(task));
                assert(prev > 0);
                assert(ledger.zeros =~= Seq::empty());
                ledger.auth.delete_points_to(point);
                after = ledger.auth.dom();
                assert(after =~= before.remove(task));
                // fetch_sub returns the old value. At one, this operation
                // removes the last key. Record the observer in this same
                // atomic step so another report cannot intervene.
                if ret == 1 { ledger.zeros = ledger.zeros.push(task); }
                observers = ledger.zeros;
            }
        );
        CompletionReceipt {
            // Compute the new count from this call's return value. A separate
            // atomic load could already include a later reporter's decrement.
            remaining: previous - 1,
            task: Ghost(task),
            before: Ghost(before),
            after: Ghost(after),
            zero_observers: Ghost(observers),
        }
    }
}

/// Proof fields witness the very same RMW that returned the executable count.
/// Only `remaining` exists in the compiled storage service.
pub struct CompletionReceipt {
    pub remaining: usize,
    pub task: Ghost<usize>,
    pub before: Ghost<Set<usize>>,
    pub after: Ghost<Set<usize>>,
    pub zero_observers: Ghost<Seq<usize>>,
}

}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// Every completion observes a distinct remaining count, including exactly one zero.
    #[test]
    fn concurrent_completions_have_one_final_reporter() {
        const NUM_TASKS: usize = 16;

        let (counter, tokens) = CompletionCounter::new(NUM_TASKS);
        let mut reporters = Vec::new();
        for token in tokens {
            reporters.push(std::thread::spawn(move || {
                crate::SuccessReport::begin(token, &[] as &[()])
                    .finish()
                    .expect("no child notifications are pending")
                    .complete()
                    .remaining
            }));
        }

        let mut remaining = reporters
            .into_iter()
            .map(|reporter| {
                reporter
                    .join()
                    .expect("completion reporter should not panic")
            })
            .collect::<Vec<_>>();
        remaining.sort_unstable();
        assert_eq!(remaining, (0..NUM_TASKS).collect::<Vec<_>>());
        assert_eq!(counter.remaining(), 0);
        assert_eq!(Arc::strong_count(&counter), 1);
    }
}
