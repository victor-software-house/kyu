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

#[cfg(feature = "config")]
#[cfg_attr(docsrs, doc(cfg(feature = "config")))]
pub use kyu_config as config;
#[cfg(feature = "config")]
#[cfg_attr(docsrs, doc(cfg(feature = "config")))]
pub use kyu_config::{Backend, BoolMode, Config, Preset, ValidationMode};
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
    pub const fn code(&self) -> &'static str {
        match self {
            #[cfg(feature = "config")]
            Self::Config(err) => err.code(),
            #[cfg(any(feature = "pure", feature = "go"))]
            Self::Extract(err) => err.code(),
            #[cfg(feature = "emit")]
            Self::Emit(err) => err.code(),
            Self::FeatureDisabled { feature: _ } => "kyu.feature_disabled",
        }
    }
}

/// First-class excluded `codegen/` workflow helpers.
#[cfg(feature = "codegen")]
#[cfg_attr(docsrs, doc(cfg(feature = "codegen")))]
pub mod codegen {
    /// Synchronization mode for excluded `codegen/` binaries.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Mode {
        /// Write generated Rust modules to disk.
        Write,
        /// Fail without modifying disk when generated files differ.
        Check,
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "config")]
    use kyu_config::ConfigError;
    #[cfg(any(feature = "pure", feature = "go"))]
    use kyu_extract::ExtractError;
    use rstest::rstest;

    use super::*;

    #[rstest]
    fn feature_disabled_error_exposes_stable_code() {
        let err = Error::FeatureDisabled { feature: "go" };
        assert_eq!(err.code(), "kyu.feature_disabled");
    }

    #[cfg(feature = "config")]
    #[rstest]
    fn config_error_forwards_stable_code() {
        let err = Error::from(ConfigError::AmbiguousFile {
            first: String::from(".kyu.toml"),
            second: String::from("kyu.toml"),
        });
        assert_eq!(err.code(), "kyu.config.ambiguous_file");
    }

    #[cfg(any(feature = "pure", feature = "go"))]
    #[rstest]
    fn extract_error_forwards_stable_code() {
        let err = Error::from(ExtractError::NoBackend);
        assert_eq!(err.code(), "kyu.extract.no_backend");
    }

    #[cfg(feature = "codegen")]
    #[rstest]
    fn codegen_mode_distinguishes_write_and_check() {
        assert_ne!(codegen::Mode::Write, codegen::Mode::Check);
    }
}
