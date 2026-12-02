//! A committer must apply every database update to its JCB and tree before publishing the round.

use spider_core::job::JobState;
use spider_core::types::id::JobId;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::std_specs::hash::obeys_key_model;

use super::ordering;
use crate::cache::tree::Publication;
use crate::cache::tree::TreeStructure;
use crate::db::JobStateUpdate;

#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[derive(Clone, Copy)]
pub struct Transition {
    pub(crate) job_id: JobId,
    pub(crate) from: JobState,
    pub(crate) to: JobState,
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct WrittenRound {
    #[cfg(verus_keep_ghost)]
    history: Ghost<Seq<Transition>>,
    ranked: Vec<(u32, Transition)>,
    next: usize,
    publications: Vec<Publication>,
    register_children: bool,
}

impl WrittenRound {
    #[cfg_attr(verus_keep_ghost, verus_spec(result => ensures result@ == self.order()))]
    pub(super) fn transitions(&self) -> &[(u32, Transition)] {
        &self.ranked
    }

    /// Consumes the cursor. Only application of this particular change returns the next cursor.
    #[cfg_attr(verus_keep_ghost, verus_spec(step =>
        requires self.consistent(),
        ensures match step {
            Next::Change(c) => c.in_range() && c.batch() == self,
            Next::Applied(a) => self.cursor() == self.order().len()
                && a.history() == ordering::changes(self.order())
                && a.hints() == self.hints() && a.registers() == self.registers(),
        },
    ))]
    pub(super) fn next(self) -> Next {
        if self.next < self.ranked.len() {
            Next::Change(CommittedTransition(self))
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {assert(self.history() =~= ordering::changes(self.order()));}
            Next::Applied(AppliedUpdates {
                #[cfg(verus_keep_ghost)]
                history: self.history,
                publications: self.publications,
                register_children: self.register_children,
            })
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct CommittedTransition(WrittenRound);

impl CommittedTransition {
    #[cfg_attr(verus_keep_ghost, verus_spec(t =>
        requires self.in_range(), ensures *t == self.current(),
    ))]
    pub(crate) fn transition(&self) -> &Transition {
        &self.0.ranked[self.0.next].1
    }

    /// Changes the locked JCB's state. A mismatch leaves the state unchanged and drops the batch.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires self.in_range(),
        ensures result.is_ok() == (*old(state) == self.current().from),
            match result {
                Ok(applied) => *final(state) == self.current().to && applied.change() == self,
                Err(actual) => actual == *old(state) && *final(state) == *old(state),
            },
    ))]
    pub(crate) fn apply(self, state: &mut JobState) -> Result<AppliedToJob, JobState> {
        let t = self.transition();
        if *state != t.from {
            return Err(*state);
        }
        *state = t.to;
        Ok(AppliedToJob(self))
    }

    #[cfg(test)]
    pub(crate) fn for_test(transition: Transition) -> Self {
        Self(WrittenRound {
            ranked: vec![(0, transition)],
            next: 0,
            publications: Vec::new(),
            register_children: false,
        })
    }
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct AppliedToJob(CommittedTransition);

