//! Verus entry point for the production storage invariants. The re-exports below preserve the
//! production import paths without compiling the gRPC, Tokio and SQLx adapters into this target.

#![feature(proc_macro_hygiene)]
#![allow(dead_code)]

extern crate self as spider_core;

#[path = "../../spider-core/src/job/state.rs"]
mod job;
#[path = "../../spider-core/src/types/id/numeric.rs"]
pub mod numeric;
#[path = "../../spider-core/src/task/state.rs"]
mod task;

pub mod types {
    pub use crate::numeric as id;
}
#[path = "../src/cache/error/stale.rs"]
pub mod stale;
pub mod cache {
    pub use crate::stale as error;
}

#[path = "../src/cache/job/admission.rs"]
mod admission;
mod completion {
    include!("../src/cache/completion.rs");
    include!("dataflow.rs");
}
#[path = "../src/state/tree_committer/event_batch.rs"]
mod event_batch;
#[path = "../src/cache/task/lifecycle.rs"]
mod lifecycle;
#[path = "../src/limits/round.rs"]
mod limits;
#[path = "../src/state/job_cache/membership.rs"]
mod membership;
#[path = "../src/cache/tree/nodes.rs"]
mod nodes;
#[path = "../src/cache/tree/requirement.rs"]
mod requirement;
#[path = "../src/state/job_cache_gc/retention.rs"]
mod retention;
#[path = "../src/session.rs"]
mod session;
#[path = "../src/state/tree_committer/written.rs"]
mod written;
