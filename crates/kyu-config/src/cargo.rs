//! Reads Cargo workspace and package config for Rust callers.

use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
};

use toml::Value as TomlValue;

use crate::{
    ConfigError, ConfigLayer,
    discover::{
        CueConfigEvaluator, find_standalone_file, load_layer_chain, push_unique,
        resolve_relative_config_path,
    },
    layer::check_known_keys,
};

#[derive(Clone, Copy)]
enum MetadataSection {
    Workspace,
    Package,
}

#[derive(Clone, Copy)]
enum StandaloneFallback {
    Discover,
    Skip,
}

pub(crate) fn collect_in_code_layers(
    dir: &Path,
    explicit_config: Option<&Path>,
    cue_eval: Option<&dyn CueConfigEvaluator>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    let crate_manifest = find_nearest_cargo_toml(dir);
    let crate_dir = crate_manifest.as_deref().and_then(Path::parent);
    let ws_manifest = crate_dir.and_then(find_enclosing_workspace);
    let discover_fallback = if explicit_config.is_some() {
        StandaloneFallback::Skip
    } else {
        StandaloneFallback::Discover
    };

    if let Some(ws_path) = ws_manifest.as_deref() {
        load_cargo_metadata_layers(
            ws_path,
            MetadataSection::Workspace,
            discover_fallback,
            cue_eval,
            layers,
            watched_paths,
            visited,
        )?;
    }

    if let Some(pkg_path) = crate_manifest.as_deref() {
        let fallback = if ws_manifest.as_deref() == Some(pkg_path) {
            StandaloneFallback::Skip
        } else {
            discover_fallback
        };
        load_cargo_metadata_layers(
            pkg_path,
            MetadataSection::Package,
            fallback,
            cue_eval,
            layers,
            watched_paths,
            visited,
        )?;
    } else if explicit_config.is_none()
        && let Some(found) = find_standalone_file(dir)?
    {
        load_layer_chain(&found, cue_eval, layers, watched_paths, visited)?;
    }

    if let Some(path) = explicit_config {
        let resolved = dir.join(path);
        load_layer_chain(&resolved, cue_eval, layers, watched_paths, visited)?;
    }
    Ok(())
}

fn find_nearest_cargo_toml(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join("Cargo.toml"))
        .find(|candidate| candidate.is_file())
}

fn find_enclosing_workspace(crate_dir: &Path) -> Option<PathBuf> {
    for ancestor in crate_dir.ancestors() {
        let manifest = ancestor.join("Cargo.toml");
        let Ok(raw) = fs::read_to_string(&manifest) else {
            continue;
        };
        let Ok(doc) = toml::from_str::<toml::Table>(&raw) else {
            continue;
        };
        let Some(ws) = doc.get("workspace").and_then(TomlValue::as_table) else {
            continue;
        };
        let rel = crate_dir.strip_prefix(ancestor).ok()?;
        let rel_str = normalized_rel_path(rel)?;
        return (rel_str.is_empty() || workspace_owns_member(ws, &rel_str)).then_some(manifest);
    }
    None
}

fn normalized_rel_path(rel: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts.join("/"))
}

pub(crate) fn workspace_owns_member(workspace: &toml::Table, rel_member: &str) -> bool {
    let rel_path = Path::new(rel_member);
    let members = table_string_array(workspace, "members");
    let explicit_literal_member = members.iter().any(|entry| {
        !entry.contains(['*', '?'])
            && entry.trim_start_matches("./").trim_matches('/') == rel_member
    });
    let excluded = table_string_array(workspace, "exclude")
        .iter()
        .any(|entry| {
            let trimmed = entry.trim_start_matches("./").trim_matches('/');
            (!trimmed.is_empty() && rel_path.starts_with(trimmed))
                || path_glob_matches(entry, rel_member)
        });
    if excluded && !explicit_literal_member {
        return false;
    }
    members.is_empty() || members.iter().any(|pat| path_glob_matches(pat, rel_member))
}

fn table_string_array<'a>(table: &'a toml::Table, key: &str) -> Vec<&'a str> {
    table
        .get(key)
        .and_then(TomlValue::as_array)
        .map_or_default(|entries| entries.iter().filter_map(TomlValue::as_str).collect())
}

pub(crate) fn path_glob_matches(pattern: &str, candidate: &str) -> bool {
    let pat_parts: Vec<&str> = pattern
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let cand_parts: Vec<&str> = candidate
        .trim_matches('/')
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    segments_match(&pat_parts, &cand_parts)
}

