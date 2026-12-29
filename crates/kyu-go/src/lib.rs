//! Opt-in Go `cuelang.org/go` extraction and `cue vet` backend for `kyu`.
//!
//! `kyu-go` compiles a small Go `c-archive` from source and wraps all foreign
//! calls behind safe Rust APIs with bounded deadlines and byte caps.
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support.
//! - `vet`: enables round-trip JSON checks against `CUE` schemas.

#![cfg_attr(docsrs, feature(doc_cfg))]

mod ffi;

use std::{path::Path, time::Duration};

pub use kyu_ir::ExtractLimits;
use kyu_ir::{Schema, SourceSpan};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured failure reported by the Go `cuelang.org/go` bridge.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CueFailure {
    /// Stable machine error code returned by the Go bridge.
    pub code: String,
    /// Error message from `cuelang.org/go`.
    pub message: String,
    /// Optional `CUE` source span.
    #[serde(default)]
    pub span: Option<SourceSpan>,
}

/// Failure reported by the Go extraction or `cue vet` backend.
#[derive(Debug, Error)]
pub enum GoExtractError {
    /// The Go `c-archive` bridge is not active in this build (such as
    /// `docs.rs`).
    #[error("Go CUE backend is unavailable in this build: {reason}")]
    Unavailable {
        /// Short explanation of why the Go bridge is absent.
        reason: &'static str,
    },
    /// Extraction went past the set deadline.
    #[error("Go extraction timed out after {deadline:?}")]
    Timeout {
        /// Configured deadline that elapsed.
        deadline: Duration,
    },
    /// Serialized `IR` response went past `max_response_bytes`.
    #[error("Go extraction response ({actual} bytes) exceeded limit ({limit} bytes)")]
    ResponseTooLarge {
        /// Size of the response or input in bytes.
        actual: usize,
        /// Configured maximum size in bytes.
        limit: usize,
    },
    /// Go `cuelang.org/go` reported a parse, load, or eval error.
    #[error("Go CUE error ({}): {}", .0.code, .0.message)]
    Eval(CueFailure),
    /// Go `cue vet` rejected a JSON payload against a schema.
    #[error("Go `cue vet` failed: {}", .0.message)]
    Vet(CueFailure),
    /// Wire encoding, decoding, or C ABI transport error.
    #[error("Go bridge error: {message}")]
    Bridge {
        /// Failure detail.
        message: String,
    },
}

impl GoExtractError {
    /// Returns the stable dot-namespaced code for this error.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Unavailable { reason: _ } => "kyu.go.unavailable",
            Self::Timeout { deadline: _ } => "kyu.extract.timeout",
            Self::ResponseTooLarge {
                actual: _,
                limit: _,
            } => "kyu.extract.response_too_large",
            Self::Eval(failure) => failure.code.as_str(),
            Self::Vet(_) => "kyu.go.vet_error",
            Self::Bridge { message: _ } => "kyu.go.bridge_error",
        }
    }

    /// Returns the `CUE` source span attached to this error, if any.
    #[must_use]
    pub const fn span(&self) -> Option<&SourceSpan> {
        match self {
            Self::Eval(failure) | Self::Vet(failure) => failure.span.as_ref(),
            Self::Unavailable { reason: _ }
            | Self::Timeout { deadline: _ }
            | Self::ResponseTooLarge {
                actual: _,
                limit: _,
            }
            | Self::Bridge { message: _ } => None,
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
    /// Inline `CUE` schema source (empty when `schema_dir` is set).
    pub schema_source: Option<String>,
    /// Optional schema package directory on disk.
    pub schema_dir: Option<String>,
    /// Optional definition selector such as `#Service`.
    pub definition: Option<String>,
    /// JSON payload bytes to validate against the schema.
    pub payload_json: Vec<u8>,
}

#[cfg(feature = "vet")]
impl VetRequest {
    /// Builds a new [`VetRequest`] with inline schema source.
    #[must_use]
    pub fn from_source(
        schema_path: impl Into<String>,
        schema_source: impl Into<String>,
        payload_json: impl Into<Vec<u8>>,
    ) -> Self {
        Self {
            schema_path: schema_path.into(),
            schema_source: Some(schema_source.into()),
            schema_dir: None,
            definition: None,
            payload_json: payload_json.into(),
        }
    }

    /// Builds a new [`VetRequest`] targeting a schema directory on disk.
    #[must_use]
    pub fn new(schema_path: impl Into<String>, payload_json: impl Into<Vec<u8>>) -> Self {
        let dir = schema_path.into();
        Self {
            schema_path: dir.clone(),
            schema_source: None,
            schema_dir: Some(dir),
            definition: None,
            payload_json: payload_json.into(),
        }
    }

    /// Sets the target `CUE` definition selector (for example `#Service`).
    #[must_use]
    pub fn with_definition(mut self, definition: impl Into<String>) -> Self {
        self.definition = Some(definition.into());
        self
    }
}

#[derive(Serialize)]
struct WireExtractRequest<'a> {
    mode: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    file: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    source: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    dir: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    package: &'a str,
    deadline_ms: u64,
    max_response_bytes: u64,
}

