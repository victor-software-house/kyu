//! Rust syntax tokens, trait analysis, and integer width rules.

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{
    AttrScope, BytesRepr, Config, IntDefault, ListRepr, OpenStructs, StringRepr, Visibility,
    parse_rust_attributes,
};
use kyu_ir::{
    BoundEdge, DisjunctionForm, IntBound, Literal, NumericBounds, Scalar, Schema, SchemaId, Shape,
    SourceSpan, StructOpenness,
};
use proc_macro2::{Ident, Span, TokenStream};
use quote::quote;

use crate::EmitError;

/// Minimal standard and crate imports tracked per emitted file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum UsedImport {
    /// `core::fmt`
    Fmt,
    /// `std::borrow`
    Borrow,
    /// `std::collections::BTreeMap`
    BTreeMap,
    /// `std::collections::HashSet`
    HashSet,
    /// `std::error`
    StdError,
    /// `std::sync::Arc`
    Arc,
    /// `serde::{Deserialize, Serialize}`
    Serde,
    /// `serde_json::Value as JsonValue`
    JsonDynamic,
}

/// Derivable standard traits proven safe for a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TraitCaps {
    /// Supports `Eq`.
    pub(crate) eq: bool,
    /// Supports `Hash`.
    pub(crate) hash: bool,
    /// Supports `Default`.
    pub(crate) default: bool,
}

impl TraitCaps {
    const ALL: Self = Self {
        eq: true,
        hash: true,
        default: true,
    };

    const VALUE_ONLY: Self = Self {
        eq: true,
        hash: true,
        default: false,
    };

    const FLOAT_LIKE: Self = Self {
        eq: false,
        hash: false,
        default: false,
    };

    const fn combine(self, other: Self) -> Self {
        Self {
            eq: self.eq && other.eq,
            hash: self.hash && other.hash,
            default: self.default && other.default,
        }
    }

    const fn with_default(self) -> Self {
        Self {
            default: true,
            ..self
        }
    }
}

