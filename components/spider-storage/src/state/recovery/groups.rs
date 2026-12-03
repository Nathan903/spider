//! Ordered, fail-fast traversal of recovered trees during startup.

#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
#[verifier::prophetic]
pub open spec fn visited<I, O, E, F, Visit>(
    visit: Visit, item: I, result: Result<O, E>,
) -> bool
    where F: Future<Output = Result<O, E>>, Visit: Fn(I) -> F,
{
    exists|f: F| #[trigger] visit.ensures((item,), f) && f.awaited() && f@ == result
}

#[verifier::prophetic]
pub open spec fn completed<I, O, E, F, Visit>(
    visit: Visit, input: Seq<I>, output: Seq<O>,
) -> bool
    where F: Future<Output = Result<O, E>>, Visit: Fn(I) -> F,
{
    &&& output.len() <= input.len()
    &&& forall|i:int| 0 <= i < output.len() ==> visited(visit, input[i], Ok(#[trigger] output[i]))
}
}

/// Builds the recovered trees in order, stopping at the first constructor error.
///
/// # Type Parameters
///
/// * `Tree` - A group of loaded rows or a reconstructed tree.
/// * `Value` - A reconstructed tree or the result of starting its committer.
/// * `ErrorType` - A recovery or insertion error.
/// * `VisitFuture` - The work for one tree.
/// * `Visit` - Starts that work.
///
/// # Returns
///
/// All results in the original root order on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * A visit fails. Only the preceding trees' visits have succeeded.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires forall|i:int| 0 <= i < trees.len() ==> visit.requires((#[trigger] trees@[i],)),
    ensures match result {
        Ok(output) => output.len() == trees.len() && completed(visit, trees@, output@),
        Err(e) => exists|prefix: Seq<Value>| #[trigger] completed(visit, trees@, prefix)
            && prefix.len() < trees.len() && visited(visit, trees@[prefix.len() as int], Err(e)),
    },
))]
pub async fn in_order<Tree: Send, Value: Send, ErrorType, VisitFuture, Visit>(
    trees: Vec<Tree>,
    visit: Visit,
) -> Result<Vec<Value>, ErrorType>
where
    VisitFuture: Future<Output = Result<Value, ErrorType>> + Send,
    Visit: Fn(Tree) -> VisitFuture + Send, {
    let mut output = Vec::with_capacity(trees.len());
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == trees@, output.len() == iter.pos,
        completed(visit, trees@, output@),
        forall|i:int| 0 <= i < trees.len() ==> visit.requires((#[trigger] trees@[i],)),
    ))]
    for tree in trees {
        let future = visit(tree);
        let result = future.await;
        #[cfg(verus_keep_ghost)]
        proof! { assert(visited(visit, tree, result)); }
        output.push(result?);
    }
    Ok(output)
}
