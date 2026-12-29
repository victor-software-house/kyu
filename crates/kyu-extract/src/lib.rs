//! Shared `Extractor` trait over `kyu-pure` and `kyu-go`.
//!
//! `kyu-extract` defines requests, bounds, and the [`Extractor`] trait.
//! Callers can swap pure Rust and opt-in Go backends with the same API.
//!
//! ## Cargo features
//!
//! - `pure` *(default)*: enables [`PureExtractor`] via `kyu-pure`.
//! - `go`: enables [`GoExtractor`] via `kyu-go`.
//! - `vet`: enables [`VetRequest`] checks via `kyu-go/vet`.

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "vet")]
#[cfg_attr(docsrs, doc(cfg(feature = "vet")))]
pub use kyu_go::VetRequest;
#[cfg(feature = "go")]
#[cfg_attr(docsrs, doc(cfg(feature = "go")))]
pub use kyu_go::{GoExtractError, GoExtractor};
pub use kyu_ir::ExtractLimits;
use kyu_ir::Schema;
#[cfg(feature = "pure")]
#[cfg_attr(docsrs, doc(cfg(feature = "pure")))]
pub use kyu_pure::{PureExtractError, PureExtractor};
use thiserror::Error;

/// Input for one schema extraction run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractRequest {
    /// Logical file name or path.
    pub file: String,
    /// Inline `CUE` source text.
    pub source: String,
    /// Time and byte caps for this run.
    pub limits: ExtractLimits,
}

impl ExtractRequest {
    /// Builds an in-memory request from a file name and source text.
    #[must_use]
    pub fn from_source(file: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            source: source.into(),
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
    /// Returns the error code for this failure.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            #[cfg(feature = "pure")]
            Self::Pure(err) => err.code(),
            #[cfg(feature = "go")]
            Self::Go(err) => err.code(),
            Self::NoBackend => "kyu.extract.no_backend",
        }
    }
}

/// Shared trait for `kyu` schema frontends.
pub trait Extractor {
    /// Extracts a `CUE` source request into a [`Schema`].
    ///
    /// # Errors
    ///
    /// Returns [`ExtractError`] if parsing, checks, or caps fail.
    fn extract(&self, request: &ExtractRequest) -> Result<Schema, ExtractError>;
}

#[cfg(feature = "pure")]
impl Extractor for PureExtractor {
    fn extract(&self, request: &ExtractRequest) -> Result<Schema, ExtractError> {
        self.with_limits(request.limits)
            .extract_source(&request.file, &request.source)
            .map_err(ExtractError::from)
    }
}

#[cfg(feature = "go")]
impl Extractor for GoExtractor {
    fn extract(&self, request: &ExtractRequest) -> Result<Schema, ExtractError> {
        self.with_limits(request.limits)
            .extract_source(&request.file, &request.source)
            .map_err(ExtractError::from)
    }
}

#[cfg(test)]
mod tests;
