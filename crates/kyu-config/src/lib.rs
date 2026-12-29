//! Caller-scoped multi-format config and `@rust(...)` parsing for `kyu`.
//!
//! `kyu-config` resolves settings from defaults, standalone config files
//! (`.config/kyu.*`, `.kyu.*`, `kyu.*`), and (for in-code helpers only) Cargo
//! metadata (`[workspace.metadata.kyu]` and `[package.metadata.kyu]`).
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

#![cfg_attr(docsrs, feature(doc_cfg))]

mod attr;
#[cfg(feature = "cargo-metadata")]
mod cargo;
mod discover;
mod error;
#[rustfmt::skip]
pub mod generated;
mod knobs;
mod layer;

pub use attr::{
    AttrDefault, AttrScope, EnumTagStyle, FieldIndirection, RustAttr, parse_rust_attr,
    parse_rust_attributes,
};
pub use discover::{
    CallerScope, CueConfigEvaluator, DiscoveredConfig, EnvPolicy, discover, discover_with_cue,
    load_layer_file, load_layer_file_with_cue, resolve_relative_config_path,
};
pub use error::ConfigError;
pub use knobs::{
    Backend, BoolMode, BytesRepr, ClosedStructs, Config, ConfigLayer, IntDefault, Layout, ListRepr,
    NullableOptional, OpenStructs, Preset, RecursiveMode, StringRepr, TargetSpec, UnsupportedRule,
    ValidationMode, Visibility,
};
#[cfg(feature = "json")]
#[cfg_attr(docsrs, doc(cfg(feature = "json")))]
pub use layer::parse_json_layer;
#[cfg(feature = "toml")]
#[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
pub use layer::parse_toml_layer;
#[cfg(feature = "yaml")]
#[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
pub use layer::parse_yaml_layer;
pub use layer::{env_layer, env_layer_from_process};

/// Parses a `TOML` configuration string into [`Config`].
///
/// # Errors
///
/// Returns [`ConfigError::UnknownKey`] or [`ConfigError::ParseToml`] if the
/// input is invalid or contains unrecognized keys.
#[cfg(feature = "toml")]
#[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
pub fn from_toml_str(raw: &str) -> Result<Config, ConfigError> {
    parse_toml_layer(raw).map(|layer| Config::resolve([layer]))
}

/// Parses a `YAML` configuration string into [`Config`].
///
/// # Errors
///
/// Returns [`ConfigError::UnknownKey`] or [`ConfigError::ParseYaml`] if the
/// input is invalid or contains unrecognized keys.
#[cfg(feature = "yaml")]
#[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
pub fn from_yaml_str(raw: &str) -> Result<Config, ConfigError> {
    parse_yaml_layer(raw).map(|layer| Config::resolve([layer]))
}

/// Parses a `JSON` configuration string into [`Config`].
///
/// # Errors
///
/// Returns [`ConfigError::UnknownKey`] or [`ConfigError::ParseJson`] if the
/// input is invalid or contains unrecognized keys.
#[cfg(feature = "json")]
#[cfg_attr(docsrs, doc(cfg(feature = "json")))]
pub fn from_json_str(raw: &str) -> Result<Config, ConfigError> {
    parse_json_layer(raw).map(|layer| Config::resolve([layer]))
}

#[cfg(test)]
mod attr_tests;
#[cfg(test)]
mod discover_tests;
#[cfg(test)]
mod tests;
