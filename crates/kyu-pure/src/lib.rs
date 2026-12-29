//! Pure-Rust `CUE` frontend for `kyu`.
//!
//! `kyu-pure` parses `CUE` files in pure Rust with no Go toolchain, no foreign
//! calls, and no `unsafe` code in first-party crates.
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support.

#![cfg_attr(docsrs, feature(doc_cfg))]

use std::time::{Duration, Instant};

use kyu_ir::{ByteRange, DiagnosticEntry, DiagnosticSeverity, ExtractLimits, Schema, SourceSpan};
use rscue_core::{Diagnostic, FileId, Severity, Span, VecDiagnosticSink};
use thiserror::Error;

/// Failure while parsing a `CUE` schema in pure Rust.
#[derive(Debug, Error)]
pub enum PureExtractError {
    /// Syntax error from the pure-Rust `CUE` parser.
    #[error("`CUE` syntax error in `{file}`: {message}")]
    Parse {
        /// Logical source file name.
        file: String,
        /// Primary syntax error message.
        message: String,
    },
    /// Dynamic `CUE` construct not supported by `kyu-pure`.
    #[error("unsupported dynamic `CUE` construct in `{file}`: {detail}; enable the `go` backend")]
    UnsupportedDynamic {
        /// Logical source file name.
        file: String,
        /// Short note on the skipped construct.
        detail: String,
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
            } => "kyu.pure.parse_error",
            Self::UnsupportedDynamic { file: _, detail: _ } => "kyu.pure.unsupported_dynamic",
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

    /// Parses `CUE` source text into a [`Schema`].
    ///
    /// # Errors
    ///
    /// Fails on timeout, oversize input, or `CUE` syntax errors.
    pub fn extract_source(&self, file: &str, source: &str) -> Result<Schema, PureExtractError> {
        let started = Instant::now();
        self.check_deadline(file, started)?;
        self.check_input_size(file, source.len())?;

        let mut sink = VecDiagnosticSink::new();
        let (_parsed, _arena) = rscue_parser::parse_file(FileId::new(0), source, &mut sink);
        self.check_deadline(file, started)?;

        let mut schema = Schema::empty("pure");
        let non_errors = collect_diagnostics(file, source, sink.into_diagnostics())?;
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

fn collect_diagnostics(
    file: &str,
    source: &str,
    diagnostics: Vec<Diagnostic>,
) -> Result<Vec<DiagnosticEntry>, PureExtractError> {
    if let Some(first_error) = diagnostics
        .iter()
        .find(|diag| matches!(diag.severity, Severity::Error))
    {
        return Err(PureExtractError::Parse {
            file: file.to_owned(),
            message: first_error.message.clone(),
        });
    }

    Ok(diagnostics
        .into_iter()
        .map(|diag| map_non_error_diagnostic(file, source, diag))
        .collect())
}

fn map_non_error_diagnostic(file: &str, source: &str, diag: Diagnostic) -> DiagnosticEntry {
    let span = diag
        .primary_span()
        .map(|raw_span| to_source_span(file, source, raw_span));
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

fn to_source_span(file: &str, source: &str, span: Span) -> SourceSpan {
    let start = usize::try_from(span.start)
        .unwrap_or(usize::MAX)
        .min(source.len());
    let end = usize::try_from(span.end)
        .unwrap_or(usize::MAX)
        .min(source.len())
        .max(start);
    let prefix = source.as_bytes().get(..start).unwrap_or_default();
    let line = u32::try_from(prefix.split(|&byte| byte == b'\n').count()).unwrap_or(u32::MAX);
    let col_bytes = prefix
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(prefix.len(), |pos| prefix.len().saturating_sub(pos + 1));
    let column = u32::try_from(col_bytes)
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    SourceSpan {
        file: file.to_owned(),
        range: ByteRange::new(line, column, start, end),
    }
}

#[cfg(test)]
mod tests;
