//! Numeric identifiers assigned by persistent storage.

use std::fmt::Debug;
use std::marker::PhantomData;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id<TypeMarker: Debug + PartialEq + Eq> {
    raw: u64,
    _marker: PhantomData<TypeMarker>,
}

impl<TypeMarker: Debug + PartialEq + Eq> Id<TypeMarker> {
    #[must_use]
    pub const fn from(id: u64) -> Self {
        Self {
            raw: id,
            _marker: PhantomData,
        }
    }

    #[must_use]
    pub const fn get(&self) -> u64 {
        self.raw
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobIdMarker {}

#[cfg(verus_keep_ghost)]
vstd::prelude::verus! {
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExJobIdMarker(JobIdMarker);

#[verifier::external_type_specification]
#[verifier::external_body]
#[verifier::reject_recursive_types(TypeMarker)]
pub struct ExId<TypeMarker: Debug + PartialEq + Eq>(Id<TypeMarker>);
}
pub type JobId = Id<JobIdMarker>;

pub type SessionId = u64;

pub type TaskInstanceId = u64;
