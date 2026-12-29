//! Caller-scoped multi-format configuration and `@rust(...)` parsing for `kyu`.
//!
//! `kyu-config` resolves settings from built-in defaults, standalone config
//! files (`.config/kyu.*`, `.kyu.*`, `kyu.*`), and (for in-code helpers only)
//! Cargo manifest metadata (`[workspace.metadata.kyu]` and
//! `[package.metadata.kyu]`).
//!
//! ## Cargo features
//!
//! - `std` *(default)*: standard library support.
//! - `toml` *(default)*: `TOML` config parsing via `toml`.
//! - `yaml`: `YAML` config parsing via `vsh-serde-saphyr`.
//! - `json`: `JSON` config parsing via `serde_json`.
//! - `cue`: `CUE` config file loading.
//! - `cargo-metadata`: `[workspace.metadata.kyu]` and `[package.metadata.kyu]`
//!   discovery.
//! - `serde`: `serde::Serialize` and `serde::Deserialize` derives on config
//!   types.
//! - `schema`: `schemars::JsonSchema` derives (enables `std` and `serde`).
//! - `bok`: `bok::EnumStr` and `bok::With` ergonomics on config types.

#![cfg_attr(docsrs, feature(doc_cfg))]

#[rustfmt::skip]
pub mod generated;

use thiserror::Error;
#[cfg(feature = "toml")]
use toml::de::Error as TomlError;

/// Extraction backend selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Backend {
    /// Pure-Rust declarative frontend (`kyu-pure`).
    #[default]
    Pure,
    /// Opt-in source-built Go `cuelang.org/go` frontend (`kyu-go`).
    Go,
}

/// Base Rust derive preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Preset {
    /// Plain `serde` structs and enums.
    #[default]
    Serde,
    /// First-class `bok` derives (`EnumStr`, `Builder`, `With`, `Getter`,
    /// `Partial`).
    Bok,
}

/// Validation code generation mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ValidationMode {
    /// Emit no runtime validation wrappers or derives.
    #[default]
    None,
    /// Emit `garde` validation attributes and derives.
    Garde,
    /// Emit zero-dependency `TryFrom` validated newtypes.
    Newtype,
}

/// Boolean setter policy for generated `bok` builders and `With` methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BoolMode {
    /// Zero-argument flag toggles (`foo()` / `without_foo()`).
    #[default]
    Flag,
    /// Explicit `bool` parameter setter (`foo(bool)`).
    Param,
}

/// Resolved configuration controlling extraction and Rust code emission.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default, deny_unknown_fields))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "bok", derive(bok::With))]
pub struct Config {
    /// Extraction backend (`pure` or `go`).
    pub backend: Backend,
    /// Base derive preset (`serde` or `bok`).
    pub preset: Preset,
    /// Runtime validation strategy.
    pub validation: ValidationMode,
    /// Boolean setter policy under `preset = "bok"`.
    pub bool_mode: BoolMode,
    /// Emit `#[derive(schemars::JsonSchema)]` on generated types.
    pub schemars: bool,
    /// Forward `CUE` comments to Rust `///` doc comments.
    pub emit_docs: bool,
    /// Emit defaults from `*default | ...` disjunctions.
    pub emit_defaults: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            backend: Backend::Pure,
            preset: Preset::Serde,
            validation: ValidationMode::None,
            bool_mode: BoolMode::Flag,
            schemars: generated::DEFAULT_SCHEMARS,
            emit_docs: generated::DEFAULT_EMIT_DOCS,
            emit_defaults: generated::DEFAULT_EMIT_DEFAULTS,
        }
    }
}

/// Errors produced while discovering, parsing, or validating `kyu` config.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Multiple sibling standalone config files exist at the same scope.
    #[error("ambiguous config files at the same scope: {first} and {second}")]
    AmbiguousFile {
        /// First discovered config file path.
        first: String,
        /// Second conflicting config file path.
        second: String,
    },
    /// Failed to decode a `TOML` config document.
    #[cfg(feature = "toml")]
    #[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
    #[error("failed to parse TOML config: {source}")]
    ParseToml {
        /// Underlying `toml` decode error.
        #[source]
        source: TomlError,
    },
    /// Failed to decode a `YAML` config document.
    #[cfg(feature = "yaml")]
    #[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
    #[error("failed to parse YAML config: {source}")]
    ParseYaml {
        /// Underlying `serde_saphyr` decode error.
        #[source]
        source: serde_saphyr::Error,
    },
    /// Failed to decode a `JSON` config document.
    #[cfg(feature = "json")]
    #[cfg_attr(docsrs, doc(cfg(feature = "json")))]
    #[error("failed to parse JSON config: {source}")]
    ParseJson {
        /// Underlying `serde_json` decode error.
        #[source]
        source: serde_json::Error,
    },
}

impl ConfigError {
    /// Returns the stable dot-namespaced diagnostic code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AmbiguousFile {
                first: _,
                second: _,
            } => "kyu.config.ambiguous_file",
            #[cfg(feature = "toml")]
            Self::ParseToml { source: _ } => "kyu.config.parse_toml",
            #[cfg(feature = "yaml")]
            Self::ParseYaml { source: _ } => "kyu.config.parse_yaml",
            #[cfg(feature = "json")]
            Self::ParseJson { source: _ } => "kyu.config.parse_json",
        }
    }
}

/// Parses a `TOML` configuration string into [`Config`].
///
/// # Errors
///
/// Returns [`ConfigError::ParseToml`] if the input is invalid `TOML` or
/// contains unknown keys.
#[cfg(feature = "toml")]
#[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
pub fn from_toml_str(raw: &str) -> Result<Config, ConfigError> {
    toml::from_str(raw).map_err(|source| ConfigError::ParseToml { source })
}

/// Parses a `YAML` configuration string into [`Config`].
///
/// # Errors
///
/// Returns [`ConfigError::ParseYaml`] if the input is invalid `YAML` or
/// contains unknown keys.
#[cfg(feature = "yaml")]
#[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
pub fn from_yaml_str(raw: &str) -> Result<Config, ConfigError> {
    serde_saphyr::from_str(raw).map_err(|source| ConfigError::ParseYaml { source })
}

/// Parses a `JSON` configuration string into [`Config`].
///
/// # Errors
///
/// Returns [`ConfigError::ParseJson`] if the input is invalid `JSON` or
/// contains unknown keys.
#[cfg(feature = "json")]
#[cfg_attr(docsrs, doc(cfg(feature = "json")))]
pub fn from_json_str(raw: &str) -> Result<Config, ConfigError> {
    serde_json::from_str(raw).map_err(|source| ConfigError::ParseJson { source })
}

#[cfg(test)]
mod tests;
