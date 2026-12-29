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

#[cfg(feature = "alloc")]
use alloc::{string::String, vec::Vec};
use core::time::Duration;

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

/// Byte offsets and 1-based coordinates in one `CUE` file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "bok", derive(bok::Builder, bok::Getter))]
pub struct ByteRange {
    /// 1-based start line.
    pub line: u32,
    /// 1-based start column.
    pub column: u32,
    /// Start `UTF-8` byte offset.
    pub byte_start: usize,
    /// End `UTF-8` byte offset.
    pub byte_end: usize,
}

impl ByteRange {
    /// Creates a new byte range.
    #[must_use]
    pub const fn new(line: u32, column: u32, byte_start: usize, byte_end: usize) -> Self {
        Self {
            line,
            column,
            byte_start,
            byte_end,
        }
    }

    /// Returns the length in bytes.
    #[must_use]
    pub const fn byte_len(self) -> usize {
        self.byte_end.saturating_sub(self.byte_start)
    }
}

/// Level of an extraction message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "lowercase"))]
pub enum DiagnosticSeverity {
    /// Hard error.
    Error,
    /// Non-fatal warning.
    Warning,
    /// Extra note.
    Note,
}

/// Stable key for one item in a [`Schema`].
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SchemaId(String);

#[cfg(feature = "alloc")]
impl SchemaId {
    /// Creates a new [`SchemaId`] from a `CUE` path.
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    /// Borrows the raw key string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// File path and byte range for one source span.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SourceSpan {
    /// Repo-relative or logical file path.
    pub file: String,
    /// Start line, column, and `UTF-8` byte range.
    #[cfg_attr(feature = "serde", serde(flatten))]
    pub range: ByteRange,
}

/// One message emitted during schema extraction.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DiagnosticEntry {
    /// Machine code (`kyu.<domain>.<reason>`).
    pub code: String,
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Short lowercase message.
    pub message: String,
    /// Optional source span.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub span: Option<SourceSpan>,
    /// Optional fix hint.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub hint: Option<String>,
}

/// Root schema model (`ir_version: 1`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Schema {
    /// Schema `IR` version (always [`IR_VERSION`]).
    pub ir_version: u32,
    /// Evaluated `CUE` version label.
    pub cue_version: String,
    /// Optional `CUE` module path.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub module_path: Option<String>,
    /// Root item keys chosen for codegen.
    pub roots: Vec<SchemaId>,
    /// Messages recorded during extraction.
    pub diagnostics: Vec<DiagnosticEntry>,
}

#[cfg(feature = "alloc")]
impl Schema {
    /// Creates an empty [`Schema`] for `cue_version`.
    #[must_use]
    pub fn empty(cue_version: impl Into<String>) -> Self {
        Self {
            ir_version: IR_VERSION,
            cue_version: cue_version.into(),
            module_path: None,
            roots: Vec::new(),
            diagnostics: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;
