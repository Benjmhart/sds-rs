//! Safe, dependency-free Rust port of SDS 2.0.0.
//!
//! [`Sds`] stores binary bytes and explicit SDS capacity/header metadata, so
//! behavior does not depend on the Rust allocator or `Vec` growth policy.

#![forbid(unsafe_code)]

mod sds;
mod split;

pub use sds::{FormatArg, SDS_MAX_PREALLOC, Sds, SdsType};

/// Upstream release implemented by this crate.
pub const SDS_VERSION: &str = "2.0.0";
