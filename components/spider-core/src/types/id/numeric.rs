//! Numeric identifiers assigned by persistent storage.

use std::fmt::Debug;
use std::marker::PhantomData;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A generic identifier type that wraps a numeric ID and a type marker.
///
/// # Type Parameters
///
/// * `TypeMarker` - A marker type used to differentiate between different types of IDs.
///
/// # Examples
///
/// ```rust
/// use spider_core::types::id::Id;
///
/// #[derive(Debug, PartialEq, Eq)]
/// enum SomeTypeIdMarker {}
/// type SomeTypeId = Id<SomeTypeIdMarker>;
/// ```
#[cfg_attr(verus_keep_ghost, verifier::verify)]
#[cfg_attr(verus_keep_ghost, verifier::external_derive(Clone))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id<TypeMarker: Debug + PartialEq + Eq> {
    raw: u64,
    _marker: PhantomData<TypeMarker>,
}

#[cfg(verus_keep_ghost)]
verus! {
impl<TypeMarker: Debug + PartialEq + Eq> Id<TypeMarker> {
    pub closed spec fn number(self) -> u64 { self.raw }
}
}

#[cfg_attr(verus_keep_ghost, verus_verify)]
impl<TypeMarker: Debug + PartialEq + Eq> Id<TypeMarker> {
    #[must_use]
    pub const fn from(id: u64) -> Self {
        Self {
            raw: id,
            _marker: PhantomData,
        }
    }

    #[must_use]
    #[cfg_attr(verus_keep_ghost, verus_spec(returns self.number()))]
    pub const fn get(&self) -> u64 {
        self.raw
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobIdMarker {}

#[cfg(verus_keep_ghost)]
verus! {
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExJobIdMarker(JobIdMarker);

impl<TypeMarker: Debug + PartialEq + Eq> Id<TypeMarker> {
    pub proof fn same_number_iff_equal(self, other: Self)
        ensures (self.number() == other.number()) == (self == other),
    {}
}
}
pub type JobId = Id<JobIdMarker>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceGroupIdMarker {}
pub type ResourceGroupId = Id<ResourceGroupIdMarker>;

#[cfg(verus_keep_ghost)]
verus! {
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExResourceGroupIdMarker(ResourceGroupIdMarker);
}

pub type SessionId = u64;

pub type TaskInstanceId = u64;
