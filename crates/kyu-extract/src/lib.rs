//! Shared `Extractor` trait over `kyu-pure` and `kyu-go`.
//!
//! `kyu-extract` defines requests, bounds, and the [`Extractor`] trait so
//! callers can switch between pure Rust (`kyu-pure`) and opt-in Go (`kyu-go`)
//! with the same API.
//!
//! ## Cargo features
//!
//! - `pure` *(default)*: enables [`PureExtractor`] via `kyu-pure`.
//! - `go`: enables [`GoExtractor`] via `kyu-go`.
//! - `vet`: enables [`VetRequest`] checks via `kyu-go/vet`.

#![cfg_attr(docsrs, feature(doc_cfg))]

use std::path::PathBuf;

#[cfg(feature = "vet")]
#[cfg_attr(docsrs, doc(cfg(feature = "vet")))]
pub use kyu_go::VetRequest;
#[cfg(feature = "go")]
#[cfg_attr(docsrs, doc(cfg(feature = "go")))]
pub use kyu_go::{GoExtractError, GoExtractor};
pub use kyu_ir::ExtractLimits;
use kyu_ir::{Schema, SourceSpan};
#[cfg(feature = "pure")]
#[cfg_attr(docsrs, doc(cfg(feature = "pure")))]
pub use kyu_pure::{PureExtractError, PureExtractor};
use thiserror::Error;

/// Input source for one schema extraction run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtractInput {
    /// Inline `CUE` source text with a logical file name.
    Source {
        /// Logical file name or path.
        file: String,
        /// Inline `CUE` source text.
        source: String,
    },
    /// Directory containing a `CUE` package (requires the `go` backend).
    Directory {
        /// Path to the `CUE` package directory.
        dir: PathBuf,
        /// Optional package selector name.
        package: Option<String>,
    },
}

/// Input and bounds for one schema extraction run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractRequest {
    /// Source file or package directory to extract.
    pub input: ExtractInput,
    /// Time and byte caps for this run.
    pub limits: ExtractLimits,
}

impl ExtractRequest {
    /// Builds an in-memory request from a file name and source text.
    #[must_use]
    pub fn from_source(file: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            input: ExtractInput::Source {
                file: file.into(),
                source: source.into(),
            },
            limits: ExtractLimits::default(),
        }
    }

    /// Builds a package directory request for multi-file `CUE` modules.
    #[must_use]
    pub fn from_dir(dir: impl Into<PathBuf>, package: Option<String>) -> Self {
        Self {
            input: ExtractInput::Directory {
                dir: dir.into(),
                package,
            },
            limits: ExtractLimits::default(),
        }
    }

    /// Sets custom caps for this request.
    #[must_use]
    pub const fn with_limits(mut self, limits: ExtractLimits) -> Self {
        self.limits = limits;
        self
    }
}

/// Shared error across pure-Rust and Go backends.
#[derive(Debug, Error)]
pub enum ExtractError {
    /// Failure from `kyu-pure`.
    #[cfg(feature = "pure")]
    #[cfg_attr(docsrs, doc(cfg(feature = "pure")))]
    #[error(transparent)]
    Pure(#[from] PureExtractError),
    /// Failure from `kyu-go`.
    #[cfg(feature = "go")]
    #[cfg_attr(docsrs, doc(cfg(feature = "go")))]
    #[error(transparent)]
    Go(#[from] GoExtractError),
    /// No extractor feature was turned on.
    #[error("no extraction backend enabled; enable `pure` or `go`")]
    NoBackend,
}

impl ExtractError {
    /// Returns the stable error code for this failure.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            #[cfg(feature = "pure")]
            Self::Pure(err) => err.code(),
            #[cfg(feature = "go")]
            Self::Go(err) => err.code(),
            Self::NoBackend => "kyu.extract.no_backend",
        }
    }

    /// Returns the `CUE` source span attached to this error, if any.
    #[must_use]
    pub const fn span(&self) -> Option<&SourceSpan> {
        match self {
            #[cfg(feature = "pure")]
            Self::Pure(err) => err.span(),
            #[cfg(feature = "go")]
            Self::Go(err) => err.span(),
            Self::NoBackend => None,
        }
    }
}

/// Shared trait for `kyu` schema frontends.
pub trait Extractor {
    /// Extracts a `CUE` request into a [`Schema`].
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError`] if parsing, checks, or caps fail.
    fn extract(&self, request: &ExtractRequest) -> Result<Schema, ExtractError>;

    /// Evaluates concrete `CUE` text (such as `.config/kyu.cue`) into JSON.
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError`] if parsing or evaluation fails.
    fn eval_cue_json(&self, file: &str, source: &str) -> Result<String, ExtractError>;
}

#[cfg(feature = "pure")]
impl Extractor for PureExtractor {
    fn extract(&self, request: &ExtractRequest) -> Result<Schema, ExtractError> {
        let extractor = self.with_limits(request.limits);
        match &request.input {
            ExtractInput::Source { file, source } => extractor
                .extract_source(file, source)
                .map_err(ExtractError::from),
            ExtractInput::Directory { dir, package: _ } => {
                Err(ExtractError::Pure(PureExtractError::UnsupportedDynamic {
                    file: dir.display().to_string(),
                    detail: String::from("directory package loading"),
                    span: None,
                }))
            }
        }
    }

    fn eval_cue_json(&self, file: &str, source: &str) -> Result<String, ExtractError> {
        kyu_pure::eval_concrete_json(file, source).map_err(ExtractError::from)
    }
}

#[cfg(feature = "go")]
impl Extractor for GoExtractor {
    fn extract(&self, request: &ExtractRequest) -> Result<Schema, ExtractError> {
        let extractor = self.with_limits(request.limits);
        match &request.input {
            ExtractInput::Source { file, source } => extractor
                .extract_source(file, source)
                .map_err(ExtractError::from),
            ExtractInput::Directory { dir, package } => extractor
                .extract_dir(dir, package.as_deref())
                .map_err(ExtractError::from),
        }
    }

    fn eval_cue_json(&self, file: &str, source: &str) -> Result<String, ExtractError> {
        self.eval_json(file, source).map_err(ExtractError::from)
    }
}

/// Evaluates a `.cue` config file into JSON using `kyu-pure` first, falling
/// back to `kyu-go` on dynamic constructs when feature `go` is enabled.
///
/// # Errors
///
/// Returns [`ExtractError::NoBackend`] when neither `pure` nor `go` is enabled,
/// or the active backend's error on invalid `CUE`.
pub fn eval_cue_config(file: &str, source: &str) -> Result<String, ExtractError> {
    #[cfg(feature = "pure")]
    {
        match kyu_pure::eval_concrete_json(file, source) {
            Ok(json) => Ok(json),
            #[cfg(feature = "go")]
            Err(PureExtractError::UnsupportedDynamic {
                file: _,
                detail: _,
                span: _,
            }) => GoExtractor::new()
                .eval_json(file, source)
                .map_err(ExtractError::from),
            Err(err) => Err(ExtractError::from(err)),
        }
    }
    #[cfg(all(not(feature = "pure"), feature = "go"))]
    {
        GoExtractor::new()
            .eval_json(file, source)
            .map_err(ExtractError::from)
    }
    #[cfg(all(not(feature = "pure"), not(feature = "go")))]
    {
        let _ = (file, source);
        Err(ExtractError::NoBackend)
    }
}

#[cfg(test)]
mod tests;
