//! Config discovery for CLI and in-code callers.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

#[cfg(feature = "cargo-metadata")]
use toml::Value as TomlValue;

#[cfg(feature = "cargo-metadata")]
use crate::layer::check_known_keys;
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

/// Caller scope that picks which config files load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallerScope {
    /// Standalone CLI (`kyu`): reads `.config/kyu.*`, `.kyu.*`, and `kyu.*`
    /// only. Never reads `Cargo.toml`.
    Cli,
    /// In-code Rust callers (`kyu::codegen`, `kyu-macros`, `build-rs`): reads
    /// `[workspace.metadata.kyu]` and `[package.metadata.kyu]` plus optional
    /// relative `config` files.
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
/// Fails on sibling collisions, bad paths, off formats, or bad keys.
pub fn discover(
    scope: CallerScope,
    dir: &Path,
    explicit_config: Option<&Path>,
    env_policy: EnvPolicy,
) -> Result<DiscoveredConfig, ConfigError> {
    let mut watched_paths = Vec::new();
    let mut layers = Vec::new();

    match scope {
        CallerScope::Cli => {
            collect_cli_layers(dir, explicit_config, &mut layers, &mut watched_paths)?;
        }
        CallerScope::InCode => {
            collect_in_code_layers(dir, explicit_config, &mut layers, &mut watched_paths)?;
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
/// [`ConfigError::UnknownKey`], or a format parse error.
pub fn load_layer_file(path: &Path) -> Result<ConfigLayer, ConfigError> {
    let raw = fs::read_to_string(path).map_err(|source| ConfigError::ReadFile {
        path: path.to_path_buf(),
        source,
    })?;
    decode_layer_by_ext(path, &raw)
}

fn collect_cli_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
) -> Result<(), ConfigError> {
    if let Some(path) = explicit_config {
        let resolved = dir.join(path);
        layers.push(load_layer_file(&resolved)?);
        watched_paths.push(resolved);
        return Ok(());
    }
    if let Some(found) = find_standalone_file(dir)? {
        layers.push(load_layer_file(&found)?);
        watched_paths.push(found);
    }
    Ok(())
}

#[cfg(feature = "cargo-metadata")]
fn collect_in_code_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
) -> Result<(), ConfigError> {
    let crate_manifest = find_nearest_cargo_toml(dir);
    let crate_dir = crate_manifest.as_deref().and_then(Path::parent);

    if let Some(pkg_dir) = crate_dir
        && let Some(ws_manifest) = find_enclosing_workspace(pkg_dir)
    {
        load_cargo_metadata_layers(
            &ws_manifest,
            MetadataSection::Workspace,
            layers,
            watched_paths,
        )?;
    }

    if let Some(manifest) = crate_manifest {
        load_cargo_metadata_layers(&manifest, MetadataSection::Package, layers, watched_paths)?;
    }

    if let Some(path) = explicit_config {
        let resolved = dir.join(path);
        layers.push(load_layer_file(&resolved)?);
        watched_paths.push(resolved);
    }
    Ok(())
}

#[cfg(not(feature = "cargo-metadata"))]
fn collect_in_code_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
) -> Result<(), ConfigError> {
    collect_cli_layers(dir, explicit_config, layers, watched_paths)
}

fn is_enabled_standalone_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    (cfg!(feature = "toml") && matches!(ext.as_deref(), Some("toml")))
        || (cfg!(feature = "yaml") && matches!(ext.as_deref(), Some("yaml" | "yml")))
        || (cfg!(feature = "json") && matches!(ext.as_deref(), Some("json")))
}

fn find_standalone_file(dir: &Path) -> Result<Option<PathBuf>, ConfigError> {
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

fn decode_layer_by_ext(path: &Path, raw: &str) -> Result<ConfigLayer, ConfigError> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("toml") => decode_toml_ext(path, raw),
        Some("yaml" | "yml") => decode_yaml_ext(path, raw),
        Some("json") => decode_json_ext(path, raw),
        Some("cue") => Err(ConfigError::UnsupportedFormat {
            path: path.to_path_buf(),
            feature: "cue",
        }),
        _ => Err(ConfigError::UnknownFormat {
            path: path.to_path_buf(),
        }),
    }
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

