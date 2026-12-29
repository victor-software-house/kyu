//! Config discovery for CLI and in-code callers.

use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
};

#[cfg(feature = "cargo-metadata")]
use crate::cargo;
use crate::{Backend, Config, ConfigError, ConfigLayer, env_layer_from_process};

const STANDALONE_CANDIDATES: &[&str] = &[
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

/// Hook that evaluates concrete `.cue` config files into JSON text.
///
/// Implemented by callers that link `kyu-extract` (such as `kyu-cli` and
/// `kyu`) so `kyu-config` stays lightweight and free of `CUE` parser
/// dependencies.
pub trait CueConfigEvaluator {
    /// Evaluates `raw` `CUE` config source from `path` into a JSON object
    /// string.
    ///
    /// # Errors
    ///
    /// Returns a human-readable error message when evaluation fails.
    fn eval_cue_to_json(&self, path: &Path, raw: &str) -> Result<String, String>;
}

/// Caller scope that picks which config files load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallerScope {
    /// Standalone CLI (`kyu`): reads `.config/kyu.*`, `.kyu.*`, and `kyu.*`
    /// only. Never reads `Cargo.toml`.
    Cli,
    /// In-code Rust callers (`kyu::codegen`, `kyu-macros`, `build-rs`): reads
    /// `[workspace.metadata.kyu]` and `[package.metadata.kyu]` alongside
    /// standalone files and optional relative `config` files.
    InCode,
}

/// Whether `KYU_*` env vars apply on top of file layers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EnvPolicy {
    /// Apply `KYU_*` env vars.
    #[default]
    Include,
    /// Skip `KYU_*` env vars (good for tests).
    Ignore,
}

/// Output of config discovery and layer merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredConfig {
    /// Final merged config.
    pub config: Config,
    /// Backend chosen explicitly by a config file or `KYU_BACKEND`, if any.
    pub explicit_backend: Option<Backend>,
    /// Files read while loading (for rebuild tracking).
    pub watched_paths: Vec<PathBuf>,
}

/// Finds and merges config for `scope` starting at `dir`.
///
/// # Errors
///
/// Fails on sibling collisions, bad paths, cycles, off formats, or bad keys.
pub fn discover(
    scope: CallerScope,
    dir: &Path,
    explicit_config: Option<&Path>,
    env_policy: EnvPolicy,
) -> Result<DiscoveredConfig, ConfigError> {
    discover_with_cue(scope, dir, explicit_config, env_policy, None)
}

/// Finds and merges config for `scope` starting at `dir`, optionally using
/// `cue_eval` to decode `.cue` config files.
///
/// # Errors
///
/// Fails on sibling collisions, bad paths, cycles, off formats, bad keys, or
/// `.cue` evaluation failures.
pub fn discover_with_cue(
    scope: CallerScope,
    dir: &Path,
    explicit_config: Option<&Path>,
    env_policy: EnvPolicy,
    cue_eval: Option<&dyn CueConfigEvaluator>,
) -> Result<DiscoveredConfig, ConfigError> {
    let mut watched_paths = Vec::new();
    let mut layers = Vec::new();
    let mut visited = BTreeSet::new();

    match scope {
        CallerScope::Cli => {
            collect_cli_layers(
                dir,
                explicit_config,
                cue_eval,
                &mut layers,
                &mut watched_paths,
                &mut visited,
            )?;
        }
        CallerScope::InCode => {
            collect_in_code_layers(
                dir,
                explicit_config,
                cue_eval,
                &mut layers,
                &mut watched_paths,
                &mut visited,
            )?;
        }
    }

    if matches!(env_policy, EnvPolicy::Include) {
        layers.push(env_layer_from_process()?);
    }

    let explicit_backend = layers.iter().rev().find_map(|layer| layer.backend);
    Ok(DiscoveredConfig {
        config: Config::resolve(layers),
        explicit_backend,
        watched_paths,
    })
}

