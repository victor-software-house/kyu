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
mod knobs;

pub use knobs::{
    Backend, BoolMode, BytesRepr, ClosedStructs, Config, IntDefault, Layout, ListRepr,
    NullableOptional, OpenStructs, Preset, RecursiveMode, StringRepr, TargetSpec, UnsupportedRule,
    ValidationMode, Visibility,
};
use thiserror::Error;
#[cfg(feature = "toml")]
use toml::de::Error as TomlError;

/// Errors produced while discovering, parsing, or validating `kyu` config.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Multiple sibling standalone config files exist at the same scope.
    #[error(
        "ambiguous config files at the same scope: `{first}` and `{second}`; pass `--config` or set `config`"
    )]
    AmbiguousFile {
        /// First discovered config file path.
        first: String,
        /// Second conflicting config file path.
        second: String,
    },
    /// Failed to decode a `TOML` config document.
    #[cfg(feature = "toml")]
    #[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
    #[error("failed to parse `TOML` config: {source}")]
    ParseToml {
        /// Underlying `toml` decode error.
        #[source]
        source: TomlError,
    },
    /// Failed to decode a `YAML` config document.
    #[cfg(feature = "yaml")]
    #[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
    #[error("failed to parse `YAML` config: {source}")]
    ParseYaml {
        /// Underlying `serde_saphyr` decode error.
        #[source]
        source: serde_saphyr::Error,
    },
    /// Failed to decode a `JSON` config document.
    #[cfg(feature = "json")]
    #[cfg_attr(docsrs, doc(cfg(feature = "json")))]
    #[error("failed to parse `JSON` config: {source}")]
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

/// Decoded config paired with whether `backend` was explicitly specified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedConfig {
    /// Resolved configuration values.
    pub config: Config,
    /// Explicit `backend` entry present in the source document, if any.
    pub explicit_backend: Option<Backend>,
}

#[cfg(any(feature = "toml", feature = "yaml", feature = "json"))]
#[derive(Default, serde::Deserialize)]
struct BackendProbe {
    #[serde(default)]
    backend: Option<Backend>,
}

/// Decodes a `TOML` configuration string into [`DecodedConfig`].
///
/// # Errors
///
/// Returns [`ConfigError::ParseToml`] if the input is invalid `TOML` or
/// contains unknown keys.
#[cfg(feature = "toml")]
#[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
pub fn decode_toml_str(raw: &str) -> Result<DecodedConfig, ConfigError> {
    let config: Config = toml::from_str(raw).map_err(|source| ConfigError::ParseToml { source })?;
    let probe: BackendProbe =
        toml::from_str(raw).map_err(|source| ConfigError::ParseToml { source })?;
    Ok(DecodedConfig {
        config,
        explicit_backend: probe.backend,
    })
}

/// Decodes a `YAML` configuration string into [`DecodedConfig`].
///
/// # Errors
///
/// Returns [`ConfigError::ParseYaml`] if the input is invalid `YAML` or
/// contains unknown keys.
#[cfg(feature = "yaml")]
#[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
pub fn decode_yaml_str(raw: &str) -> Result<DecodedConfig, ConfigError> {
    let config: Config =
        serde_saphyr::from_str(raw).map_err(|source| ConfigError::ParseYaml { source })?;
    let probe: BackendProbe =
        serde_saphyr::from_str(raw).map_err(|source| ConfigError::ParseYaml { source })?;
    Ok(DecodedConfig {
        config,
        explicit_backend: probe.backend,
    })
}

/// Decodes a `JSON` configuration string into [`DecodedConfig`].
///
/// # Errors
///
/// Returns [`ConfigError::ParseJson`] if the input is invalid `JSON` or
/// contains unknown keys.
#[cfg(feature = "json")]
#[cfg_attr(docsrs, doc(cfg(feature = "json")))]
pub fn decode_json_str(raw: &str) -> Result<DecodedConfig, ConfigError> {
    let config: Config =
        serde_json::from_str(raw).map_err(|source| ConfigError::ParseJson { source })?;
    let probe: BackendProbe =
        serde_json::from_str(raw).map_err(|source| ConfigError::ParseJson { source })?;
    Ok(DecodedConfig {
        config,
        explicit_backend: probe.backend,
    })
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
    decode_toml_str(raw).map(|decoded| decoded.config)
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
    decode_yaml_str(raw).map(|decoded| decoded.config)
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
    decode_json_str(raw).map(|decoded| decoded.config)
}

#[cfg(test)]
mod tests;
