//! Model types for `kyu::cue_include!` macro calls.

use kyu_config::{BoolMode, Config, Preset, UnsupportedRule, ValidationMode, Visibility};
use proc_macro2::Span;
use syn::{Ident, LitStr};

/// Known option keys in `cue_include! { ... }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bok::EnumStr)]
#[bok(rename_all = "snake_case")]
pub(crate) enum OptionKey {
    File,
    Config,
    Preset,
    Validation,
    BoolMode,
    Vis,
    Schemars,
    NonExhaustive,
    EmitDocs,
    EmitDefaults,
    UnsupportedRule,
}

/// Value kind for editor completion probes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueDomain {
    Preset,
    Validation,
    BoolMode,
    UnsupportedRule,
}

/// Parsed `cue_include!` options and spans for editor probes.
#[derive(Default)]
pub(crate) struct IncludeSpec {
    /// Relative `.cue` file path.
    pub(crate) file: Option<LitStr>,
    /// Optional relative config path.
    pub(crate) config: Option<LitStr>,
    /// Optional preset (`serde` or `bok`).
    pub(crate) preset: Option<Preset>,
    /// Optional check mode (`none`, `garde`, or `newtype`).
    pub(crate) validation: Option<ValidationMode>,
    /// Optional bool setter style (`flag` or `param`).
    pub(crate) bool_mode: Option<BoolMode>,
    /// Optional item visibility (`pub`, `pub(crate)`, or `private`).
    pub(crate) vis: Option<Visibility>,
    /// Optional `schemars::JsonSchema` derive flag.
    pub(crate) schemars: Option<bool>,
    /// Optional `#[non_exhaustive]` flag.
    pub(crate) non_exhaustive: Option<bool>,
    /// Optional doc-comment flag.
    pub(crate) emit_docs: Option<bool>,
    /// Optional default-value flag.
    pub(crate) emit_defaults: Option<bool>,
    /// Optional rule policy (`warn`, `error`, or `comment`).
    pub(crate) unsupported_rule: Option<UnsupportedRule>,
    /// Known key spans for hover docs.
    pub(crate) key_probes: Vec<Ident>,
    /// Known keyword spans for hover docs.
    pub(crate) keyword_probes: Vec<(ValueDomain, Ident)>,
    /// Unknown key spans for completion probes.
    pub(crate) partial_keys: Vec<Ident>,
    /// Unknown keyword spans for completion probes.
    pub(crate) partial_keywords: Vec<(ValueDomain, Ident)>,
    /// Call-site span used when `file` is missing.
    pub(crate) invocation_span: Option<Span>,
}

impl IncludeSpec {
    /// Applies inline macro overrides onto [`Config`].
    pub(crate) fn apply_to(&self, config: &mut Config) {
        if let Some(preset) = self.preset {
            config.preset = preset;
        }
        if let Some(validation) = self.validation {
            config.validation = validation;
        }
        if let Some(bool_mode) = self.bool_mode {
            config.bool_mode = bool_mode;
        }
        if let Some(vis) = self.vis {
            config.vis = vis;
        }
        if let Some(schemars) = self.schemars {
            config.schemars = schemars;
        }
        if let Some(non_exhaustive) = self.non_exhaustive {
            config.non_exhaustive = non_exhaustive;
        }
        if let Some(emit_docs) = self.emit_docs {
            config.emit_docs = emit_docs;
        }
        if let Some(emit_defaults) = self.emit_defaults {
            config.emit_defaults = emit_defaults;
        }
        if let Some(unsupported_rule) = self.unsupported_rule {
            config.unsupported_rule = unsupported_rule;
        }
    }
}