/// Checks and joins a relative config path under `base_dir`.
///
/// Rejects empty, absolute, or `..` paths.
///
/// # Errors
///
/// Fails with [`ConfigError::InvalidPath`] when `raw` leaves `base_dir`.
pub fn resolve_relative_config_path(base_dir: &Path, raw: &str) -> Result<PathBuf, ConfigError> {
    if raw.is_empty() {
        return Err(ConfigError::InvalidPath {
            raw: String::new(),
            detail: "path must not be empty",
        });
    }
    let rel = Path::new(raw);
    let valid = !rel.is_absolute()
        && rel
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    valid
        .then(|| base_dir.join(rel))
        .ok_or_else(|| ConfigError::InvalidPath {
            raw: raw.to_owned(),
            detail: "path must stay relative inside the enclosing directory",
        })
}

/// Loads one config file by extension (`toml`, `yaml`/`yml`, `json`, `cue`).
///
/// # Errors
///
/// Returns [`ConfigError::ReadFile`], [`ConfigError::UnsupportedFormat`],
/// [`ConfigError::CueEvaluatorRequired`], [`ConfigError::UnknownFormat`],
/// [`ConfigError::UnknownKey`], or a format parse error.
pub fn load_layer_file(path: &Path) -> Result<ConfigLayer, ConfigError> {
    load_layer_file_with_cue(path, None)
}

/// Loads one config file by extension, optionally decoding `.cue` files with
/// `cue_eval`.
///
/// # Errors
///
/// Returns [`ConfigError`] on I/O, format, `.cue` evaluation, or key errors.
pub fn load_layer_file_with_cue(
    path: &Path,
    cue_eval: Option<&dyn CueConfigEvaluator>,
) -> Result<ConfigLayer, ConfigError> {
    let raw = fs::read_to_string(path).map_err(|source| ConfigError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    decode_layer_by_ext(path, &raw, cue_eval)
}

pub(crate) fn push_unique(watched_paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !watched_paths.contains(&path) {
        watched_paths.push(path);
    }
}

pub(crate) fn load_layer_chain(
    path: &Path,
    cue_eval: Option<&dyn CueConfigEvaluator>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    let key = path.to_path_buf();
    if !visited.insert(key.clone()) {
        return Err(ConfigError::InvalidPath {
            raw: path.display().to_string(),
            detail: "config file cycle detected",
        });
    }
    let layer = load_layer_file_with_cue(path, cue_eval)?;
    if let Some(rel_base) = layer.base_file.as_deref() {
        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let base_path = resolve_relative_config_path(base_dir, rel_base)?;
        load_layer_chain(&base_path, cue_eval, layers, watched_paths, visited)?;
    }
    visited.remove(&key);
    layers.push(layer);
    push_unique(watched_paths, key);
    Ok(())
}

fn collect_cli_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    cue_eval: Option<&dyn CueConfigEvaluator>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    if let Some(path) = explicit_config {
        let resolved = dir.join(path);
        return load_layer_chain(&resolved, cue_eval, layers, watched_paths, visited);
    }
    if let Some(found) = find_standalone_file(dir)? {
        load_layer_chain(&found, cue_eval, layers, watched_paths, visited)?;
    }
    Ok(())
}

#[cfg(feature = "cargo-metadata")]
fn collect_in_code_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    cue_eval: Option<&dyn CueConfigEvaluator>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    cargo::collect_in_code_layers(
        dir,
        explicit_config,
        cue_eval,
        layers,
        watched_paths,
        visited,
    )
}

#[cfg(not(feature = "cargo-metadata"))]
fn collect_in_code_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    cue_eval: Option<&dyn CueConfigEvaluator>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    collect_cli_layers(
        dir,
        explicit_config,
        cue_eval,
        layers,
        watched_paths,
        visited,
    )
}

