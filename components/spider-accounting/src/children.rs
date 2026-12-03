//! An accepted report owns its task's token until it finishes notifying children.
use crate::completion_counter::{CompletionToken, PropagatedSuccess};
use crate::parents::ParentCounter;
use vstd::prelude::*;

verus! {

pub struct SuccessReport<'a, C> {
    children: &'a [C],
    next: usize,
    token: CompletionToken,
}

pub open spec fn has_next(position: int, length: nat) -> bool { 0 <= position < length }

impl<'a, C> SuccessReport<'a, C> {
    pub closed spec fn elements(&self) -> Seq<C> { self.children@ }
    pub closed spec fn position(&self) -> nat { self.next as nat }
    pub closed spec fn task(&self) -> usize { self.token.task_spec() }
    pub closed spec fn valid(&self) -> bool {
        self.token.invariant() && self.position() <= self.elements().len()
    }

    #[must_use]
    pub const fn begin(token: CompletionToken, children: &'a [C]) -> (r: Self)
        requires token.invariant(),
        ensures r.valid(), r.task() == token.task_spec(), r.elements() == children@, r.position() == 0,
    {
        Self { token, children, next: 0 }
    }

    /// Peeking can precede an await on the child's lock. The cursor advances
    /// only when notify actually consumes the parent's pending identity.
    #[must_use]
    pub const fn next_child(&self) -> (child: Option<&'a C>)
        requires self.valid(),
        ensures
            child.is_some() == has_next(self.position() as int, self.elements().len()),
            child.is_some() ==> *child.unwrap() == self.elements()[self.position() as int],
    {
        if self.next == self.children.len() { None } else { Some(&self.children[self.next]) }
    }

    /// Storage passes the parent counter of the child it just locked. On
    /// success, removing our task ID and advancing the cursor happen in one
    /// synchronous call. Some(0) tells storage that this child's last parent
    /// notification arrived. None leaves the cursor in place.
    pub fn notify(&mut self, parents: &mut ParentCounter) -> (remaining: Option<usize>)
        requires old(self).valid(), old(parents).pending_spec().finite(),
        ensures
            final(self).valid(), final(self).elements() == old(self).elements(),
            final(self).task() == old(self).task(),
            final(self).position() == old(self).position() + (if remaining.is_some() { 1int } else { 0int }),
            final(parents).pending_spec().finite(),
            remaining.is_none() ==> final(parents).pending_spec() == old(parents).pending_spec(),
            remaining.is_some() <==> has_next(old(self).position() as int, old(self).elements().len())
                && old(parents).pending_spec().contains(old(self).task()),
            // Only a successful notification to a child with one pending parent returns zero.
            (remaining == Some(0usize)) <==> remaining.is_some() && old(parents).pending_spec().len() == 1,
            remaining.is_some() ==> crate::applied(old(parents).pending_spec(), old(self).task(),
                final(parents).pending_spec(), remaining.unwrap() as int),
    {
        if self.next == self.children.len() { return None; }
        let remaining = parents.finish(self.token.task_index());
        if remaining.is_some() { self.next += 1; }
        remaining
    }

    /// Transfer the right to decrement the job after the last notification.
    /// For a leaf task the list starts empty, so it can finish immediately.
    /// Dropping a report midway leaves the job decrement outstanding.
    #[must_use]
    pub fn finish(self) -> (result: Option<PropagatedSuccess>)
        requires self.valid(),
        ensures
            result.is_some() <==> self.position() == self.elements().len(),
            result.is_some() ==> result.unwrap().valid() && result.unwrap().task() == self.task(),
    {
        if self.next == self.children.len() { Some(PropagatedSuccess::from_token(self.token)) }
        else { None }
    }
}

}
