//! CLI execution errors for `kyu`.

use std::io;

use kyu_config::ConfigError;
use kyu_emit::EmitError;
use kyu_extract::ExtractError;
use kyu_ir::SourceSpan;
use thiserror::Error;

#[cfg(feature = "diagnostics")]
use crate::assets::ErrorCatalogEntry;

/// Failure returned by `kyu` CLI command execution.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum CliError {
    /// Failed to read an input or config file from disk.
    #[error("failed to read `{path}`")]
    ReadFile {
        /// Path that failed to read.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Failed to write a generated Rust module or scaffolded file to disk.
    #[error("failed to write `{path}`")]
    WriteFile {
        /// Destination path that failed to write.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Required `--schema` path (or `[[targets]]`) was omitted.
    #[error("no schema given; pass `--schema <PATH>` or configure `[[targets]]`")]
    MissingSchema,
    /// Required `--out` path was omitted.
    #[error("no output path given; pass `--out <PATH>`")]
    MissingOutput,
    /// One or more generated Rust files are missing or differ from the schema
    /// output.
    #[error("generated module(s) out of date: {paths}; run `kyu generate`")]
    Drift {
        /// Comma-separated backtick-quoted paths of missing or stale modules.
        paths: String,
    },
    /// Two configured targets resolved to the same output path.
    #[error("duplicate target output path `{path}`")]
    DuplicateTargetOutput {
        /// Colliding output file path.
        path: String,
    },
    /// A target configured a `package` filter while using the `pure` backend.
    #[error(
        "target `package` filter `{package}` for `{schema}` requires `--backend go` on a directory schema"
    )]
    UnsupportedPackageFilter {
        /// Schema path from the target entry.
        schema: String,
        /// Configured `CUE` package name.
        package: String,
    },
    /// Schema input points to a directory rather than a single `.cue` file
    /// while using the `pure` backend.
    #[error(
        "directory schema input `{path}` requires `--backend go`; pass a `.cue` file or enable `go`"
    )]
    DirectorySchemaUnsupported {
        /// Directory path passed as schema input.
        path: String,
    },
    /// `kyu init` refused to overwrite an existing file without `--force`.
    #[error("refusing to overwrite existing file `{path}`; pass `--force` to replace")]
    InitFileExists {
        /// Existing file path.
        path: String,
    },
    /// Requested CLI command requires a disabled Cargo feature.
    #[error("command requires the `{feature}` Cargo feature on `kyu-cli`")]
    FeatureDisabled {
        /// Disabled Cargo feature name.
        feature: &'static str,
    },
    /// One or more JSON payloads failed `cue vet` validation.
    #[error("`{payload}` failed `cue vet` against `{schema}`: {detail}")]
    VetFailed {
        /// Payload path that failed validation.
        payload: String,
        /// Schema path used for validation.
        schema: String,
        /// Underlying `CUE` validation failure summary.
        detail: String,
        /// Optional `CUE` source span.
        span: Option<SourceSpan>,
    },
    /// Configuration decoding failed.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// Schema extraction failed.
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// Code emission failed.
    #[error(transparent)]
    Emit(#[from] EmitError),
}

impl CliError {
    /// Returns the stable dot-namespaced diagnostic code for this error.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Config(err) => err.code(),
            Self::Extract(err) => err.code(),
            Self::Emit(err) => err.code(),
            Self::ReadFile { path: _, source: _ } => "kyu.cli.io.read",
            Self::WriteFile { path: _, source: _ } => "kyu.cli.io.write",
            Self::MissingSchema => "kyu.cli.missing_schema",
            Self::MissingOutput => "kyu.cli.missing_output",
            Self::Drift { paths: _ } => "kyu.codegen.drift",
            Self::DuplicateTargetOutput { path: _ } => "kyu.cli.duplicate_output",
            Self::UnsupportedPackageFilter {
                schema: _,
                package: _,
            } => "kyu.cli.unsupported_package",
            Self::DirectorySchemaUnsupported { path: _ } => "kyu.cli.directory_schema",
            Self::InitFileExists { path: _ } => "kyu.cli.init.exists",
            Self::FeatureDisabled { feature: _ } => "kyu.feature_disabled",
            Self::VetFailed {
                payload: _,
                schema: _,
                detail: _,
                span: _,
            } => "kyu.vet.failed",
        }
    }

    /// Returns the `CUE` or config source span attached to this failure, if
    /// any.
    #[must_use]
    pub fn span(&self) -> Option<&SourceSpan> {
        match self {
            Self::Config(err) => err.span(),
            Self::Extract(err) => err.span(),
            Self::Emit(err) => err.span(),
            Self::VetFailed {
                payload: _,
                schema: _,
                detail: _,
                span,
            } => span.as_ref(),
            Self::ReadFile { path: _, source: _ }
            | Self::WriteFile { path: _, source: _ }
            | Self::MissingSchema
            | Self::MissingOutput
            | Self::Drift { paths: _ }
            | Self::DuplicateTargetOutput { path: _ }
            | Self::UnsupportedPackageFilter {
                schema: _,
                package: _,
            }
            | Self::DirectorySchemaUnsupported { path: _ }
            | Self::InitFileExists { path: _ }
            | Self::FeatureDisabled { feature: _ } => None,
        }
    }

    /// Looks up the compiled catalog entry for this error category.
    #[cfg(feature = "diagnostics")]
    #[must_use]
    pub(crate) fn catalog_entry(&self) -> ErrorCatalogEntry {
        match self {
            Self::ReadFile { path: _, source: _ } => ErrorCatalogEntry::read_file(),
            Self::WriteFile { path: _, source: _ } => ErrorCatalogEntry::write_file(),
            Self::MissingSchema => ErrorCatalogEntry::missing_schema(),
            Self::MissingOutput => ErrorCatalogEntry::missing_output(),
            Self::Drift { paths: _ } => ErrorCatalogEntry::drift(),
            Self::DuplicateTargetOutput { path: _ } => ErrorCatalogEntry::duplicate_output(),
            Self::UnsupportedPackageFilter {
                schema: _,
                package: _,
            } => ErrorCatalogEntry::unsupported_package(),
            Self::DirectorySchemaUnsupported { path: _ } => ErrorCatalogEntry::directory_schema(),
            Self::InitFileExists { path: _ } => ErrorCatalogEntry::init_exists(),
            Self::FeatureDisabled { feature: _ } => ErrorCatalogEntry::feature_disabled(),
            Self::VetFailed {
                payload: _,
                schema: _,
                detail: _,
                span: _,
            } => ErrorCatalogEntry::vet_failed(),
            Self::Config(_) => ErrorCatalogEntry::config_failed(),
            Self::Extract(_) => ErrorCatalogEntry::extract_failed(),
            Self::Emit(_) => ErrorCatalogEntry::emit_failed(),
        }
    }
}
