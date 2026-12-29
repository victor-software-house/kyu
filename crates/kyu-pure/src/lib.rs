//! Pure-Rust declarative `CUE` frontend for `kyu`.
//!
//! `kyu-pure` parses and extracts declarative `CUE` schemas in pure Rust with
//! no Go toolchain, no foreign calls, and no `unsafe` code in first-party
//! crates.
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support.

#![cfg_attr(docsrs, feature(doc_cfg))]

mod concrete;
mod decimal;
mod eval;
mod literal;
mod span;
mod unify;

use std::time::{Duration, Instant};

pub use concrete::eval_concrete_json;
use eval::PureLowerer;
use kyu_ir::{ByteRange, DiagnosticEntry, DiagnosticSeverity, ExtractLimits, Schema, SourceSpan};
use rscue_core::{Diagnostic, FileId, Severity, VecDiagnosticSink};
use span::LineIndex;
use thiserror::Error;

/// Failure while parsing or extracting a `CUE` schema in pure Rust.
#[derive(Debug, Error)]
pub enum PureExtractError {
    /// Syntax error from the pure-Rust `CUE` parser.
    #[error("`CUE` syntax error in `{file}`: {message}")]
    Parse {
        /// Logical source file name.
        file: String,
        /// Primary syntax error message.
        message: String,
        /// Optional source span where parsing failed.
        span: Option<SourceSpan>,
    },
    /// Dynamic `CUE` construct not supported by `kyu-pure`.
    #[error("unsupported dynamic `CUE` construct in `{file}`: {detail}; enable the `go` backend")]
    UnsupportedDynamic {
        /// Logical source file name.
        file: String,
        /// Short note on the skipped construct.
        detail: String,
        /// Optional source span where the construct appeared.
        span: Option<SourceSpan>,
    },
    /// Input size went past the cap.
    #[error("`CUE` source in `{file}` ({actual} bytes) exceeded limit ({limit} bytes)")]
    InputTooLarge {
        /// Logical source file name.
        file: String,
        /// Actual byte length of the source.
        actual: usize,
        /// Configured byte cap.
        limit: usize,
    },
    /// Run went past the deadline.
    #[error("pure `CUE` extraction in `{file}` timed out after {deadline:?}")]
    Timeout {
        /// Logical source file name.
        file: String,
        /// Configured deadline that elapsed.
        deadline: Duration,
    },
}

impl PureExtractError {
    /// Returns the stable error code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Parse {
                file: _,
                message: _,
                span: _,
            } => "kyu.pure.parse_error",
            Self::UnsupportedDynamic {
                file: _,
                detail: _,
                span: _,
            } => "kyu.pure.unsupported_dynamic",
            Self::InputTooLarge {
                file: _,
                actual: _,
                limit: _,
            } => "kyu.extract.response_too_large",
            Self::Timeout {
                file: _,
                deadline: _,
            } => "kyu.extract.timeout",
        }
    }

    /// Returns the source span associated with this error, if any.
    #[must_use]
    pub const fn span(&self) -> Option<&SourceSpan> {
        match self {
            Self::Parse {
                file: _,
                message: _,
                span,
            }
            | Self::UnsupportedDynamic {
                file: _,
                detail: _,
                span,
            } => span.as_ref(),
            Self::InputTooLarge {
                file: _,
                actual: _,
                limit: _,
            }
            | Self::Timeout {
                file: _,
                deadline: _,
            } => None,
        }
    }
}

/// Pure-Rust `CUE` schema extractor.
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

    /// Returns a copy with new limits.
    #[must_use]
    pub const fn with_limits(mut self, limits: ExtractLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the active limits.
    #[must_use]
    pub const fn limits(self) -> ExtractLimits {
        self.limits
    }

    /// Parses and extracts declarative `CUE` source text into a [`Schema`].
    ///
    /// # Errors
    ///
    /// Fails on timeout, oversize input, `CUE` syntax errors, or dynamic
    /// constructs that need `kyu-go`.
    pub fn extract_source(&self, file: &str, source: &str) -> Result<Schema, PureExtractError> {
        let started = Instant::now();
        self.check_deadline(file, started)?;
        self.check_input_size(file, source.len())?;

        let mut sink = VecDiagnosticSink::new();
        let (parsed, arena) = rscue_parser::parse_file(FileId::new(0), source, &mut sink);
        self.check_deadline(file, started)?;

        let non_errors = collect_diagnostics(file, source, sink.into_diagnostics())?;
        let mut schema =
            PureLowerer::lower_file(file, source, &parsed, &arena, started, self.limits.deadline)?;
        schema.diagnostics.extend(non_errors);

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

    fn check_deadline(&self, file: &str, started: Instant) -> Result<(), PureExtractError> {
        (started.elapsed() < self.limits.deadline)
            .then_some(())
            .ok_or_else(|| PureExtractError::Timeout {
                file: file.to_owned(),
                deadline: self.limits.deadline,
            })
    }
}

pub(crate) fn collect_diagnostics(
    file: &str,
    source: &str,
    diagnostics: Vec<Diagnostic>,
) -> Result<Vec<DiagnosticEntry>, PureExtractError> {
    let lines = LineIndex::new(file, source);
    if let Some(first_error) = diagnostics
        .iter()
        .find(|diag| matches!(diag.severity, Severity::Error))
    {
        return Err(PureExtractError::Parse {
            file: file.to_owned(),
            message: first_error.message.clone(),
            span: first_error.primary_span().map(|raw| lines.source_span(raw)),
        });
    }

    Ok(diagnostics
        .into_iter()
        .map(|diag| map_non_error_diagnostic(&lines, diag))
        .collect())
}

fn map_non_error_diagnostic(lines: &LineIndex<'_>, diag: Diagnostic) -> DiagnosticEntry {
    let span = diag.primary_span().map(|raw| lines.source_span(raw));
    let severity = match diag.severity {
        Severity::Error => DiagnosticSeverity::Error,
        Severity::Warning => DiagnosticSeverity::Warning,
        Severity::Note => DiagnosticSeverity::Note,
    };
    let code = diag.code.map_or_else(
        || String::from("kyu.pure.parser_diagnostic"),
        |raw| format!("kyu.pure.{raw}"),
    );
    let hint = diag.notes.into_iter().next();
    DiagnosticEntry {
        code,
        severity,
        message: diag.message,
        span,
        hint,
    }
}

#[cfg(test)]
mod tests;
