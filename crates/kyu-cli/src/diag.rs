//! CLI error rendering via `#[derive(ctl_core::Diagnostic)]`.

use std::{error::Error as StdError, fs, num::NonZeroU8, path::Path};

use ctl_core::diagnostic::{DiagnosticError, LabeledSpan, SourceText};
use kyu_ir::SourceSpan;
use thiserror::Error;

use crate::CliError;

/// CLI error built from [`CliError`] and optional source lines.
#[derive(Debug, Error, ctl_core::Diagnostic)]
#[error("{message}")]
#[diagnostic(
    severity = error,
    title { #(message) },
)]
struct DerivedCliDiagnostic {
    #[diagnostic(code)]
    code: String,
    #[diagnostic(exit_code)]
    exit_code: NonZeroU8,
    message: String,
    #[diagnostic(help)]
    help: String,
    #[diagnostic(source_text)]
    source_text: Option<SourceText>,
    #[diagnostic(primary_span)]
    primary_span: Option<LabeledSpan>,
    #[diagnostic(cause)]
    causes: Vec<String>,
}

/// Turns [`CliError`] into a boxed [`DiagnosticError`] with help text and
/// spans.
#[must_use]
pub(crate) fn into_diagnostic_error(err: &CliError, base_dir: &Path) -> DiagnosticError {
    let entry = err.catalog_entry();
    let code = err.code().to_owned();
    let exit_code = NonZeroU8::new(entry.exit_code()).unwrap_or(NonZeroU8::MIN);
    let help = entry.help().to_owned();
    let message = err.to_string();

    let (source_text, primary_span) = err
        .span()
        .map_or((None, None), |span| load_span(span, base_dir));

    let mut causes = Vec::new();
    let mut current: Option<&dyn StdError> = err.source();
    while let Some(cause) = current {
        causes.push(cause.to_string());
        current = cause.source();
    }

    DiagnosticError::from_diagnostic(DerivedCliDiagnostic {
        code,
        exit_code,
        message,
        help,
        source_text,
        primary_span,
        causes,
    })
}

fn load_span(span: &SourceSpan, base_dir: &Path) -> (Option<SourceText>, Option<LabeledSpan>) {
    let file_path = Path::new(&span.file);
    let raw_text = fs::read_to_string(file_path)
        .or_else(|_| fs::read_to_string(base_dir.join(file_path)))
        .ok();

    let line = usize::try_from(span.range.line).ok().filter(|n| *n > 0);
    let column = usize::try_from(span.range.column).ok().filter(|n| *n > 0);

    let (source_text, byte_range) = raw_text.map_or((None, None), |text| {
        let len = text.len();
        let start = span.range.byte_start;
        let end = span.range.byte_end;
        let range = (start < end && end <= len).then_some(start..end);
        let src = SourceText::builder()
            .name(span.file.as_str())
            .text(text)
            .build();
        (Some(src), range)
    });

    let labeled = LabeledSpan::builder()
        .source(span.file.as_str())
        .maybe_range(byte_range)
        .maybe_line(line)
        .maybe_column(column)
        .build();

    (source_text, Some(labeled))
}
