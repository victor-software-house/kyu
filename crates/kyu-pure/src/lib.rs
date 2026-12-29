//! Pure-Rust declarative `CUE` frontend for `kyu`.
//!
//! `kyu-pure` parses declarative `CUE` source files directly in pure Rust with
//! zero Go toolchain, zero foreign function interface (`FFI`), and zero
//! `unsafe` code in first-party crates.
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support.

#![cfg_attr(docsrs, feature(doc_cfg))]

use kyu_ir::{ByteRange, DiagnosticEntry, DiagnosticSeverity, ExtractLimits, Schema, SourceSpan};
use rscue_core::{FileId, VecDiagnosticSink};
use thiserror::Error;

/// Failure while parsing or extracting a declarative `CUE` schema in pure Rust.
#[derive(Debug, Error)]
pub enum PureExtractError {
    /// Syntax error reported by the pure-Rust `CUE` parser.
    #[error("CUE syntax error in {file}: {message}")]
    Parse {
        /// Logical source file name.
        file: String,
        /// Primary syntax diagnostic message.
        message: String,
    },
    /// Dynamic `CUE` construct unsupported by `kyu-pure`.
    #[error("unsupported dynamic CUE construct in {file}: {detail}; enable the `go` backend")]
    UnsupportedDynamic {
        /// Logical source file name.
        file: String,
        /// Description of the unsupported construct.
        detail: String,
    },
    /// Input size exceeded the configured cap.
    #[error("CUE source in {file} ({actual} bytes) exceeded limit ({limit} bytes)")]
    InputTooLarge {
        /// Logical source file name.
        file: String,
        /// Actual byte length of the source.
        actual: usize,
        /// Configured byte cap.
        limit: usize,
    },
}

impl PureExtractError {
    /// Returns the stable dot-namespaced diagnostic code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Parse {
                file: _,
                message: _,
            } => "kyu.pure.parse_error",
            Self::UnsupportedDynamic { file: _, detail: _ } => "kyu.pure.unsupported_dynamic",
            Self::InputTooLarge {
                file: _,
                actual: _,
                limit: _,
            } => "kyu.extract.response_too_large",
        }
    }
}

/// Pure-Rust declarative `CUE` schema extractor.
#[derive(Clone, Copy, Debug, Default)]
pub struct PureExtractor {
    limits: ExtractLimits,
}

impl PureExtractor {
    /// Creates a new [`PureExtractor`] with default [`ExtractLimits`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a copy of this extractor with updated execution limits.
    #[must_use]
    pub const fn with_limits(mut self, limits: ExtractLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the configured execution limits.
    #[must_use]
    pub const fn limits(self) -> ExtractLimits {
        self.limits
    }

    /// Parses declarative `CUE` source text into a versioned [`Schema`].
    ///
    /// # Errors
    ///
    /// Returns [`PureExtractError::InputTooLarge`] if `source` exceeds the
    /// configured byte limit, or [`PureExtractError::Parse`] when `source`
    /// contains syntax errors.
    pub fn extract_source(&self, file: &str, source: &str) -> Result<Schema, PureExtractError> {
        self.check_input_size(file, source.len())?;

        let mut sink = VecDiagnosticSink::new();
        let (_parsed, _arena) = rscue_parser::parse_file(FileId::new(0), source, &mut sink);
        if let Some(first) = sink.diagnostics().first() {
            return Err(PureExtractError::Parse {
                file: file.to_owned(),
                message: first.message.clone(),
            });
        }

        let mut schema = Schema::empty("pure");
        if source.trim().is_empty() {
            schema.diagnostics.push(DiagnosticEntry {
                code: String::from("kyu.pure.empty_source"),
                severity: DiagnosticSeverity::Warning,
                message: String::from("source file contains no definitions"),
                span: Some(SourceSpan {
                    file: file.to_owned(),
                    range: ByteRange::new(1, 1, 0, 0),
                }),
                hint: None,
            });
        }
        Ok(schema)
    }

    fn check_input_size(&self, file: &str, actual: usize) -> Result<(), PureExtractError> {
        (actual <= self.limits.max_response_bytes)
            .then_some(())
            .ok_or_else(|| PureExtractError::InputTooLarge {
                file: file.to_owned(),
                actual,
                limit: self.limits.max_response_bytes,
            })
    }
}

#[cfg(test)]
mod tests;