impl AppliedToJob {
    /// Updates the same tree entry as the JCB write, and selects only terminal jobs for eviction.
    #[cfg_attr(verus_keep_ghost, verus_spec(result =>
        requires self.change().in_range(), self.change().batch().consistent(),
            obeys_key_model::<JobId>(),
            old(tree).table().contains_key(self.change().current().job_id),
        ensures ({
            let t = self.change().current();
            let before = self.change().batch();
            &&& result.0.consistent() && result.0.history() == before.history().push(t)
            &&& result.0.cursor() == before.cursor() + 1 && result.0.order() == before.order()
            &&& result.0.hints() == before.hints() && result.0.registers() == before.registers()
            &&& result.1 == (if t.to.terminal() { Some(t.job_id) } else { None })
            &&& final(tree).root() == old(tree).root()
            &&& final(tree).table() == if t.to.terminal() { old(tree).table().remove(t.job_id) }
                else { old(tree).table().insert(t.job_id, crate::cache::tree::TreeNode {
                    state: t.to, ..old(tree).table()[t.job_id]
                }) }
        }),
    ))]
    pub(super) fn apply_to_tree(self, tree: &mut TreeStructure) -> (WrittenRound, Option<JobId>) {
        let transition = self.0.transition();
        tree.apply_state(transition.job_id, transition.to);
        let expired = if transition.to.is_terminal() {
            Some(transition.job_id)
        } else {
            None
        };
        let mut round = self.0.0;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(round.next < round.ranked.len());
            let c = ordering::changes(round.order());
            c.lemma_take_succ_push(round.next as int);
            *round.history.borrow_mut() = round.history@.push(c[round.next as int]);
        }
        round.next += 1;
        (round, expired)
    }
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum Start {
    ReadOnly(ReadyToAnswer),
    Write(WritePlan),
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct WritePlan {
    updates: Vec<JobStateUpdate>,
    round: WrittenRound,
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum Next {
    Change(CommittedTransition),
    Applied(AppliedUpdates),
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct AppliedUpdates {
    #[cfg(verus_keep_ghost)]
    history: Ghost<Seq<Transition>>,
    publications: Vec<Publication>,
    register_children: bool,
}

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct ReadyToAnswer {
    publications: Vec<Publication>,
    #[cfg(verus_keep_ghost)]
    history: Ghost<Seq<Transition>>,
}

#[cfg(verus_keep_ghost)]
include!("written_proofs.rs");

/// Binds the cache changes and publications to the same updates that will be passed to the DB.
#[cfg_attr(verus_keep_ghost, verus_spec(start =>
    requires forall|id: JobId| depth.requires((id,)),
    ensures match start {
        Start::ReadOnly(ready) => updates.len() == 0
            && ready.hints() == publications@ && ready.history().len() == 0
            && (crate::cache::tree::sound(updates@, publications@) ==> ready.hints().len() == 0),
        Start::Write(plan) => {
            &&& updates.len() > 0 && plan.rows() == updates@
            &&& plan.batch().consistent() && plan.batch().cursor() == 0
            &&& plan.batch().hints() == publications@
            &&& plan.batch().registers() == register_children
            &&& ordering::descending(plan.batch().order())
            &&& crate::cache::tree::sound(updates@, publications@) ==>
                backed(publications@, ordering::changes(plan.batch().order()))
            &&& ordering::changes(plan.batch().order()).to_multiset()
                == updates@.map_values(|u: JobStateUpdate| ordering::project(u)).to_multiset()
        },
    },
))]
pub(super) fn prepare(
    updates: Vec<JobStateUpdate>,
    publications: Vec<Publication>,
    register_children: bool,
    depth: impl Fn(JobId) -> u32,
) -> Start {
    if updates.is_empty() {
        #[cfg(verus_keep_ghost)]
        proof! {
            if crate::cache::tree::sound(updates@, publications@) && publications.len() > 0 {
                assert(crate::cache::tree::supported(publications@[0], updates@));
            }
        }
        return Start::ReadOnly(ReadyToAnswer {
            publications,
            #[cfg(verus_keep_ghost)]
            history: empty_history(),
        });
    }
    let ranked = ordering::rank(&updates, depth);
    #[cfg(verus_keep_ghost)]
    proof_decl! { let ghost input = ranked@; }
    let ranked = ordering::deepest_first(ranked);
    #[cfg(verus_keep_ghost)]
    proof! {
        ordering::project_permutation(input, ranked@);
        assert(ordering::changes(ranked@).take(0) =~= Seq::<Transition>::empty());
        if crate::cache::tree::sound(updates@, publications@) {
            carry_planned_hints(updates@, publications@, ordering::changes(ranked@));
        }
    }
    Start::Write(WritePlan {
        updates,
        round: WrittenRound {
            ranked,
            next: 0,
            publications,
            register_children,
            #[cfg(verus_keep_ghost)]
            history: empty_history(),
        },
    })
}

