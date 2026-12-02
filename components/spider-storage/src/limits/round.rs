//! Event and payload limits for one committer round.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The maximum number of events that one round of a tree's committer plans.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_EVENTS_PER_ROUND: usize = 256;

/// The maximum number of bytes of job outputs and child payloads that one round of a tree's
/// committer writes. The round's first event that writes any is admitted even if it alone exceeds
/// this.
#[cfg_attr(verus_keep_ghost, verus_verify)]
pub const MAX_ROUND_PAYLOAD: u64 = 16 * 1024 * 1024;

/// The payload before and after admitting one more event.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub struct MeasuredPayload {
    current: u64,
    incoming: u64,
    total: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
impl MeasuredPayload {
    pub closed spec fn new_total(self) -> u64 { self.total }
    pub closed spec fn fits_spec(self) -> bool {
        self.current == 0 || self.incoming == 0 || self.total <= MAX_ROUND_PAYLOAD
    }
}
}

impl MeasuredPayload {
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.new_total()))]
    pub(crate) const fn total(&self) -> u64 {
        self.total
    }

    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.fits_spec()))]
    pub(crate) const fn fits(&self) -> bool {
        self.incoming == 0 || self.current == 0 || self.total <= MAX_ROUND_PAYLOAD
    }
}

/// # Returns
///
/// The combined payload and its admission decision. The first nonempty payload is always admitted.
#[cfg_attr(verus_keep_ghost, verus_spec(cost =>
    requires current as int + incoming <= u64::MAX,
    ensures cost.new_total() == current as int + incoming,
        cost.fits_spec() == (current == 0 || incoming == 0
            || current as int + incoming <= MAX_ROUND_PAYLOAD),
))]
pub const fn measure(current: u64, incoming: u64) -> MeasuredPayload {
    MeasuredPayload {
        current,
        incoming,
        total: current + incoming,
    }
}