/// Computes `Eq` / `Hash` / `Default` trait capabilities across `schema`.
#[must_use]
pub(crate) fn compute_trait_caps(
    schema: &Schema,
    config: &Config,
) -> BTreeMap<SchemaId, TraitCaps> {
    let mut caps: BTreeMap<SchemaId, TraitCaps> = schema
        .definitions
        .keys()
        .map(|id| (id.clone(), TraitCaps::ALL))
        .collect();

    for _ in 0..schema.definitions.len().saturating_add(1) {
        let mut changed = false;
        for (id, def) in &schema.definitions {
            let next = shape_caps(&def.shape, &caps, config);
            if caps.get(id).copied() != Some(next) {
                caps.insert(id.clone(), next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    caps
}

fn shape_caps(shape: &Shape, caps: &BTreeMap<SchemaId, TraitCaps>, config: &Config) -> TraitCaps {
    match shape {
        Shape::Primitive {
            scalar,
            numeric_bounds: _,
            string_rules: _,
        } => match scalar {
            Scalar::Float | Scalar::Number => TraitCaps::FLOAT_LIKE,
            Scalar::Bool
            | Scalar::Null
            | Scalar::String
            | Scalar::Bytes
            | Scalar::Int
            | Scalar::Uint => TraitCaps::ALL,
        },
        Shape::Literal { literal } => match literal {
            Literal::Float { decimal: _ } => TraitCaps::FLOAT_LIKE,
            Literal::Null
            | Literal::Bool { flag: _ }
            | Literal::Int { number: _ }
            | Literal::Uint { number: _ }
            | Literal::String { text: _ }
            | Literal::Bytes { bytes: _ } => TraitCaps::VALUE_ONLY,
        },
        Shape::Any => TraitCaps {
            eq: false,
            hash: false,
            default: true,
        },
        Shape::Struct(st) => struct_caps(st, caps, config),
        Shape::List(list) => caps
            .get(&list.element)
            .copied()
            .unwrap_or(TraitCaps::ALL)
            .with_default(),
        Shape::Map(map) => caps
            .get(&map.entry_schema)
            .copied()
            .unwrap_or(TraitCaps::ALL)
            .with_default(),
        Shape::Tuple(tuple) => {
            if tuple.tail.is_some() {
                return TraitCaps {
                    eq: false,
                    hash: false,
                    default: true,
                };
            }
            let mut acc = TraitCaps::VALUE_ONLY;
            for elem_id in &tuple.elements {
                let elem = caps.get(elem_id).copied().unwrap_or(TraitCaps::ALL);
                acc = acc.combine(elem);
            }
            acc
        }
        Shape::Disjunction(disj) => {
            if matches!(disj.form, DisjunctionForm::Nullable) && disj.branches.is_empty() {
                return TraitCaps {
                    eq: false,
                    hash: false,
                    default: true,
                };
            }
            let has_default = matches!(
                disj.form,
                DisjunctionForm::StringEnum | DisjunctionForm::LiteralEnum
            ) && disj.branches.iter().any(|b| b.is_default);
            let mut acc = TraitCaps {
                eq: true,
                hash: true,
                default: has_default,
            };
            for branch in &disj.branches {
                let child = caps
                    .get(&branch.schema_id)
                    .copied()
                    .unwrap_or(TraitCaps::ALL);
                acc.eq &= child.eq;
                acc.hash &= child.hash;
            }
            acc
        }
        Shape::Alias { target, newtype: _ } | Shape::Ref { target } => {
            caps.get(target).copied().unwrap_or(TraitCaps::ALL)
        }
        Shape::Constrained { inner, rules: _ } => {
            caps.get(inner).copied().unwrap_or(TraitCaps::ALL)
        }
    }
}

fn struct_caps(
    st: &kyu_ir::StructShape,
    caps: &BTreeMap<SchemaId, TraitCaps>,
    config: &Config,
) -> TraitCaps {
    let mut acc = TraitCaps::VALUE_ONLY;
    let flattens_json_value = st.patterns.len() > 1
        || (st.patterns.is_empty()
            && matches!(st.openness, StructOpenness::Open)
            && matches!(config.open_structs, OpenStructs::Flatten));
    if flattens_json_value {
        acc.eq = false;
        acc.hash = false;
    }
    for field in &st.fields {
        if let Ok(field_attr) = parse_rust_attributes(AttrScope::Field, &field.attributes) {
            if field_attr.skip {
                continue;
            }
            if field_attr.type_override.is_some() {
                acc.eq = false;
                acc.hash = false;
                continue;
            }
        }
        let child = caps
            .get(&field.schema_id)
            .copied()
            .unwrap_or(TraitCaps::ALL);
        acc.eq &= child.eq;
        acc.hash &= child.hash;
    }
    for pat in &st.patterns {
        let child = caps
            .get(&pat.entry_schema)
            .copied()
            .unwrap_or(TraitCaps::ALL);
        acc.eq &= child.eq;
        acc.hash &= child.hash;
    }
    acc
}

/// Picks the Rust integer name for a `CUE` integer scalar and bounds.
#[must_use]
pub(crate) fn choose_int_name(
    scalar: Scalar,
    bounds: Option<&NumericBounds>,
    mode: IntDefault,
) -> &'static str {
    match mode {
        IntDefault::I64 => match scalar {
            Scalar::Uint => "u64",
            Scalar::Bool
            | Scalar::Null
            | Scalar::String
            | Scalar::Bytes
            | Scalar::Int
            | Scalar::Float
            | Scalar::Number => "i64",
        },
        IntDefault::I128 => match scalar {
            Scalar::Uint => "u128",
            Scalar::Bool
            | Scalar::Null
            | Scalar::String
            | Scalar::Bytes
            | Scalar::Int
            | Scalar::Float
            | Scalar::Number => "i128",
        },
        IntDefault::Narrowest => narrowest_int_name(scalar, bounds),
    }
}

fn narrowest_int_name(scalar: Scalar, bounds: Option<&NumericBounds>) -> &'static str {
    let min_val = bounds
        .and_then(|b| b.int_min)
        .and_then(effective_min)
        .or_else(|| matches!(scalar, Scalar::Uint).then_some(0));
    let max_val = bounds.and_then(|b| b.int_max).and_then(effective_max);

    let unsigned_tiers = [
        (i128::from(u8::MAX), "u8"),
        (i128::from(u16::MAX), "u16"),
        (i128::from(u32::MAX), "u32"),
        (i128::from(u64::MAX), "u64"),
    ];
    let signed_tiers = [
        (i128::from(i8::MIN), i128::from(i8::MAX), "i8"),
        (i128::from(i16::MIN), i128::from(i16::MAX), "i16"),
        (i128::from(i32::MIN), i128::from(i32::MAX), "i32"),
        (i128::from(i64::MIN), i128::from(i64::MAX), "i64"),
    ];

    match (min_val, max_val) {
        (Some(lo), Some(hi)) if lo >= 0 && hi >= lo => unsigned_tiers
            .iter()
            .find(|(limit, _)| hi <= *limit)
            .map_or("u128", |(_, name)| *name),
        (Some(lo), Some(hi)) if hi >= lo => signed_tiers
            .iter()
            .find(|(min_lim, max_lim, _)| lo >= *min_lim && hi <= *max_lim)
            .map_or("i128", |(_, _, name)| *name),
        (Some(lo), None) if lo >= 0 => "u64",
        _ => "i64",
    }
}

const fn effective_min(bound: IntBound) -> Option<i128> {
    match bound.edge {
        BoundEdge::Inclusive => Some(bound.limit),
        BoundEdge::Exclusive => bound.limit.checked_add(1),
    }
}

const fn effective_max(bound: IntBound) -> Option<i128> {
    match bound.edge {
        BoundEdge::Inclusive => Some(bound.limit),
        BoundEdge::Exclusive => bound.limit.checked_sub(1),
    }
}

/// Emits the Rust owned string type and records any needed import.
#[must_use]
pub(crate) fn string_type_tokens(
    repr: StringRepr,
    imports: &mut BTreeSet<UsedImport>,
) -> TokenStream {
    match repr {
        StringRepr::OwnedString => quote! { String },
        StringRepr::BoxStr => quote! { Box<str> },
        StringRepr::ArcStr => {
            imports.insert(UsedImport::Arc);
            quote! { Arc<str> }
        }
    }
}

/// Emits the Rust owned bytes type.
#[must_use]
pub(crate) fn bytes_type_tokens(repr: BytesRepr) -> TokenStream {
    match repr {
        BytesRepr::VecU8 => quote! { Vec<u8> },
        BytesRepr::BoxSlice => quote! { Box<[u8]> },
    }
}

/// Wraps an element type in the configured sequence container.
#[must_use]
pub(crate) fn list_type_tokens(elem: &TokenStream, repr: ListRepr) -> TokenStream {
    match repr {
        ListRepr::Vec => quote! { Vec<#elem> },
        ListRepr::BoxSlice => quote! { Box<[#elem]> },
    }
}

/// Module scope used when lowering [`Visibility::Private`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModuleScope {
    /// Emitting one standalone file.
    SingleFile,
    /// Emitting sibling files under a generated `mod.rs` barrel.
    MultiFile,
}

/// Emits Rust visibility tokens for an item.
///
/// Private items in multi-file layouts become `pub(super)` so `mod.rs` and
/// sibling modules can import them while keeping them private outside.
#[must_use]
pub(crate) fn scoped_vis_tokens(vis: Visibility, scope: ModuleScope) -> TokenStream {
    match (vis, scope) {
        (Visibility::Pub, _) => quote! { pub },
        (Visibility::PubCrate, _) => quote! { pub(crate) },
        (Visibility::Private, ModuleScope::SingleFile) => quote! {},
        (Visibility::Private, ModuleScope::MultiFile) => quote! { pub(super) },
    }
}

/// Emits Rust visibility tokens for top-level declarations.
#[must_use]
pub(crate) fn vis_tokens(vis: Visibility) -> TokenStream {
    scoped_vis_tokens(vis, ModuleScope::SingleFile)
}

/// Formats doc comment lines into `#[doc = "..."]` attributes.
#[must_use]
pub(crate) fn doc_attr_tokens(lines: &[String], fallback: &str, config: &Config) -> TokenStream {
    if config.emit_docs && !lines.is_empty() {
        let docs = lines.iter().map(|line| {
            let text = if line.is_empty() { String::new() } else { format!(" {line}") };
            quote! { #[doc = #text] }
        });
        quote! { #(#docs)* }
    } else {
        let text = format!(" {fallback}");
        quote! { #[doc = #text] }
    }
}

/// Formats an optional `CUE` `@deprecated(...)` payload into `#[deprecated]`.
#[must_use]
pub(crate) fn deprecated_attr_tokens(raw: Option<&str>) -> TokenStream {
    raw.map_or_else(
        || quote! {},
        |body| {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                quote! { #[deprecated] }
            } else {
                let note = trimmed
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(trimmed);
                quote! { #[deprecated(note = #note)] }
            }
        },
    )
}

/// Parses a `@rust(type = "...")` override into a `syn::Type`.
pub(crate) fn parse_type_override(
    raw: &str,
    path: &str,
    span: Option<&SourceSpan>,
) -> Result<TokenStream, EmitError> {
    let ty: syn::Type = syn::parse_str(raw).map_err(|err| EmitError::InvalidOverride {
        path: path.to_owned(),
        detail: format!("invalid Rust type `{raw}`: {err}"),
        span: span.cloned(),
    })?;
    Ok(quote! { #ty })
}

/// Parses a derive macro path from `extra_derives` or `@rust(derive(...))`.
pub(crate) fn parse_derive_path(
    raw: &str,
    path: &str,
    span: Option<&SourceSpan>,
) -> Result<TokenStream, EmitError> {
    let parsed: syn::Path = syn::parse_str(raw).map_err(|err| EmitError::InvalidOverride {
        path: path.to_owned(),
        detail: format!("invalid derive path `{raw}`: {err}"),
        span: span.cloned(),
    })?;
    Ok(quote! { #parsed })
}

/// Parses a scalar type name (`u16`, `i64`, etc.) into a Rust `Ident`.
#[must_use]
pub(crate) fn scalar_ident(name: &str) -> Ident {
    Ident::new(name, Span::call_site())
}