fn segments_match(pat: &[&str], cand: &[&str]) -> bool {
    let mut pat_idx = 0usize;
    let mut cand_idx = 0usize;
    let mut globstar_pat: Option<usize> = None;
    let mut globstar_cand = 0usize;

    while cand_idx < cand.len() {
        match (pat.get(pat_idx).copied(), cand.get(cand_idx).copied()) {
            (Some("**"), _) => {
                globstar_pat = Some(pat_idx);
                globstar_cand = cand_idx;
                pat_idx += 1;
            }
            (Some(p), Some(c)) if component_glob_matches(p, c) => {
                pat_idx += 1;
                cand_idx += 1;
            }
            _ => {
                let Some(saved_pat) = globstar_pat else {
                    return false;
                };
                globstar_cand += 1;
                cand_idx = globstar_cand;
                pat_idx = saved_pat + 1;
            }
        }
    }
    while matches!(pat.get(pat_idx), Some(&"**")) {
        pat_idx += 1;
    }
    pat_idx == pat.len()
}

fn component_glob_matches(pattern: &str, candidate: &str) -> bool {
    let p_chars: Vec<char> = pattern.chars().collect();
    let c_chars: Vec<char> = candidate.chars().collect();
    let mut pat_idx = 0usize;
    let mut cand_idx = 0usize;
    let mut star_pat: Option<usize> = None;
    let mut star_cand = 0usize;

    while cand_idx < c_chars.len() {
        match (
            p_chars.get(pat_idx).copied(),
            c_chars.get(cand_idx).copied(),
        ) {
            (Some('*'), _) => {
                star_pat = Some(pat_idx);
                star_cand = cand_idx;
                pat_idx += 1;
            }
            (Some('?'), Some(_)) => {
                pat_idx += 1;
                cand_idx += 1;
            }
            (Some(pc), Some(cc)) if pc == cc => {
                pat_idx += 1;
                cand_idx += 1;
            }
            _ => {
                let Some(saved_pat) = star_pat else {
                    return false;
                };
                star_cand += 1;
                cand_idx = star_cand;
                pat_idx = saved_pat + 1;
            }
        }
    }
    while matches!(p_chars.get(pat_idx), Some('*')) {
        pat_idx += 1;
    }
    pat_idx == p_chars.len()
}

fn load_cargo_metadata_layers(
    manifest_path: &Path,
    section: MetadataSection,
    fallback: StandaloneFallback,
    cue_eval: Option<&dyn CueConfigEvaluator>,
    layers: &mut Vec<ConfigLayer>,
    watched_paths: &mut Vec<PathBuf>,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<(), ConfigError> {
    let raw = fs::read_to_string(manifest_path).map_err(|source| ConfigError::ReadFile {
        path: manifest_path.to_path_buf(),
        source,
    })?;
    push_unique(watched_paths, manifest_path.to_path_buf());

    let doc: toml::Table =
        toml::from_str(&raw).map_err(|source| ConfigError::ParseToml { source })?;
    let root_key = match section {
        MetadataSection::Workspace => "workspace",
        MetadataSection::Package => "package",
    };
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let inline_layer = doc
        .get(root_key)
        .and_then(TomlValue::as_table)
        .and_then(|parent| parent.get("metadata"))
        .and_then(TomlValue::as_table)
        .and_then(|meta| meta.get("kyu"))
        .and_then(TomlValue::as_table)
        .map(|kyu_table| {
            check_known_keys(kyu_table.keys().map(String::as_str))?;
            TomlValue::Table(kyu_table.clone())
                .try_into::<ConfigLayer>()
                .map_err(|source| ConfigError::ParseToml { source })
        })
        .transpose()?;

    if let Some(rel_cfg) = inline_layer
        .as_ref()
        .and_then(|layer| layer.base_file.as_deref())
    {
        let cfg_path = resolve_relative_config_path(base_dir, rel_cfg)?;
        load_layer_chain(&cfg_path, cue_eval, layers, watched_paths, visited)?;
    } else if matches!(fallback, StandaloneFallback::Discover)
        && let Some(found) = find_standalone_file(base_dir)?
    {
        load_layer_chain(&found, cue_eval, layers, watched_paths, visited)?;
    }

    if let Some(layer) = inline_layer {
        layers.push(layer);
    }
    Ok(())
}
