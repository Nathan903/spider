//! Verified exercises of invariant C6 of the job-cache contract (`notionsdoc.md` section 7.2).
//!
//! C6 says: a task moves `Pending -> Ready -> Running -> Succeeded`, `Failed` or `Cancelled`,
//! with `Running -> Ready` on a retry; a terminal task accepts no new instance; an unknown
//! instance is rejected.
//!
//! The model mirrors `TaskState` from `spider-core` and `TaskControlBlockBase`, `InstancePool`,
//! `RetryCounter` and the successor loop of `SharedTaskControlBlock` in
//! `spider-storage/src/cache/task.rs`, with the same checks in the same order.
//! `SharedTaskControlBlock::reset` is excluded: no production path calls it, and it is the only
//! operation that moves a terminal task back to a non-terminal state.
//!
//! Verify with:
//!
//! ```text
//! verus --crate-type=lib proofs/c6-task-state-machine/src/lib.rs
//! ```
//!
//! What the model proves, and what it leaves assumed, is described in
//! `proofs/c6-task-state-machine/README.md`.

pub mod c6;
pub mod error;
pub mod pool;
pub mod retry;
pub mod task_state;
pub mod tcb;