/// Submits the plan's original updates. Only the successful result releases its ordered batch.
///
/// # Type Parameters
///
/// * `ErrorType` - The database write error.
/// * `WriteFuture` - The database write, including its commit acknowledgement.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires write.requires((plan.arguments(),)),
    ensures exists|f: WriteFuture| write.ensures((plan.arguments(),), f) && f.awaited() &&
        match (f@, result) {
            (Ok(ids), Ok((batch, returned))) => batch == plan.batch() && returned == ids,
            (Err(e), Err(returned)) => e == returned,
            _ => false,
        },
))]
pub(super) async fn confirm<
    ErrorType,
    WriteFuture: Future<Output = Result<Vec<JobId>, ErrorType>>,
>(
    plan: WritePlan,
    write: impl FnOnce(Vec<JobStateUpdate>) -> WriteFuture,
) -> Result<(WrittenRound, Vec<JobId>), ErrorType> {
    let future = write(plan.updates);
    let ids = future.await?;
    Ok((plan.round, ids))
}

/// Releases the planned and newly registered work only after child registration succeeds.
///
/// # Type Parameters
///
/// * `ErrorType` - The child registration error.
/// * `Registration` - The future that binds the inserted children to the cache.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires applied.registers() ==> register.requires(()),
    ensures if applied.registers() {
        exists|f: Registration| register.ensures((), f) && f.awaited() && match (f@, result) {
            (Ok(children), Ok(ready)) => ready.hints() == applied.hints() + children@
                && ready.history() == applied.history(),
            (Err(e), Err(returned)) => e == returned,
            _ => false,
        }
    } else { result matches Ok(ready) && ready.hints() == applied.hints()
        && ready.history() == applied.history() },
))]
pub(super) async fn finish<
    ErrorType,
    Registration: Future<Output = Result<Vec<Publication>, ErrorType>>,
>(
    applied: AppliedUpdates,
    register: impl FnOnce() -> Registration,
) -> Result<ReadyToAnswer, ErrorType> {
    let mut hints = applied.publications;
    if applied.register_children {
        let mut children = register().await?;
        hints.append(&mut children);
    }
    Ok(ReadyToAnswer {
        publications: hints,
        #[cfg(verus_keep_ghost)]
        history: applied.history,
    })
}

/// Answers the events before sending any ready work. Stops at the first send error.
///
/// # Type Parameters
///
/// * `Context` - The publisher released by the reply operation.
/// * `ErrorType` - The send error.
/// * `SendFuture` - The send to one scheduler lane.
/// * `Sender` - Dispatches a publication using the released publisher.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires answer.requires(()),
        forall|ctx: Context, i: int| answer.ensures((), ctx) && 0 <= i < ready.hints().len()
            ==> #[trigger] send.requires((ctx, ready.hints()[i])),
    ensures exists|ctx: Context| #[trigger] answer.ensures((), ctx) && match result {
        Ok(()) => sent_prefix(ctx, send, ready.hints(), ready.hints().len() as int),
        Err(e) => exists|j: int| #[trigger] sent_prefix(ctx, send, ready.hints(), j)
            && j < ready.hints().len()
            && sent(ctx, send, ready.hints()[j], Err(e)),
    },
))]
pub(super) async fn answer_and_publish<
    Context: Copy,
    ErrorType,
    SendFuture: Future<Output = Result<(), ErrorType>>,
    Sender: Fn(Context, Publication) -> SendFuture,
>(
    ready: ReadyToAnswer,
    answer: impl FnOnce() -> Context,
    send: Sender,
) -> Result<(), ErrorType> {
    let context = answer();
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        answer.ensures((), context), iter.elements == ready.hints(),
        sent_prefix(context, send, ready.hints(), iter.pos),
        forall|i: int| 0 <= i < ready.hints().len()
            ==> send.requires((context, #[trigger] ready.hints()[i])),
    ))]
    for hint in ready.publications {
        let future = send(context, hint);
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost observed = future; }
        let result = future.await;
        #[cfg(verus_keep_ghost)]
        proof! { assert(sent(context, send, hint, result)); }
        result?;
    }
    Ok(())
}
