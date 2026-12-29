//! CLI config file lookup and load.

use std::{
    fs,
    path::{Path, PathBuf},
};

use kyu_config::{Config, ConfigError, DecodedConfig};

use crate::CliError;

const STANDALONE_CONFIG_PATHS: &[&str] = &[
    ".config/kyu.toml",
    ".config/kyu.yaml",
    ".config/kyu.yml",
    ".config/kyu.json",
    ".config/kyu.cue",
    ".kyu.toml",
    ".kyu.yaml",
    ".kyu.yml",
    ".kyu.json",
    ".kyu.cue",
    "kyu.toml",
    "kyu.yaml",
    "kyu.yml",
    "kyu.json",
    "kyu.cue",
];

pub(crate) fn load_config(path: Option<&Path>, base_dir: &Path) -> Result<DecodedConfig, CliError> {
    let resolved = match path {
        Some(explicit) => Some(base_dir.join(explicit)),
        None => discover_standalone_config(base_dir)?,
    };
    let Some(cfg_path) = resolved else {
        return Ok(DecodedConfig {
            config: Config::default(),
            explicit_backend: None,
        });
    };
    let raw = fs::read_to_string(&cfg_path).map_err(|source| CliError::ReadFile {
        path: cfg_path.display().to_string(),
        source,
    })?;
    decode_config(&cfg_path, &raw)
}

fn discover_standalone_config(dir: &Path) -> Result<Option<PathBuf>, CliError> {
    let mut found = STANDALONE_CONFIG_PATHS
        .iter()
        .map(|rel| dir.join(rel))
        .filter(|path| path.is_file());
    match (found.next(), found.next()) {
        (None, _) => Ok(None),
        (Some(first), None) => Ok(Some(first)),
        (Some(first), Some(second)) => Err(CliError::Config(ConfigError::AmbiguousFile {
            first: first.display().to_string(),
            second: second.display().to_string(),
        })),
    }
}

fn decode_config(path: &Path, raw: &str) -> Result<DecodedConfig, CliError> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("toml") => kyu_config::decode_toml_str(raw).map_err(CliError::from),
        Some("yaml" | "yml") => decode_yaml_config(path, raw),
        Some("json") => decode_json_config(path, raw),
        _ => Err(CliError::UnsupportedConfigFormat {
            path: path.display().to_string(),
            detail: "expected `.toml`, `.yaml`, `.yml`, or `.json`",
        }),
    }
}

#[cfg(feature = "yaml-config")]
fn decode_yaml_config(_path: &Path, raw: &str) -> Result<DecodedConfig, CliError> {
    kyu_config::decode_yaml_str(raw).map_err(CliError::from)
}

#[cfg(not(feature = "yaml-config"))]
fn decode_yaml_config(path: &Path, _raw: &str) -> Result<DecodedConfig, CliError> {
    Err(CliError::UnsupportedConfigFormat {
        path: path.display().to_string(),
        detail: "enable the `yaml-config` feature",
    })
}

#[cfg(feature = "json-config")]
fn decode_json_config(_path: &Path, raw: &str) -> Result<DecodedConfig, CliError> {
    kyu_config::decode_json_str(raw).map_err(CliError::from)
}

#[cfg(not(feature = "json-config"))]
fn decode_json_config(path: &Path, _raw: &str) -> Result<DecodedConfig, CliError> {
    Err(CliError::UnsupportedConfigFormat {
        path: path.display().to_string(),
        detail: "enable the `json-config` feature",
    })
}
