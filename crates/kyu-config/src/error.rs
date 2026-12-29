//! Config and `@rust(...)` error types.

use core::mem;
use std::{io, path::PathBuf};

use kyu_ir::SourceSpan;
use thiserror::Error;
#[cfg(feature = "toml")]
use toml::de::Error as TomlError;

/// Failure while finding, reading, or checking `kyu` config.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Failed to read a config file from disk.
    #[error("failed to read `{}`", path.display())]
    ReadFile {
        /// File path that could not be read.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Two sibling config files exist in the same folder.
    #[error(
        "ambiguous config files at the same scope: `{}` and `{}`; pass `--config` or set `config`",
        first.display(),
        second.display()
    )]
    AmbiguousFile {
        /// First config file found.
        first: PathBuf,
        /// Second config file found.
        second: PathBuf,
    },
    /// Config path left its folder or used a root path.
    #[error("invalid relative config path `{raw}`: {detail}")]
    InvalidPath {
        /// Raw path string from config metadata.
        raw: String,
        /// Why the path was rejected.
        detail: &'static str,
    },
    /// Unknown top-level config key with an optional typo hint.
    #[error("unknown config key `{key}`{}", format_hint(hint.as_deref()))]
    UnknownKey {
        /// Unknown key name.
        key: String,
        /// Closest valid key within edit distance 2.
        hint: Option<String>,
    },
    /// Bad env var value for a `KYU_*` setting.
    #[error("invalid value `{raw}` for `{var}`: expected one of {expected}")]
    InvalidEnv {
        /// Env var name.
        var: &'static str,
        /// Raw env value.
        raw: String,
        /// Allowed values list.
        expected: &'static str,
    },
    /// Config file format needs an optional feature not turned on.
    #[error("config file `{}` requires feature `{feature}`", path.display())]
    UnsupportedFormat {
        /// Path with an off format.
        path: PathBuf,
        /// Feature needed to read this format.
        feature: &'static str,
    },
    /// `CUE` config file needs an active `CUE` frontend evaluator.
    #[error(
        "config file `{}` requires a `CUE` evaluator (use `kyu-extract` to decode `.cue` config)",
        path.display()
    )]
    CueEvaluatorRequired {
        /// Path to the `.cue` config file.
        path: PathBuf,
    },
    /// Failed to evaluate a `CUE` config document.
    #[cfg(feature = "cue")]
    #[cfg_attr(docsrs, doc(cfg(feature = "cue")))]
    #[error("failed to evaluate CUE config `{}`: {detail}", path.display())]
    ParseCue {
        /// Path to the `.cue` config file.
        path: PathBuf,
        /// Underlying evaluator error detail.
        detail: String,
    },
    /// Config file extension is not recognized by `kyu`.
    #[error(
        "unsupported config file format for `{}`: expected `.toml`, `.yaml`, `.yml`, `.json`, or `.cue`",
        path.display()
    )]
    UnknownFormat {
        /// Path with an unrecognized extension.
        path: PathBuf,
    },
    /// Failed to decode a `TOML` config document.
    #[cfg(feature = "toml")]
    #[cfg_attr(docsrs, doc(cfg(feature = "toml")))]
    #[error("failed to parse TOML config")]
    ParseToml {
        /// Underlying `toml` decode error.
        #[source]
        source: TomlError,
    },
    /// Failed to decode a `YAML` config document.
    #[cfg(feature = "yaml")]
    #[cfg_attr(docsrs, doc(cfg(feature = "yaml")))]
    #[error("failed to parse YAML config")]
    ParseYaml {
        /// Underlying `serde_saphyr` decode error.
        #[source]
        source: serde_saphyr::Error,
    },
    /// Failed to decode a `JSON` config document.
    #[cfg(feature = "json")]
    #[cfg_attr(docsrs, doc(cfg(feature = "json")))]
    #[error("failed to parse JSON config")]
    ParseJson {
        /// Underlying `serde_json` decode error.
        #[source]
        source: serde_json::Error,
    },
    /// Malformed `@rust(...)` attribute syntax.
    #[error("invalid `@rust(...)` syntax: {detail}")]
    AttrSyntax {
        /// Syntax error detail.
        detail: String,
        /// Optional source span in the `CUE` file.
        span: Option<SourceSpan>,
    },
    /// Unknown key inside `@rust(...)`.
    #[error("unknown `@rust(...)` key `{key}`{}", format_hint(hint.as_deref()))]
    AttrUnknownKey {
        /// Unknown attribute key.
        key: String,
        /// Optional close-match suggestion.
        hint: Option<String>,
        /// Optional source span in the `CUE` file.
        span: Option<SourceSpan>,
    },
    /// Conflicting or out-of-scope `@rust(...)` attribute options.
    #[error("conflicting `@rust(...)` options: {detail}")]
    AttrConflict {
        /// Description of the conflict.
        detail: String,
        /// Optional source span in the `CUE` file.
        span: Option<SourceSpan>,
    },
}

