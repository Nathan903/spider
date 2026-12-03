//! Size checks for one success report and charging its children to one locked job quota.

use std::ops::Add;

use spider_core::job::submission::CompressedJobSubmission;
use spider_core::job::submission::MAX_CHILDREN_PER_JOB;
use spider_core::job::submission::MAX_JOB_CHILDREN_SIZE;
use spider_core::job::submission::MAX_TASK_CHILDREN_SIZE;
use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::future::FutureAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::cache::tree::ChildJobUsage;

#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) enum SizeRejection {
    Outputs(u64),
    Child { index: usize, size: u64 },
    Children(u64),
}

/// The cumulative usage admitted before child decoding. An abandoned report drops this value
/// without changing its job's quota.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct Charge {
    after: ChildJobUsage,
}

impl Charge {
    /// Charges an admitted report after its task succeeds. The caller still holds the quota lock
    /// acquired for admission.
    #[cfg_attr(verus_keep_ghost, verus_spec(ensures *final(usage) == self.total()))]
    pub(super) const fn apply(self, usage: &mut ChildJobUsage) {
        *usage = self.after;
    }
}

/// The prepared children, their original locked guard, and the charge admitted under that guard.
///
/// # Type Parameters
///
/// * `Guard` - The job quota's owned mutex guard.
/// * `Child` - The prepared child graph.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(super) struct Prepared<Guard, Child> {
    guard: Guard,
    charge: Charge,
    children: Vec<Child>,
}

impl<Guard, Child> Prepared<Guard, Child> {
    /// Applies the admitted usage through the original guard before releasing the children.
    ///
    /// # Returns
    ///
    /// Every prepared child in report order.
    #[cfg_attr(verus_keep_ghost, verus_spec(v =>
        requires write.requires((self.lock(),self.charge())),
        ensures write.ensures((self.lock(),self.charge()), ()), v@ == self.built(),
    ))]
    pub(super) fn apply(self, write: impl FnOnce(Guard, Charge)) -> Vec<Child> {
        write(self.guard, self.charge);
        self.children
    }
}

impl ChildJobUsage {
    /// # Returns
    ///
    /// Whether the children fit within both per-job limits.
    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.within_quota()))]
    pub const fn is_within_job_limits(self) -> bool {
        self.count <= MAX_CHILDREN_PER_JOB && self.size <= MAX_JOB_CHILDREN_SIZE
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(r => ensures
        r.count == vstd::math::min(self.count as int + other.count, usize::MAX as int),
        r.size == vstd::math::min(self.size as int + other.size, u64::MAX as int),
    ))]
    const fn combined(self, other: Self) -> Self {
        Self {
            count: self.count.saturating_add(other.count),
            size: self.size.saturating_add(other.size),
        }
    }
}

impl Add for ChildJobUsage {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        self.combined(other)
    }
}

#[cfg(verus_keep_ghost)]
verus! {
impl<Guard, Child> Prepared<Guard, Child> {
    pub(super) closed spec fn lock(self) -> Guard { self.guard }
    pub(super) closed spec fn charge(self) -> Charge { self.charge }
    pub(super) closed spec fn built(self) -> Seq<Child> { self.children@ }
}
impl Charge {
    pub(super) closed spec fn total(self) -> ChildJobUsage { self.after }
}
impl ChildJobUsage {
    pub open spec fn within_quota(self) -> bool {
        self.count <= MAX_CHILDREN_PER_JOB && self.size <= MAX_JOB_CHILDREN_SIZE
    }
}

pub(super) open spec fn prefix(sizes: Seq<nat>, end: int) -> nat
    decreases end,
{
    if end <= 0 || end > sizes.len() { 0 }
    else { prefix(sizes, end - 1) + sizes[end - 1] }
}

proof fn prefix_bounded(sizes: Seq<nat>, i: int, n: int)
    requires 0 <= i <= n <= sizes.len(),
    ensures prefix(sizes, i) <= prefix(sizes, n),
    decreases n - i,
{
    if i < n { prefix_bounded(sizes, i, n - 1); }
}

pub(super) open spec fn output_sizes(outputs: Seq<TaskOutput>) -> Seq<nat> {
    outputs.map_values(|output: TaskOutput| output@.len())
}

pub(super) open spec fn child_sizes(children: Seq<CompressedJobSubmission>) -> Seq<nat> {
    children.map_values(|child: CompressedJobSubmission| child.bytes())
}
}

