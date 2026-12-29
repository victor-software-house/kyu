//! CLI execution errors for `kyu`.

use std::io;

use kyu_config::ConfigError;
use kyu_emit::EmitError;
use kyu_extract::ExtractError;
use thiserror::Error;

/// Failure returned by `kyu` CLI command execution.
#[derive(Debug, Error)]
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
    /// Failed to write a generated Rust module to disk.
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
    #[error("target `package` filter `{package}` for `{schema}` is not yet supported")]
    UnsupportedPackageFilter {
        /// Schema path from the target entry.
        schema: String,
        /// Configured `CUE` package name.
        package: String,
    },
    /// Schema input points to a directory rather than a single `.cue` file
    /// while using the `pure` backend.
    #[error("directory schema input `{path}` is not yet supported; pass a `.cue` file")]
    DirectorySchemaUnsupported {
        /// Directory path passed as schema input.
        path: String,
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
