//! Opt-in Go `cuelang.org/go` extraction and `cue vet` backend for `kyu`.
//!
//! `kyu-go` encapsulates all Go foreign function interface (`FFI`) calls behind
//! safe Rust APIs with bounded deadlines and response size limits.
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support.
//! - `vet`: enables round-trip JSON validation against `CUE` schemas.

#![cfg_attr(docsrs, feature(doc_cfg))]

use std::time::Duration;

pub use kyu_ir::ExtractLimits;
use kyu_ir::Schema;
use thiserror::Error;

/// Failure reported by the Go extraction or `cue vet` backend.
#[derive(Debug, Error)]
pub enum GoExtractError {
    /// The Go `c-archive` bridge is not active in this build (such as `docs.rs`
    /// or before the Go bridge is compiled).
    #[error("Go CUE backend is unavailable in this build: {reason}")]
    Unavailable {
        /// Human-readable explanation of why the Go bridge is absent.
        reason: &'static str,
    },
    /// Extraction exceeded the configured deadline.
    #[error("Go extraction timed out after {deadline:?}")]
    Timeout {
        /// Configured deadline that elapsed.
        deadline: Duration,
    },
    /// Serialized `IR` response exceeded `max_response_bytes`.
    #[error("Go extraction response ({actual} bytes) exceeded limit ({limit} bytes)")]
    ResponseTooLarge {
        /// Size of the response produced by Go.
        actual: usize,
        /// Configured maximum response size.
        limit: usize,
    },
}

impl GoExtractError {
    /// Returns the stable dot-namespaced diagnostic code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unavailable { reason: _ } => "kyu.go.unavailable",
            Self::Timeout { deadline: _ } => "kyu.extract.timeout",
            Self::ResponseTooLarge {
                actual: _,
                limit: _,
            } => "kyu.extract.response_too_large",
        }
    }
}

/// Request payload for round-trip `cue vet` checks against a `CUE` schema.
#[cfg(feature = "vet")]
#[cfg_attr(docsrs, doc(cfg(feature = "vet")))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VetRequest {
    /// Logical or repository-relative schema path.
    pub schema_path: String,
    /// JSON payload bytes to validate against the schema.
    pub payload_json: Vec<u8>,
}

#[cfg(feature = "vet")]
impl VetRequest {
    /// Builds a new [`VetRequest`].
    #[must_use]
    pub fn new(schema_path: impl Into<String>, payload_json: impl Into<Vec<u8>>) -> Self {
        Self {
            schema_path: schema_path.into(),
            payload_json: payload_json.into(),
        }
    }
}

/// Opt-in Go `cuelang.org/go` schema extractor.
#[derive(Clone, Copy, Debug, Default)]
pub struct GoExtractor {
    limits: ExtractLimits,
}

impl GoExtractor {
    /// Creates a new [`GoExtractor`] with default [`ExtractLimits`].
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

    /// Extracts a `CUE` schema through the Go `c-archive` bridge.
    ///
    /// # Errors
    ///
    /// Returns [`GoExtractError::ResponseTooLarge`] if `source` exceeds the
    /// configured limit, or [`GoExtractError::Unavailable`] when the Go bridge
    /// is not built.
    pub const fn extract_source(
        &self,
        _file: &str,
        source: &str,
    ) -> Result<Schema, GoExtractError> {
        if source.len() > self.limits.max_response_bytes {
            return Err(GoExtractError::ResponseTooLarge {
                actual: source.len(),
                limit: self.limits.max_response_bytes,
            });
        }
        Err(GoExtractError::Unavailable {
            reason: "Go c-archive bridge is wired in KYU-004",
        })
    }

    /// Validates JSON payload bytes against a `CUE` schema through Go `cue
    /// vet`.
    ///
    /// # Errors
    ///
    /// Returns [`GoExtractError`] if the Go bridge is unavailable or limits
    /// fail.
    #[cfg(feature = "vet")]
    #[cfg_attr(docsrs, doc(cfg(feature = "vet")))]
    pub const fn vet(&self, request: &VetRequest) -> Result<(), GoExtractError> {
        if request.payload_json.len() > self.limits.max_response_bytes {
            return Err(GoExtractError::ResponseTooLarge {
                actual: request.payload_json.len(),
                limit: self.limits.max_response_bytes,
            });
        }
        Err(GoExtractError::Unavailable {
            reason: "Go cue vet bridge is wired in KYU-004",
        })
    }
}

#[cfg(test)]
mod tests;