/// Checks the output total, every child's size in order and then the combined child size.
///
/// # Returns
///
/// The exact child usage on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`SizeRejection::Outputs`] if all outputs together exceed `max_outputs_size`.
/// * [`SizeRejection::Child`] if any compressed child exceeds `max_child_size`.
/// * [`SizeRejection::Children`] if all compressed children together exceed the per-report limit.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    requires prefix(output_sizes(outputs@), outputs.len() as int) <= u64::MAX,
        prefix(child_sizes(children@), children.len() as int) <= u64::MAX,
    ensures ({
        let output_bytes = prefix(output_sizes(outputs@), outputs.len() as int);
        let bytes = prefix(child_sizes(children@), children.len() as int);
        let each_fits = forall|i:int| 0 <= i < children.len() ==>
            #[trigger] children@[i].bytes() <= max_child_size;
        &&& result.is_ok() == (output_bytes <= max_outputs_size && each_fits
            && bytes <= MAX_TASK_CHILDREN_SIZE)
        &&& match result {
            Ok(usage) => usage.count == children.len() && usage.size == bytes,
            Err(SizeRejection::Outputs(size)) => size == output_bytes && size > max_outputs_size,
            Err(SizeRejection::Child { index, size }) => output_bytes <= max_outputs_size
                && index < children.len() && size == children@[index as int].bytes()
                && size > max_child_size && (forall|j:int| 0 <= j < index ==>
                    #[trigger] children@[j].bytes() <= max_child_size),
            Err(SizeRejection::Children(size)) => output_bytes <= max_outputs_size && each_fits
                && size == bytes && size > MAX_TASK_CHILDREN_SIZE,
        }
    }),
))]
pub(super) const fn check_sizes(
    outputs: &[TaskOutput],
    children: &[CompressedJobSubmission],
    max_outputs_size: u64,
    max_child_size: u64,
) -> Result<ChildJobUsage, SizeRejection> {
    let mut size = 0u64;
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant
        i <= outputs.len(), size == prefix(output_sizes(outputs@), i as int),
        prefix(output_sizes(outputs@), outputs.len() as int) <= u64::MAX,
        decreases outputs.len() - i,
    ))]
    while i < outputs.len() {
        #[cfg(verus_keep_ghost)]
        proof! { prefix_bounded(output_sizes(outputs@), i + 1, outputs.len() as int); }
        size += outputs[i].len() as u64;
        i += 1;
    }
    if size > max_outputs_size {
        return Err(SizeRejection::Outputs(size));
    }

    let mut total = 0u64;
    let mut i = 0;
    #[cfg_attr(verus_keep_ghost, verus_spec(invariant
        prefix(output_sizes(outputs@), outputs.len() as int) <= max_outputs_size,
        i <= children.len(), total == prefix(child_sizes(children@), i as int),
        prefix(child_sizes(children@), children.len() as int) <= u64::MAX,
        forall|j: int| 0 <= j < i ==> #[trigger] children@[j].bytes() <= max_child_size,
        decreases children.len() - i,
    ))]
    while i < children.len() {
        #[cfg(verus_keep_ghost)]
        proof! { prefix_bounded(child_sizes(children@), i + 1, children.len() as int); }
        let size = children[i].size();
        if size > max_child_size {
            return Err(SizeRejection::Child { index: i, size });
        }
        total += size;
        i += 1;
    }
    if total > MAX_TASK_CHILDREN_SIZE {
        return Err(SizeRejection::Children(total));
    }
    Ok(ChildJobUsage {
        count: children.len(),
        size: total,
    })
}

/// # Returns
///
/// A charge for the exact combined usage on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`ChildJobUsage`] if the reports combined exceed the count or byte limit. The diagnostic
///   saturates at the corresponding integer limit.
#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result.is_ok() == (applied.count as int + report.count <= MAX_CHILDREN_PER_JOB
        && applied.size as int + report.size <= MAX_JOB_CHILDREN_SIZE),
        match result {
            Ok(charge) => charge.total().within_quota()
                && charge.total().count == applied.count as int + report.count
                && charge.total().size == applied.size as int + report.size,
            Err(usage) => !usage.within_quota()
                && usage.count
                    == vstd::math::min(applied.count as int + report.count, usize::MAX as int)
                && usage.size
                    == vstd::math::min(applied.size as int + report.size, u64::MAX as int),
        },
))]
pub(super) const fn admit(
    applied: ChildJobUsage,
    report: ChildJobUsage,
) -> Result<Charge, ChildJobUsage> {
    let after = applied.combined(report);
    if !after.is_within_job_limits() {
        return Err(after);
    }
    Ok(Charge { after })
}

/// Admits the report before starting its child build. Failure drops the quota guard without a
/// charge; success transfers that same guard and the exact builder result to the caller.
///
/// # Type Parameters
///
/// * `Guard` - The job quota's owned mutex guard.
/// * `Child` - A child graph returned by the builder.
/// * `Error` - The admission or build error.
/// * `Build` - The future that decodes and builds the report's children.
///
/// # Returns
///
/// Children ready to be charged when their task succeeds, on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`reject`] if the combined usage exceeds a quota limit.
/// * Forwards [`build`]'s return values on failure.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires
        applied.count as int + report.count <= MAX_CHILDREN_PER_JOB
            && applied.size as int + report.size <= MAX_JOB_CHILDREN_SIZE ==> build.requires(()),
        forall|u: ChildJobUsage| !u.within_quota() ==> reject.requires((u,)),
    ensures if applied.count as int + report.count <= MAX_CHILDREN_PER_JOB
        && applied.size as int + report.size <= MAX_JOB_CHILDREN_SIZE {
        exists|f: Build| #[trigger] build.ensures((), f) && f.awaited() && match (f@, r) {
            (Ok(children), Ok(prepared)) => prepared.built() == children@
                && prepared.lock() == guard
                && prepared.charge().total().count == applied.count as int + report.count
                && prepared.charge().total().size == applied.size as int + report.size,
            (Err(e), Err(actual)) => e == actual, _ => false,
        }
    } else { r matches Err(e) && reject.ensures((ChildJobUsage {
        count: vstd::math::min(applied.count as int + report.count, usize::MAX as int) as usize,
        size: vstd::math::min(applied.size as int + report.size, u64::MAX as int) as u64,
    },),e) },
))]
pub(super) async fn prepare<
    Guard: Send,
    Child,
    Error,
    Build: Future<Output = Result<Vec<Child>, Error>> + Send,
>(
    guard: Guard,
    applied: ChildJobUsage,
    report: ChildJobUsage,
    reject: impl FnOnce(ChildJobUsage) -> Error,
    build: impl FnOnce() -> Build,
) -> Result<Prepared<Guard, Child>, Error> {
    let charge = match admit(applied, report) {
        Ok(charge) => charge,
        Err(usage) => return Err(reject(usage)),
    };
    let children = build().await?;
    Ok(Prepared {
        guard,
        charge,
        children,
    })
}
