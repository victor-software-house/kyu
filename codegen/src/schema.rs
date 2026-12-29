//! TOML schema structs for `kyu-codegen`.

use std::{collections::BTreeSet, fs, path::Path};

use serde::Deserialize;

use crate::error::CodegenError;

/// Root model for `codegen/schema/defaults.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DefaultsSchema {
    /// Canonical list of allowed top-level config keys.
    pub(crate) known_keys: Vec<String>,
    /// Built-in defaults for all `kyu` config knobs.
    pub(crate) defaults: DefaultKnobs,
}

/// Built-in defaults for `kyu` config knobs.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the exact boolean flags declared in schemas/config.cue"
)]
pub(crate) struct DefaultKnobs {
    /// Extraction backend (`pure` or `go`).
    pub(crate) backend: String,
    /// Base derive preset (`serde` or `bok`).
    pub(crate) preset: String,
    /// Output module layout.
    pub(crate) layout: String,
    /// Item visibility.
    pub(crate) vis: String,
    /// Closed struct mode.
    pub(crate) closed_structs: String,
    /// Open struct mode.
    pub(crate) open_structs: String,
    /// Integer width rule.
    pub(crate) int_default: String,
    /// Owned string Rust type name.
    #[serde(rename = "string_type")]
    pub(crate) string_repr: String,
    /// Owned bytes Rust type name.
    #[serde(rename = "bytes_type")]
    pub(crate) bytes_repr: String,
    /// Sequence container Rust type name.
    #[serde(rename = "list_type")]
    pub(crate) list_repr: String,
    /// Bool setter mode.
    pub(crate) bool_mode: String,
    /// Cycle break mode.
    pub(crate) recursive: String,
    /// Emit `#[non_exhaustive]` by default.
    pub(crate) non_exhaustive: bool,
    /// Mode for optional nullable fields.
    pub(crate) nullable_optional: String,
    /// Runtime check preset.
    pub(crate) validation: String,
    /// Emit `schemars::JsonSchema` derives.
    pub(crate) schemars: bool,
    /// Copy `CUE` comments to rustdocs.
    pub(crate) emit_docs: bool,
    /// Emit defaults from `*default | ...`.
    pub(crate) emit_defaults: bool,
    /// Mode for unsupported rules.
    pub(crate) unsupported_rule: String,
}

impl DefaultsSchema {
    /// Checks that `known_keys` has no empty or repeated names.
    pub(crate) fn validate(&self) -> Result<(), CodegenError> {
        let mut seen = BTreeSet::new();
        for key in &self.known_keys {
            match (key.is_empty(), seen.insert(key.as_str())) {
                (true, _) => {
                    return Err(CodegenError::Validation {
                        detail: String::from("known_keys must not contain empty strings"),
                    });
                }
                (false, false) => {
                    return Err(CodegenError::Validation {
                        detail: format!("duplicate key `{key}` in known_keys"),
                    });
                }
                (false, true) => {}
            }
        }
        Ok(())
    }
}

/// Loads and decodes a TOML schema file from `path`.
pub(crate) fn load_toml<T>(path: &Path) -> Result<T, CodegenError>
where
    T: for<'de> Deserialize<'de>,
{
    let raw = fs::read_to_string(path).map_err(|source| CodegenError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    toml::from_str(&raw).map_err(|source| CodegenError::ParseToml {
        path: path.to_path_buf(),
        source,
    })
}
