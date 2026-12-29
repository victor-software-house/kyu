//! Multi-format [`ConfigLayer`] parsers and `KYU_*` environment resolution.

#[cfg(feature = "yaml")]
use core::fmt;
use std::{collections::BTreeMap, env, str::FromStr};

#[cfg(feature = "yaml")]
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};

use crate::{ConfigError, ConfigLayer};
#[cfg(any(feature = "toml", feature = "yaml", feature = "json"))]
use crate::{error::closest_key, generated};

/// Rejects any top-level key outside [`generated::KNOWN_KEYS`] with a typo
/// hint.
#[cfg(any(feature = "toml", feature = "yaml", feature = "json"))]
pub(crate) fn check_known_keys<'a>(
    keys: impl IntoIterator<Item = &'a str>,
) -> Result<(), ConfigError> {
    for key in keys {
        if !generated::KNOWN_KEYS.contains(&key) {
            return Err(ConfigError::UnknownKey {
                key: key.to_owned(),
                hint: closest_key(key, generated::KNOWN_KEYS).map(str::to_owned),
            });
        }
    }
    Ok(())
}

/// Parses a `TOML` config layer with unknown-key typo hints.
///
/// # Errors
///
/// Returns [`ConfigError::UnknownKey`] on unrecognized keys or
/// [`ConfigError::ParseToml`] on malformed `TOML`.
#[cfg(feature = "toml")]
#[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
pub fn parse_toml_layer(raw: &str) -> Result<ConfigLayer, ConfigError> {
    let table: toml::Table =
        toml::from_str(raw).map_err(|source| ConfigError::ParseToml { source })?;
    check_known_keys(table.keys().map(String::as_str))?;
    toml::from_str(raw).map_err(|source| ConfigError::ParseToml { source })
}

#[cfg(feature = "yaml")]
struct TopLevelKeys(Vec<String>);

#[cfg(feature = "yaml")]
impl<'de> Deserialize<'de> for TopLevelKeys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeysVisitor;

        impl<'de> Visitor<'de> for KeysVisitor {
            type Value = TopLevelKeys;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a YAML mapping")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut keys = Vec::new();
                while let Some((key, _value)) = map.next_entry::<String, IgnoredAny>()? {
                    keys.push(key);
                }
                Ok(TopLevelKeys(keys))
            }
        }

        deserializer.deserialize_map(KeysVisitor)
    }
}

/// Parses a `YAML` config layer with unknown-key typo hints.
///
/// # Errors
///
/// Returns [`ConfigError::UnknownKey`] on unrecognized keys or
/// [`ConfigError::ParseYaml`] on malformed `YAML`.
#[cfg(feature = "yaml")]
#[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
pub fn parse_yaml_layer(raw: &str) -> Result<ConfigLayer, ConfigError> {
    if raw.trim().is_empty() {
        return Ok(ConfigLayer::default());
    }
    let TopLevelKeys(keys) =
        serde_saphyr::from_str(raw).map_err(|source| ConfigError::ParseYaml { source })?;
    check_known_keys(keys.iter().map(String::as_str))?;
    serde_saphyr::from_str(raw).map_err(|source| ConfigError::ParseYaml { source })
}

/// Parses a `JSON` config layer with unknown-key typo hints.
///
/// # Errors
///
/// Returns [`ConfigError::UnknownKey`] on unrecognized keys or
/// [`ConfigError::ParseJson`] on malformed `JSON`.
#[cfg(feature = "json")]
#[cfg_attr(docsrs, doc(cfg(feature = "json")))]
pub fn parse_json_layer(raw: &str) -> Result<ConfigLayer, ConfigError> {
    let parsed: serde_json::Value =
        serde_json::from_str(raw).map_err(|source| ConfigError::ParseJson { source })?;
    if let Some(map) = parsed.as_object() {
        check_known_keys(map.keys().map(String::as_str))?;
    }
    serde_json::from_value(parsed).map_err(|source| ConfigError::ParseJson { source })
}

