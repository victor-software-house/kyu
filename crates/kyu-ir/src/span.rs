//! Source file spans and extraction diagnostics for `kyu-ir`.

#[cfg(feature = "alloc")]
use alloc::string::String;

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
