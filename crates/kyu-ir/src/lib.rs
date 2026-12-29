//! Schema model (`IR`) for `kyu`.
//!
//! `kyu-ir` stores the shared schema model between `kyu-pure`, `kyu-go`, and
//! `kyu-emit`. Default builds add no Go or proc-macro crates.
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support and `alloc`.
//! - `alloc`: heap-backed types in `#![no_std]` builds.
//! - `serde`: `serde::Serialize` and `serde::Deserialize` derives.
//! - `schema`: `schemars::JsonSchema` derives (turns on `std` and `serde`).
//! - `bok`: `bok::Builder` and `bok::Getter` derives.

#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod attr;
mod rule;
mod schema;
mod shape;
mod span;
#[cfg(feature = "serde")]
mod wire_int;

use core::time::Duration;

#[cfg(feature = "alloc")]
pub use attr::RawAttribute;
pub use rule::{BoundEdge, IntBound, ListRules};
#[cfg(feature = "alloc")]
pub use rule::{ConstraintRule, FloatBound, NumericBounds, StringRules};
#[cfg(feature = "alloc")]
pub use schema::{Definition, PackageRecord, Schema, SchemaId};
#[cfg(feature = "alloc")]
pub use shape::{
    DisjunctionBranch, DisjunctionShape, ListShape, Literal, MapShape, PatternConstraint, Shape,
    StructField, StructShape, TupleShape,
};
pub use shape::{DisjunctionForm, Scalar, StructOpenness};
pub use span::{ByteRange, DiagnosticSeverity};
#[cfg(feature = "alloc")]
pub use span::{DiagnosticEntry, SourceSpan};

/// Current `IR` version number.
pub const IR_VERSION: u32 = 1;

/// Time and byte caps shared across schema extraction backends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtractLimits {
    /// Max wall-clock duration allowed per extraction request.
    pub deadline: Duration,
    /// Max serialized `IR` payload size in bytes.
    pub max_response_bytes: usize,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self {
            deadline: Duration::from_secs(30),
            max_response_bytes: 32 * 1024 * 1024,
        }
    }
}

#[cfg(test)]
mod tests;
