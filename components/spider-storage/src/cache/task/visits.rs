//! Visits shared tasks in edge order and collects indices from their individual lock observations.

#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
#[verifier::prophetic]
pub(super) open spec fn observed<'a, Handle: 'a, ErrorType, VisitFuture, Visitor>(
    visit: Visitor, handle: &'a Handle, result: Result<Option<usize>, ErrorType>,
) -> bool
    where VisitFuture: Future<Output = Result<Option<usize>, ErrorType>>,
          Visitor: Fn(&'a Handle) -> VisitFuture,
{
    exists|f: VisitFuture| #[trigger] visit.ensures((handle,), f) && f.awaited() && f@ == result
}

#[verifier::prophetic]
pub(super) open spec fn observed_prefix<'a, Handle: 'a, ErrorType, VisitFuture, Visitor>(
    visit: Visitor, tasks: &'a [Handle], samples: Seq<Option<usize>>,
) -> bool
    where VisitFuture: Future<Output = Result<Option<usize>, ErrorType>>,
          Visitor: Fn(&'a Handle) -> VisitFuture,
{
    &&& samples.len() <= tasks@.len()
    &&& forall|k: int| 0 <= k < samples.len() ==>
        observed(visit, &tasks@[k], Ok(#[trigger] samples[k]))
}

pub(super) open spec fn emitted(samples: Seq<Option<usize>>) -> Seq<usize>
    decreases samples.len(),
{
    if samples.len() == 0 { Seq::empty() }
    else {
        let before = emitted(samples.drop_last());
        match samples.last() { None => before, Some(i) => before.push(i) }
    }
}
}

/// Visits the tasks in order and collects their reported indices.
///
/// # Type Parameters
///
/// * `'a` - The lifetime of the borrowed task slice.
/// * `Handle` - The type of a task handle.
/// * `ErrorType` - The error a failed visit returns.
/// * `VisitFuture` - The future that visits one task.
/// * `Visitor` - The callable that creates a visit future for a handle.
///
/// # Returns
///
/// Every index reported by a visit, in task order, on success. Concurrent scans need not observe
/// all tasks at the same instant.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`ErrorType`] if `visit` fails, without visiting later tasks.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires forall|i: int| 0 <= i < tasks@.len() ==> #[trigger] visit.requires((&tasks@[i],)),
    ensures match result {
        Ok(indices) => exists|samples: Seq<Option<usize>>|
            #[trigger] observed_prefix(visit, tasks, samples) && samples.len() == tasks@.len()
                && indices@ == emitted(samples),
        Err(e) => exists|samples: Seq<Option<usize>>|
            #[trigger] observed_prefix(visit, tasks, samples) && samples.len() < tasks@.len()
                && observed(visit, &tasks@[samples.len() as int], Err(e)),
    },
))]
pub(super) async fn collect_ready<'a, Handle: Sync + 'a, ErrorType, VisitFuture, Visitor>(
    tasks: &'a [Handle],
    visit: Visitor,
) -> Result<Vec<usize>, ErrorType>
where
    VisitFuture: Future<Output = Result<Option<usize>, ErrorType>> + Send,
    Visitor: Fn(&'a Handle) -> VisitFuture + Send, {
    let mut ready = Vec::new();
    let mut i = 0;
    #[cfg(verus_keep_ghost)]
    proof_decl! { let ghost mut samples = Seq::<Option<usize>>::empty(); }
    #[cfg_attr(verus_keep_ghost, verus_spec(
        invariant
            i <= tasks.len(), i == samples.len(),
            observed_prefix(visit, tasks, samples), ready@ == emitted(samples),
            forall|k: int| 0 <= k < tasks@.len() ==> #[trigger] visit.requires((&tasks@[k],)),
        decreases tasks.len() - i,
    ))]
    while i < tasks.len() {
        let future = visit(&tasks[i]);
        #[cfg(verus_keep_ghost)]
        proof_decl! { let ghost f = future; }
        let sample = future.await;
        #[cfg(verus_keep_ghost)]
        proof! { assert(observed(visit, &tasks@[i as int], sample)); }
        let next = sample?;
        if let Some(index) = next {
            ready.push(index);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            let old_samples = samples;
            samples = samples.push(next);
            assert(samples.drop_last() =~= old_samples);
        }
        i += 1;
    }
    Ok(ready)
}