fn is_enabled_standalone_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    (cfg!(feature = "toml") && matches!(ext.as_deref(), Some("toml")))
        || (cfg!(feature = "yaml") && matches!(ext.as_deref(), Some("yaml" | "yml")))
        || (cfg!(feature = "json") && matches!(ext.as_deref(), Some("json")))
        || (cfg!(feature = "cue") && matches!(ext.as_deref(), Some("cue")))
}

pub(crate) fn find_standalone_file(dir: &Path) -> Result<Option<PathBuf>, ConfigError> {
    let mut matches = STANDALONE_CANDIDATES
        .iter()
        .map(|rel| dir.join(rel))
        .filter(|path| is_enabled_standalone_ext(path) && path.is_file());
    match (matches.next(), matches.next()) {
        (None, _) => Ok(None),
        (Some(first), None) => Ok(Some(first)),
        (Some(first), Some(second)) => Err(ConfigError::AmbiguousFile { first, second }),
    }
}

fn decode_layer_by_ext(
    path: &Path,
    raw: &str,
    cue_eval: Option<&dyn CueConfigEvaluator>,
) -> Result<ConfigLayer, ConfigError> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("toml") => decode_toml_ext(path, raw),
        Some("yaml" | "yml") => decode_yaml_ext(path, raw),
        Some("json") => decode_json_ext(path, raw),
        Some("cue") => decode_cue_ext(path, raw, cue_eval),
        _ => Err(ConfigError::UnknownFormat {
            path: path.to_path_buf(),
        }),
    }
}

#[cfg(feature = "cue")]
fn decode_cue_ext(
    path: &Path,
    raw: &str,
    cue_eval: Option<&dyn CueConfigEvaluator>,
) -> Result<ConfigLayer, ConfigError> {
    let Some(evaluator) = cue_eval else {
        return Err(ConfigError::CueEvaluatorRequired {
            path: path.to_path_buf(),
        });
    };
    let json = evaluator
        .eval_cue_to_json(path, raw)
        .map_err(|detail| ConfigError::ParseCue {
            path: path.to_path_buf(),
            detail,
        })?;
    crate::parse_json_layer(&json)
}

#[cfg(not(feature = "cue"))]
fn decode_cue_ext(
    path: &Path,
    _raw: &str,
    _cue_eval: Option<&dyn CueConfigEvaluator>,
) -> Result<ConfigLayer, ConfigError> {
    Err(ConfigError::UnsupportedFormat {
        path: path.to_path_buf(),
        feature: "cue",
    })
}

#[cfg(feature = "toml")]
fn decode_toml_ext(_path: &Path, raw: &str) -> Result<ConfigLayer, ConfigError> {
    crate::parse_toml_layer(raw)
}

#[cfg(not(feature = "toml"))]
fn decode_toml_ext(path: &Path, _raw: &str) -> Result<ConfigLayer, ConfigError> {
    Err(ConfigError::UnsupportedFormat {
        path: path.to_path_buf(),
        feature: "toml",
    })
}

#[cfg(feature = "yaml")]
fn decode_yaml_ext(_path: &Path, raw: &str) -> Result<ConfigLayer, ConfigError> {
    crate::parse_yaml_layer(raw)
}

#[cfg(not(feature = "yaml"))]
fn decode_yaml_ext(path: &Path, _raw: &str) -> Result<ConfigLayer, ConfigError> {
    Err(ConfigError::UnsupportedFormat {
        path: path.to_path_buf(),
        feature: "yaml",
    })
}

#[cfg(feature = "json")]
fn decode_json_ext(_path: &Path, raw: &str) -> Result<ConfigLayer, ConfigError> {
    crate::parse_json_layer(raw)
}

#[cfg(not(feature = "json"))]
fn decode_json_ext(path: &Path, _raw: &str) -> Result<ConfigLayer, ConfigError> {
    Err(ConfigError::UnsupportedFormat {
        path: path.to_path_buf(),
        feature: "json",
    })
}
