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

/// # Returns
///
/// Whether the next event fits. The first event with payload is always admitted.
#[cfg_attr(verus_keep_ghost, verus_spec(fits =>
    requires current as int + incoming <= u64::MAX,
    ensures fits == (current == 0 || incoming == 0
        || current as int + incoming <= MAX_ROUND_PAYLOAD),
))]
pub const fn admits_payload(current: u64, incoming: u64) -> bool {
    incoming == 0 || current == 0 || current + incoming <= MAX_ROUND_PAYLOAD
}
