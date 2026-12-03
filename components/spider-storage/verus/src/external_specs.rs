//! Specifications that Verus assumes for code it does not verify: `spider-core` and one function
//! of `std`.

use spider_core::task::TaskState;
use spider_core::task::TdlContext;
use spider_core::task::TimeoutPolicy;
use vstd::prelude::*;

use crate::task_model;

verus! {

/// Verus reads the variants of the real `spider_core::task::TaskState`.
#[verifier::external_type_specification]
pub struct ExTaskState(TaskState);

#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExTdlContext(TdlContext);

#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExTimeoutPolicy(TimeoutPolicy);

pub assume_specification[ TaskState::is_terminal ](state: &TaskState) -> (ret: bool)
    ensures
        ret == task_model::is_terminal(*state),
;

/// `TaskState` derives `PartialEq`.
pub assume_specification[ <TaskState as PartialEq>::eq ](lhs: &TaskState, rhs: &TaskState) -> (ret:
    bool)
    ensures
        ret == (*lhs == *rhs),
;

/// `TaskState` derives `Clone`.
pub assume_specification[ <TaskState as Clone>::clone ](state: &TaskState) -> (ret: TaskState)
    ensures
        ret == *state,
;

/// `std::cmp::max(v1, v2)` is `v1.max(v2)`.
pub assume_specification<T: Ord>[ core::cmp::max ](v1: T, v2: T) -> (ret: T)
    ensures
        call_ensures(T::max, (v1, v2), ret),
;

} // verus!
