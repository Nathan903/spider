//! Verus proofs about the task state machine of `spider-storage` (invariant C6).
//!
//! [`base`] is the production source file `components/spider-storage/src/cache/task/base.rs`,
//! compiled here unchanged. Verus checks its function bodies against the contracts written on them,
//! which say that each function behaves as the matching function of [`task_model`]. [`c6`] then
//! proves C6 for every sequence of those functions.
//!
//! `verify.sh` runs the proofs.

#[path = "../../src/cache/task/base.rs"]
pub mod base;
pub mod c6;
pub mod cache;
pub mod external_specs;
pub mod task_model;
