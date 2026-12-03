//! Job trees: the tree control block, the planner, and the rebuild of trees at startup.
//!
//! A job tree is a root job and its descendants. Every job of a tree submits its job-level events
//! through the tree's control block to the tree's committer, the single owner of the tree's event
//! receivers and structure. The committer plans rounds of events against the tree's structure.
//! Cancels and terminal failures travel on the fast-forward channel, which the committer reads
//! first; every other event travels on the regular channel.

mod changes;
#[cfg(verus_keep_ghost)]
pub(crate) use changes::sound;
#[cfg(verus_keep_ghost)]
pub(crate) use changes::supported;
mod control_block;
mod event;
mod nodes;
mod planner;
mod publication;
mod rebuilt;
#[cfg(verus_keep_ghost)]
pub(crate) use rebuilt::built_from;
#[cfg(verus_keep_ghost)]
pub(crate) use rebuilt::parent_depth;
#[cfg(verus_keep_ghost)]
pub(crate) use rebuilt::row_ids;
#[cfg(verus_keep_ghost)]
pub(crate) use rebuilt::row_values;
mod recovery;
mod requirement;
mod structure;
#[cfg(test)]
mod test_utils;

pub use changes::ChildJobUsage;
pub use changes::Plan;
pub use changes::RoundOutcome;
pub use changes::TreeEventOutcome;
pub use control_block::EventReceivers;
pub use control_block::Pending;
pub use control_block::TreeControlBlock;
pub use event::TreeEvent;
pub use event::TreeEventKind;
pub use event::TreeEventReply;
pub use nodes::TreeNode;
pub use nodes::TreeStructure;
pub use publication::Publication;
pub(crate) use rebuilt::RecoveredRow;
pub(crate) use rebuilt::RecoveredTree;
pub use requirement::Lane;
pub use requirement::StateRequirement;
#[cfg(any(test, debug_assertions))]
pub use structure::Violation;