impl ConfigError {
    /// Returns the stable dot-namespaced diagnostic code for this error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ReadFile { path: _, source: _ } => "kyu.config.read_file",
            Self::AmbiguousFile {
                first: _,
                second: _,
            } => "kyu.config.ambiguous_file",
            Self::InvalidPath { raw: _, detail: _ } => "kyu.config.invalid_path",
            Self::UnknownKey { key: _, hint: _ } => "kyu.config.unknown_key",
            Self::InvalidEnv {
                var: _,
                raw: _,
                expected: _,
            } => "kyu.config.invalid_env",
            Self::UnsupportedFormat {
                path: _,
                feature: _,
            } => "kyu.config.unsupported_format",
            Self::CueEvaluatorRequired { path: _ } => "kyu.config.cue_evaluator_required",
            #[cfg(feature = "cue")]
            Self::ParseCue { path: _, detail: _ } => "kyu.config.parse_cue",
            Self::UnknownFormat { path: _ } => "kyu.config.unknown_format",
            #[cfg(feature = "toml")]
            Self::ParseToml { source: _ } => "kyu.config.parse_toml",
            #[cfg(feature = "yaml")]
            Self::ParseYaml { source: _ } => "kyu.config.parse_yaml",
            #[cfg(feature = "json")]
            Self::ParseJson { source: _ } => "kyu.config.parse_json",
            Self::AttrSyntax { detail: _, span: _ } => "kyu.attr.syntax",
            Self::AttrUnknownKey {
                key: _,
                hint: _,
                span: _,
            } => "kyu.attr.unknown_key",
            Self::AttrConflict { detail: _, span: _ } => "kyu.attr.conflict",
        }
    }

    /// Returns the `CUE` source span associated with an attribute error, if
    /// any.
    #[must_use]
    pub const fn span(&self) -> Option<&SourceSpan> {
        match self {
            Self::AttrSyntax { detail: _, span }
            | Self::AttrUnknownKey {
                key: _,
                hint: _,
                span,
            }
            | Self::AttrConflict { detail: _, span } => span.as_ref(),
            Self::ReadFile { path: _, source: _ }
            | Self::AmbiguousFile {
                first: _,
                second: _,
            }
            | Self::InvalidPath { raw: _, detail: _ }
            | Self::UnknownKey { key: _, hint: _ }
            | Self::InvalidEnv {
                var: _,
                raw: _,
                expected: _,
            }
            | Self::UnsupportedFormat {
                path: _,
                feature: _,
            }
            | Self::CueEvaluatorRequired { path: _ }
            | Self::UnknownFormat { path: _ } => None,
            #[cfg(feature = "cue")]
            Self::ParseCue { path: _, detail: _ } => None,
            #[cfg(feature = "toml")]
            Self::ParseToml { source: _ } => None,
            #[cfg(feature = "yaml")]
            Self::ParseYaml { source: _ } => None,
            #[cfg(feature = "json")]
            Self::ParseJson { source: _ } => None,
        }
    }
}

fn format_hint(hint: Option<&str>) -> String {
    hint.map_or_else(String::new, |suggestion| {
        format!("; did you mean `{suggestion}`?")
    })
}

/// Finds the closest canonical candidate within edit distance 2.
#[must_use]
pub(crate) fn closest_key<'a>(needle: &str, candidates: &[&'a str]) -> Option<&'a str> {
    candidates
        .iter()
        .filter_map(|&candidate| {
            let dist = levenshtein(needle, candidate);
            (dist <= 2).then_some((dist, candidate))
        })
        .min_by_key(|&(dist, _)| dist)
        .map(|(_, candidate)| candidate)
}

fn levenshtein(left: &str, right: &str) -> usize {
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    let mut prev: Vec<usize> = (0..=right_chars.len()).collect();
    let mut curr = vec![0usize; right_chars.len() + 1];

    for (i, &lc) in left_chars.iter().enumerate() {
        if let Some(first) = curr.first_mut() {
            *first = i + 1;
        }
        for (j, &rc) in right_chars.iter().enumerate() {
            let cost = usize::from(lc != rc);
            let del = prev
                .get(j + 1)
                .copied()
                .unwrap_or(usize::MAX)
                .saturating_add(1);
            let ins = curr.get(j).copied().unwrap_or(usize::MAX).saturating_add(1);
            let sub = prev
                .get(j)
                .copied()
                .unwrap_or(usize::MAX)
                .saturating_add(cost);
            if let Some(slot) = curr.get_mut(j + 1) {
                *slot = del.min(ins).min(sub);
            }
        }
        mem::swap(&mut prev, &mut curr);
    }

    prev.last().copied().unwrap_or(usize::MAX)
}