/// Parses a [`ConfigLayer`] from `KYU_*` entries in a key-value map.
///
/// Empty string values (`""`) count as unset and leave the field as `None`.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidEnv`] when a `KYU_*` variable has an
/// unknown value.
pub fn env_layer(vars: &BTreeMap<String, String>) -> Result<ConfigLayer, ConfigError> {
    Ok(ConfigLayer {
        base_file: None,
        backend: parse_enum_env(vars, "KYU_BACKEND", "`pure`, `go`")?,
        preset: parse_enum_env(vars, "KYU_PRESET", "`serde`, `bok`")?,
        layout: parse_enum_env(
            vars,
            "KYU_LAYOUT",
            "`single-file`, `module-per-pkg`, `module-per-def`",
        )?,
        vis: parse_enum_env(vars, "KYU_VIS", "`pub`, `pub(crate)`, `private`")?,
        closed_structs: parse_enum_env(vars, "KYU_CLOSED_STRUCTS", "`deny`, `allow`")?,
        open_structs: parse_enum_env(vars, "KYU_OPEN_STRUCTS", "`flatten`, `ignore`, `error`")?,
        int_default: parse_enum_env(vars, "KYU_INT_DEFAULT", "`i64`, `i128`, `narrowest`")?,
        string_repr: parse_enum_env(vars, "KYU_STRING_TYPE", "`String`, `Box<str>`, `Arc<str>`")?,
        bytes_repr: parse_enum_env(vars, "KYU_BYTES_TYPE", "`Vec<u8>`, `Box<[u8]>`")?,
        list_repr: parse_enum_env(vars, "KYU_LIST_TYPE", "`Vec`, `BoxSlice`")?,
        bool_mode: parse_enum_env(vars, "KYU_BOOL_MODE", "`flag`, `param`")?,
        recursive: parse_enum_env(vars, "KYU_RECURSIVE", "`box`, `arc`, `error`")?,
        non_exhaustive: parse_bool_env(vars, "KYU_NON_EXHAUSTIVE")?,
        nullable_optional: parse_enum_env(
            vars,
            "KYU_NULLABLE_OPTIONAL",
            "`option`, `double-option`",
        )?,
        validation: parse_enum_env(vars, "KYU_VALIDATION", "`none`, `garde`, `newtype`")?,
        schemars: parse_bool_env(vars, "KYU_SCHEMARS")?,
        emit_docs: parse_bool_env(vars, "KYU_EMIT_DOCS")?,
        emit_defaults: parse_bool_env(vars, "KYU_EMIT_DEFAULTS")?,
        unsupported_rule: parse_enum_env(
            vars,
            "KYU_UNSUPPORTED_RULE",
            "`warn`, `error`, `comment`",
        )?,
        extra_derives: None,
        header: None,
        targets: None,
    })
}

/// Parses a [`ConfigLayer`] from the current process's `KYU_*` environment
/// variables.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidEnv`] if any set `KYU_*` variable is invalid.
pub fn env_layer_from_process() -> Result<ConfigLayer, ConfigError> {
    let vars: BTreeMap<String, String> = env::vars_os()
        .filter_map(|(key, value)| {
            let key_str = key.into_string().ok()?;
            key_str
                .starts_with("KYU_")
                .then(|| (key_str, value.to_string_lossy().into_owned()))
        })
        .collect();
    env_layer(&vars)
}

fn non_empty_env<'a>(vars: &'a BTreeMap<String, String>, var: &str) -> Option<&'a str> {
    vars.get(var)
        .map(String::as_str)
        .filter(|raw| !raw.is_empty())
}

fn parse_enum_env<T: FromStr>(
    vars: &BTreeMap<String, String>,
    var: &'static str,
    expected: &'static str,
) -> Result<Option<T>, ConfigError> {
    non_empty_env(vars, var)
        .map(|raw| match raw.parse::<T>() {
            Ok(parsed) => Ok(parsed),
            Err(_parse_err) => Err(ConfigError::InvalidEnv {
                var,
                raw: raw.to_owned(),
                expected,
            }),
        })
        .transpose()
}

fn parse_bool_env(
    vars: &BTreeMap<String, String>,
    var: &'static str,
) -> Result<Option<bool>, ConfigError> {
    non_empty_env(vars, var)
        .map(|raw| match raw.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(true),
            "false" | "0" => Ok(false),
            _ => Err(ConfigError::InvalidEnv {
                var,
                raw: raw.to_owned(),
                expected: "`true`, `false`, `1`, `0`",
            }),
        })
        .transpose()
}