#[cfg(feature = "vet")]
#[derive(Serialize)]
struct WireVetRequest<'a> {
    #[serde(skip_serializing_if = "str::is_empty")]
    schema_file: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    schema_source: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    schema_dir: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    definition: &'a str,
    payload_json: &'a str,
    deadline_ms: u64,
    max_response_bytes: u64,
}

#[derive(Deserialize)]
struct WireResponse {
    ok: bool,
    #[serde(default)]
    schema: Option<Schema>,
    #[serde(default)]
    json: Option<String>,
    #[serde(default)]
    error: Option<CueFailure>,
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

    /// Returns a copy with updated execution limits.
    #[must_use]
    pub const fn with_limits(mut self, limits: ExtractLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the active execution limits.
    #[must_use]
    pub const fn limits(self) -> ExtractLimits {
        self.limits
    }

    /// Extracts inline `CUE` source text through the Go `c-archive` bridge.
    ///
    /// # Errors
    ///
    /// Fails if limits are exceeded, the Go bridge is unavailable, or
    /// `cuelang.org/go` reports a parse or eval error.
    pub fn extract_source(&self, file: &str, source: &str) -> Result<Schema, GoExtractError> {
        self.check_input_size(source.len())?;
        let req = WireExtractRequest {
            mode: "extract-source",
            file,
            source,
            dir: "",
            package: "",
            deadline_ms: self.deadline_ms(),
            max_response_bytes: self.max_bytes_u64(),
        };
        let resp = self.run_extract(&req)?;
        resp.schema.ok_or_else(|| GoExtractError::Bridge {
            message: String::from("Go bridge returned ok without schema payload"),
        })
    }

    /// Loads and extracts a `CUE` package directory with full module and import
    /// resolution.
    ///
    /// # Errors
    ///
    /// Fails if limits are exceeded, the Go bridge is unavailable, or package
    /// loading fails.
    pub fn extract_dir(&self, dir: &Path, package: Option<&str>) -> Result<Schema, GoExtractError> {
        let dir_str = dir.to_string_lossy();
        let req = WireExtractRequest {
            mode: "extract-dir",
            file: "",
            source: "",
            dir: dir_str.as_ref(),
            package: package.unwrap_or(""),
            deadline_ms: self.deadline_ms(),
            max_response_bytes: self.max_bytes_u64(),
        };
        let resp = self.run_extract(&req)?;
        resp.schema.ok_or_else(|| GoExtractError::Bridge {
            message: String::from("Go bridge returned ok without schema payload"),
        })
    }

    /// Evaluates concrete `CUE` source text (including imports and expressions)
    /// into canonical JSON text.
    ///
    /// # Errors
    ///
    /// Fails if limits are exceeded, the Go bridge is unavailable, or
    /// evaluation fails.
    pub fn eval_json(&self, file: &str, source: &str) -> Result<String, GoExtractError> {
        self.check_input_size(source.len())?;
        let req = WireExtractRequest {
            mode: "eval-json",
            file,
            source,
            dir: "",
            package: "",
            deadline_ms: self.deadline_ms(),
            max_response_bytes: self.max_bytes_u64(),
        };
        let resp = self.run_extract(&req)?;
        resp.json.ok_or_else(|| GoExtractError::Bridge {
            message: String::from("Go bridge returned ok without JSON payload"),
        })
    }

    /// Validates JSON payload bytes against a `CUE` schema through Go `cue
    /// vet`.
    ///
    /// # Errors
    ///
    /// Fails on size limit, bridge absence, invalid JSON, or `cue vet`
    /// rejection.
    #[cfg(feature = "vet")]
    #[cfg_attr(docsrs, doc(cfg(feature = "vet")))]
    pub fn vet(&self, request: &VetRequest) -> Result<(), GoExtractError> {
        self.check_input_size(request.payload_json.len())?;
        let payload_str = str::from_utf8(&request.payload_json).map_err(|err| {
            GoExtractError::Vet(CueFailure {
                code: String::from("kyu.go.vet_error"),
                message: format!("payload is not valid UTF-8 JSON: {err}"),
                span: None,
            })
        })?;
        let req = WireVetRequest {
            schema_file: &request.schema_path,
            schema_source: request.schema_source.as_deref().unwrap_or(""),
            schema_dir: request.schema_dir.as_deref().unwrap_or(""),
            definition: request.definition.as_deref().unwrap_or(""),
            payload_json: payload_str,
            deadline_ms: self.deadline_ms(),
            max_response_bytes: self.max_bytes_u64(),
        };
        let payload = serde_json::to_vec(&req).map_err(|err| GoExtractError::Bridge {
            message: format!("failed to encode vet request: {err}"),
        })?;
        let raw = ffi::call_vet(&payload)?;
        let resp = self.decode_response(&raw)?;
        if resp.ok {
            return Ok(());
        }
        Err(self.map_wire_error(resp.error))
    }

    fn run_extract(&self, req: &WireExtractRequest<'_>) -> Result<WireResponse, GoExtractError> {
        let payload = serde_json::to_vec(req).map_err(|err| GoExtractError::Bridge {
            message: format!("failed to encode extract request: {err}"),
        })?;
        let raw = ffi::call_extract(&payload)?;
        let resp = self.decode_response(&raw)?;
        if resp.ok {
            return Ok(resp);
        }
        Err(self.map_wire_error(resp.error))
    }

    fn decode_response(&self, raw: &[u8]) -> Result<WireResponse, GoExtractError> {
        if raw.len() > self.limits.max_response_bytes {
            return Err(GoExtractError::ResponseTooLarge {
                actual: raw.len(),
                limit: self.limits.max_response_bytes,
            });
        }
        serde_json::from_slice(raw).map_err(|err| GoExtractError::Bridge {
            message: format!("failed to decode Go bridge response: {err}"),
        })
    }

    fn map_wire_error(&self, body: Option<CueFailure>) -> GoExtractError {
        let Some(err) = body else {
            return GoExtractError::Bridge {
                message: String::from("Go bridge returned failure without error body"),
            };
        };
        match err.code.as_str() {
            "kyu.extract.timeout" => GoExtractError::Timeout {
                deadline: self.limits.deadline,
            },
            "kyu.extract.response_too_large" => GoExtractError::ResponseTooLarge {
                actual: self.limits.max_response_bytes.saturating_add(1),
                limit: self.limits.max_response_bytes,
            },
            "kyu.go.vet_error" => GoExtractError::Vet(err),
            _ => GoExtractError::Eval(err),
        }
    }

    fn check_input_size(&self, actual: usize) -> Result<(), GoExtractError> {
        (actual <= self.limits.max_response_bytes)
            .then_some(())
            .ok_or(GoExtractError::ResponseTooLarge {
                actual,
                limit: self.limits.max_response_bytes,
            })
    }

    fn deadline_ms(&self) -> u64 {
        u64::try_from(self.limits.deadline.as_millis())
            .unwrap_or(u64::MAX)
            .max(1)
    }

    fn max_bytes_u64(&self) -> u64 {
        u64::try_from(self.limits.max_response_bytes).unwrap_or(u64::MAX)
    }
}

#[cfg(test)]
mod tests;
