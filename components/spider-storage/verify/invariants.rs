//! Verus entry point for the production storage invariants. The re-exports below preserve the
//! production import paths without compiling the gRPC, Tokio and SQLx adapters into this target.

#![feature(proc_macro_hygiene)]
#![allow(dead_code)]

extern crate self as spider_core;

#[path = "../../spider-core/src/job/state.rs"]
mod job_state;
#[path = "../../spider-core/src/job/submission/compressed.rs"]
pub mod compressed;
pub mod job { pub use crate::job_state::JobState; pub use crate::compressed as submission; }
#[path = "../../spider-core/src/types/id/numeric.rs"]
pub mod numeric;
#[path = "../../spider-core/src/task/state.rs"]
mod task_state;
#[path = "../../spider-core/src/task/task_graph/nodes.rs"]
mod task_graph_nodes;
mod task {
    pub use crate::task_state::TaskState;
    pub use crate::task_graph_nodes::{Task, TaskIndex, TerminationTaskDescriptor};
}

#[path = "../../spider-core/src/types/io/payload.rs"]
pub mod payload;
pub mod types {
    pub use crate::payload as io;
    pub use crate::numeric as id;
}
#[path = "../src/cache/error/stale.rs"]
pub mod stale;
pub mod cache {
    pub use crate::stale as error;
    pub mod tree {
        pub(crate) use crate::changes::{sound, supported};
        pub use crate::nodes::{TreeNode, TreeStructure};
        pub use crate::rebuilt::{RecoveredTree,RecoveredRow,built_from,parent_depth,row_ids,row_values};
        pub use crate::changes::ChildJobUsage;
        pub use crate::publication::Publication;
        pub use crate::requirement::{Lane, StateRequirement};
    }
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
pub mod round;
mod limits { pub use crate::round; pub(crate) use round::{MeasuredPayload, MAX_EVENTS_PER_ROUND}; }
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
#[path = "../src/cache/tree/changes.rs"]
mod changes;
#[path = "../src/cache/counter.rs"]
mod counter;
#[path = "../src/state/tree_committer/ordering.rs"]
mod ordering;
#[path = "../src/cache/tree/publication.rs"]
mod publication;
#[path = "../src/partial_mutation/supervision.rs"]
mod supervision;
#[path = "../src/db/update.rs"]
mod update;
#[path = "../src/db/recovery.rs"]
pub mod db_recovery;
pub mod db {
    pub use crate::update::JobStateUpdate;
    pub use crate::db_recovery as recovery;
    pub use recovery::{RecoveryRow, JobLineage, RecoverableJobState};
}
#[path = "../src/cache/task/visits.rs"]
mod visits;
#[path = "../src/cache/task/wiring.rs"]
mod wiring;
mod parent_accounting;
mod tree_counterexample;
#[path = "../src/cache/task/output.rs"]
mod output;
#[path = "../src/cache/tree/rebuilt.rs"]
mod rebuilt;
#[path = "../src/state/job_cache/recovered.rs"]
pub mod recovered;
pub mod state { pub mod job_cache { pub use crate::recovered; pub use recovered::InstalledJobs; } }
#[path = "../src/state/recovery/startup.rs"]
mod startup;
#[path = "../src/state/recovery/groups.rs"]
mod recovery_groups;
#[path = "../src/cache/child_job_quota/admission.rs"]
mod quota_admission;
#[path = "../src/cache/job/restoration.rs"]
mod restoration;
#[path = "../src/cache/task/contents.rs"]
mod graph_contents;
mod recovery_examples;