#[cfg(feature = "cargo-metadata")]
#[derive(Clone, Copy)]
enum MetadataSection {
    Workspace,
    Package,
}

#[cfg(feature = "cargo-metadata")]
fn find_nearest_cargo_toml(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join("Cargo.toml"))
        .find(|candidate| candidate.is_file())
}

#[cfg(feature = "cargo-metadata")]
fn find_enclosing_workspace(crate_dir: &Path) -> Option<PathBuf> {
    crate_dir.ancestors().skip(1).find_map(|ancestor| {
        let manifest = ancestor.join("Cargo.toml");
        let raw = fs::read_to_string(&manifest).ok()?;
        let doc: toml::Table = toml::from_str(&raw).ok()?;
        let ws = doc.get("workspace")?.as_table()?;
        let rel = crate_dir.strip_prefix(ancestor).ok()?;
        let rel_str = rel.to_str()?;
        workspace_owns_member(ws, rel_str).then_some(manifest)
    })
}

#[cfg(feature = "cargo-metadata")]
fn workspace_owns_member(workspace: &toml::Table, rel_member: &str) -> bool {
    let excluded = table_string_array(workspace, "exclude")
        .iter()
        .any(|pat| simple_glob_matches(pat, rel_member));
    if excluded {
        return false;
    }
    let members = table_string_array(workspace, "members");
    members.is_empty()
        || members
            .iter()
            .any(|pat| simple_glob_matches(pat, rel_member))
}

#[cfg(feature = "cargo-metadata")]
fn table_string_array<'a>(table: &'a toml::Table, key: &str) -> Vec<&'a str> {
    table
        .get(key)
        .and_then(TomlValue::as_array)
        .map_or_default(|entries| entries.iter().filter_map(TomlValue::as_str).collect())
}

#[cfg(feature = "cargo-metadata")]
fn simple_glob_matches(pattern: &str, candidate: &str) -> bool {
    let norm_pat = pattern.trim_matches('/');
    let norm_cand = candidate.trim_matches('/');
    norm_pat == norm_cand
        || norm_pat.split_once('*').is_some_and(|(prefix, suffix)| {
            norm_cand.starts_with(prefix) && norm_cand.ends_with(suffix)
        })
}

#[cfg(feature = "cargo-metadata")]
fn load_cargo_metadata_layers(
    manifest_path: &Path,
    section: MetadataSection,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
) -> Result<(), ConfigError> {
    let raw = fs::read_to_string(manifest_path).map_err(|source| ConfigError::ReadFile {
        path: manifest_path.to_path_buf(),
        source,
    })?;
    watched_paths.push(manifest_path.to_path_buf());

    let doc: toml::Table =
        toml::from_str(&raw).map_err(|source| ConfigError::ParseToml { source })?;
    let root_key = match section {
        MetadataSection::Workspace => "workspace",
        MetadataSection::Package => "package",
    };
    let Some(kyu_table) = doc
        .get(root_key)
        .and_then(TomlValue::as_table)
        .and_then(|parent| parent.get("metadata"))
        .and_then(TomlValue::as_table)
        .and_then(|meta| meta.get("kyu"))
        .and_then(TomlValue::as_table)
    else {
        return Ok(());
    };

    check_known_keys(kyu_table.keys().map(String::as_str))?;
    let inline_layer: ConfigLayer = TomlValue::Table(kyu_table.clone())
        .try_into()
        .map_err(|source| ConfigError::ParseToml { source })?;

    if let Some(rel_cfg) = inline_layer.base_file.as_deref() {
        let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
        let cfg_path = resolve_relative_config_path(base_dir, rel_cfg)?;
        layers.push(load_layer_file(&cfg_path)?);
        watched_paths.push(cfg_path);
    }

    layers.push(inline_layer);
    Ok(())
}
