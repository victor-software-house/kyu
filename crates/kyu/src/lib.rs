//! Top-level `kyu` facade for `CUE`-to-Rust codegen.
//!
//! `kyu` re-exports the schema `IR` (`kyu-ir`), configuration layer
//! (`kyu-config`), extraction frontends (`kyu-extract`), Rust 2024 emitter
//! (`kyu-emit`), pure-Rust `cue_include!` proc-macro (`kyu-macros`), and
//! excluded `codegen/` workflow helpers.
//!
//! ## Cargo features
//!
//! - `ir` *(default)*: versioned schema `IR` (`kyu-ir`).
//! - `config` *(default)*: caller-scoped config and `@rust(...)` parsing
//!   (`kyu-config`).
//! - `pure` *(default)*: pure-Rust declarative `CUE` extractor (`kyu-pure`).
//! - `emit` *(default)*: Rust 2024 code emitter (`kyu-emit`).
//! - `codegen` *(default)*: `kyu::codegen` helpers for excluded `codegen/`
//!   crates.
//! - `go`: opt-in source-built Go `cuelang.org/go` extractor (`kyu-go`).
//! - `vet`: round-trip JSON validation against real `CUE` schemas (enables
//!   `go`).
//! - `bok`: first-class `bok` emitter preset.
//! - `garde`: `garde` validation preset.
//! - `newtype-validation`: zero-dependency `TryFrom` newtype validation preset.
//! - `schemars`: `schemars::JsonSchema` derive preset.
//! - `macros`: pure-Rust `cue_include!` procedural macro (`kyu-macros`).
//! - `build-rs`: opt-in `OUT_DIR` build script helper.
//! - `diagnostics`: structured source-span diagnostics.

#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "build-rs")]
#[cfg_attr(docsrs, doc(cfg(feature = "build-rs")))]
pub mod build_rs;
#[cfg(feature = "codegen")]
#[cfg_attr(docsrs, doc(cfg(feature = "codegen")))]
pub mod codegen;

#[cfg(any(feature = "codegen", feature = "build-rs"))]
use std::io;

#[cfg(feature = "config")]
#[cfg_attr(docsrs, doc(cfg(feature = "config")))]
pub use kyu_config as config;
#[cfg(feature = "config")]
#[cfg_attr(docsrs, doc(cfg(feature = "config")))]
pub use kyu_config::{
    Backend, BoolMode, Config, Preset, ValidationMode, ValidationMode as Validation,
};
#[cfg(feature = "emit")]
#[cfg_attr(docsrs, doc(cfg(feature = "emit")))]
pub use kyu_emit as emit;
#[cfg(any(feature = "pure", feature = "go"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "pure", feature = "go"))))]
pub use kyu_extract as extract;
#[cfg(feature = "ir")]
#[cfg_attr(docsrs, doc(cfg(feature = "ir")))]
pub use kyu_ir as ir;
#[cfg(feature = "macros")]
#[cfg_attr(docsrs, doc(cfg(feature = "macros")))]
pub use kyu_macros::cue_include;
use thiserror::Error;

/// Top-level facade error across `kyu` config, extraction, and code emission.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// Configuration discovery or decode error.
    #[cfg(feature = "config")]
    #[cfg_attr(docsrs, doc(cfg(feature = "config")))]
    #[error(transparent)]
    Config(#[from] kyu_config::ConfigError),
    /// Schema extraction error.
    #[cfg(any(feature = "pure", feature = "go"))]
    #[cfg_attr(docsrs, doc(cfg(any(feature = "pure", feature = "go"))))]
    #[error(transparent)]
    Extract(#[from] kyu_extract::ExtractError),
    /// Code emission error.
    #[cfg(feature = "emit")]
    #[cfg_attr(docsrs, doc(cfg(feature = "emit")))]
    #[error(transparent)]
    Emit(#[from] kyu_emit::EmitError),
    /// Generated files differ from schemas under [`codegen::Mode::Check`].
    #[cfg(feature = "codegen")]
    #[cfg_attr(docsrs, doc(cfg(feature = "codegen")))]
    #[error("generated module(s) out of date: {paths}; run codegen to update")]
    Drift {
        /// Comma-separated backtick-quoted paths of missing or stale modules.
        paths: String,
    },
    /// Unrecognized argument passed to [`codegen::Mode::from_args`].
    #[cfg(feature = "codegen")]
    #[cfg_attr(docsrs, doc(cfg(feature = "codegen")))]
    #[error("unexpected codegen argument `{arg}`; pass no flags or `--check`")]
    InvalidArgs {
        /// Unexpected argument value.
        arg: String,
    },
    /// Rejected absolute or `..` path under `kyu::codegen` or `kyu::build_rs`.
    #[cfg(any(feature = "codegen", feature = "build-rs"))]
    #[cfg_attr(docsrs, doc(cfg(any(feature = "codegen", feature = "build-rs"))))]
    #[error("path `{path}` must stay relative inside its root without `..`")]
    InvalidPath {
        /// Rejected path string.
        path: String,
    },
    /// Invalid target combination under `kyu::codegen` or `kyu::build_rs`.
    #[cfg(any(feature = "codegen", feature = "build-rs"))]
    #[cfg_attr(docsrs, doc(cfg(any(feature = "codegen", feature = "build-rs"))))]
    #[error("{detail}")]
    InvalidTarget {
        /// Human-readable target validation message.
        detail: String,
    },
    /// No `[[targets]]` configured when running [`codegen::sync_from_root`].
    #[cfg(feature = "codegen")]
    #[cfg_attr(docsrs, doc(cfg(feature = "codegen")))]
    #[error("no `[[targets]]` configured in discovered `kyu` config")]
    MissingTarget,
    /// Filesystem read or write error during codegen or build script runs.
    #[cfg(any(feature = "codegen", feature = "build-rs"))]
    #[cfg_attr(docsrs, doc(cfg(any(feature = "codegen", feature = "build-rs"))))]
    #[error("failed I/O at `{path}`")]
    Io {
        /// Path that failed.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Requested workflow feature is disabled.
    #[error("required kyu feature `{feature}` is not enabled")]
    FeatureDisabled {
        /// Cargo feature name required by the operation.
        feature: &'static str,
    },
}

impl Error {
    /// Returns the stable dot-namespaced diagnostic code for this error.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            #[cfg(feature = "config")]
            Self::Config(err) => err.code(),
            #[cfg(any(feature = "pure", feature = "go"))]
            Self::Extract(err) => err.code(),
            #[cfg(feature = "emit")]
            Self::Emit(err) => err.code(),
            #[cfg(feature = "codegen")]
            Self::Drift { paths: _ } => "kyu.codegen.drift",
            #[cfg(feature = "codegen")]
            Self::InvalidArgs { arg: _ } => "kyu.codegen.invalid_args",
            #[cfg(any(feature = "codegen", feature = "build-rs"))]
            Self::InvalidPath { path: _ } => "kyu.codegen.invalid_path",
            #[cfg(any(feature = "codegen", feature = "build-rs"))]
            Self::InvalidTarget { detail: _ } => "kyu.codegen.invalid_target",
            #[cfg(feature = "codegen")]
            Self::MissingTarget => "kyu.codegen.missing_target",
            #[cfg(any(feature = "codegen", feature = "build-rs"))]
            Self::Io { path: _, source: _ } => "kyu.codegen.io",
            Self::FeatureDisabled { feature: _ } => "kyu.feature_disabled",
        }
    }
}

#[cfg(test)]
mod tests;
