//! Errors produced by `kyu-codegen`.

use std::{fmt, io, path::PathBuf};

use thiserror::Error;
use toml::de::Error as TomlError;

/// Stale generated file paths discovered during `--check`.
#[derive(Debug)]
pub(crate) struct StaleFiles(pub(crate) Vec<String>);

impl fmt::Display for StaleFiles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join(", "))
    }
}

/// Failure during `kyu-codegen` schema loading, rendering, or drift checking.
#[derive(Debug, Error)]
pub(crate) enum CodegenError {
    /// Invalid command-line arguments.
    #[error("invalid arguments: {detail}")]
    Usage {
        /// Explanation of the expected CLI flags.
        detail: &'static str,
    },
    /// Failed to read a schema source file.
    #[error("failed to read {}: {source}", path.display())]
    Read {
        /// File path that could not be read.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Failed to parse a TOML schema file.
    #[error("failed to parse {}: {source}", path.display())]
    ParseToml {
        /// File path whose TOML failed to parse.
        path: PathBuf,
        /// Underlying TOML decode error.
        #[source]
        source: TomlError,
    },
    /// Schema data failed semantic checks.
    #[error("invalid schema data: {detail}")]
    Validation {
        /// Semantic error detail.
        detail: String,
    },
    /// Generated tokens failed `syn::parse_file`.
    #[error("generated Rust for {path} failed to parse: {source}")]
    Format {
        /// Target file path.
        path: String,
        /// Underlying `syn` parse error.
        #[source]
        source: syn::Error,
    },
    /// Failed to write generated output.
    #[error("failed to write {}: {source}", path.display())]
    Write {
        /// Destination file or directory path.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Generated files on disk differ from the current schema.
    #[error("generated files are out of date ({0}); run `mise run codegen`")]
    OutOfDate(StaleFiles),
}
