//! Composable preset emitters (`bok`, `garde`, zero-dep `TryFrom` newtypes,
//! and `schemars`).

pub(crate) mod bok;
pub(crate) mod garde;
pub(crate) mod newtype;
pub(crate) mod schemars;

use std::{cmp::Ordering, collections::BTreeSet};

use kyu_config::{Config, Preset, RustAttr, ValidationMode};
use kyu_ir::{BoundEdge, Definition, NumericBounds};
use proc_macro2::TokenStream;
use quote::quote;

use crate::{
    EmitError,
    rust_syntax::{TraitCaps, UsedImport, parse_derive_path},
};

/// One merged lower or upper bound on a `float` or `number` scalar.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FloatLimit {
    /// Finite `f64` threshold.
    pub(crate) limit: f64,
    /// Inclusive or exclusive comparison edge.
    pub(crate) edge: BoundEdge,
    /// Canonical display text for diagnostics and docs.
    pub(crate) display: String,
}

/// Merges `int_min`/`float_min` and `int_max`/`float_max` on `float` or
/// `number` scalars, keeping the tighter bound on each side.
pub(crate) fn effective_float_bounds(
    def: &Definition,
    bounds: &NumericBounds,
) -> Result<(Option<FloatLimit>, Option<FloatLimit>), EmitError> {
    let min_from_int = bounds
        .int_min
        .map(|b| parse_i128_float_limit(def, b.limit, b.edge))
        .transpose()?;
    let min_from_float = bounds
        .float_min
        .as_ref()
        .map(|b| parse_str_float_limit(def, &b.limit, b.edge))
        .transpose()?;
    let min = pick_tighter_min(min_from_int, min_from_float);

    let max_from_int = bounds
        .int_max
        .map(|b| parse_i128_float_limit(def, b.limit, b.edge))
        .transpose()?;
    let max_from_float = bounds
        .float_max
        .as_ref()
        .map(|b| parse_str_float_limit(def, &b.limit, b.edge))
        .transpose()?;
    let max = pick_tighter_max(max_from_int, max_from_float);

    Ok((min, max))
}

fn parse_i128_float_limit(
    def: &Definition,
    limit: i128,
    edge: BoundEdge,
) -> Result<FloatLimit, EmitError> {
    let display = limit.to_string();
    parse_str_float_limit(def, &display, edge)
}

fn parse_str_float_limit(
    def: &Definition,
    raw: &str,
    edge: BoundEdge,
) -> Result<FloatLimit, EmitError> {
    let value = raw
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| {
            EmitError::unsupported_literal(
                def,
                format!("float bound `{raw}` is not a finite `f64`"),
            )
        })?;
    Ok(FloatLimit {
        limit: value,
        edge,
        display: raw.to_owned(),
    })
}

fn pick_tighter_min(a: Option<FloatLimit>, b: Option<FloatLimit>) -> Option<FloatLimit> {
    match (a, b) {
        (Some(x), Some(y)) => match x.limit.total_cmp(&y.limit) {
            Ordering::Greater => Some(x),
            Ordering::Less => Some(y),
            Ordering::Equal => Some(if matches!(x.edge, BoundEdge::Exclusive) { x } else { y }),
        },
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

fn pick_tighter_max(a: Option<FloatLimit>, b: Option<FloatLimit>) -> Option<FloatLimit> {
    match (a, b) {
        (Some(x), Some(y)) => match x.limit.total_cmp(&y.limit) {
            Ordering::Less => Some(x),
            Ordering::Greater => Some(y),
            Ordering::Equal => Some(if matches!(x.edge, BoundEdge::Exclusive) { x } else { y }),
        },
        (Some(x), None) => Some(x),
        (None, Some(y)) => Some(y),
        (None, None) => None,
    }
}

/// Struct shape controlling which preset derives apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StructLayout {
    /// Named-field struct (`pub struct Foo { ... }`).
    Named,
    /// Single-field tuple newtype (`pub struct Foo(pub T);`).
    TupleNewtype,
}

/// Derive profile for an emitted Rust enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnumDeriveMode {
    /// Unit enum with `Copy` and `#[derive(Serialize, Deserialize)]`.
    CopyDerived,
    /// Unit enum with `Copy` and `#[derive(bok::EnumStr)]`.
    BokEnumStr,
    /// Unit enum with `Copy` and hand-emitted `Serialize`/`Deserialize`.
    CopyCustomCodec,
    /// Data-carrying enum with `#[derive(Serialize, Deserialize)]`.
    OwnedDerived,
}

/// Whether an emitted Rust enum derives `Default`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EnumDefault {
    /// Do not derive `Default`.
    None,
    /// Derive `Default` alongside `#[default]` on the marked variant.
    DeriveDefault,
}

/// Verifies that every preset and option enabled in `config` has its matching
/// Cargo feature compiled into `kyu-emit`.
pub(crate) fn check_preset_features(config: &Config) -> Result<(), EmitError> {
    let missing = [
        (
            matches!(config.preset, Preset::Bok) && !cfg!(feature = "bok"),
            "bok",
        ),
        (
            matches!(config.validation, ValidationMode::Garde) && !cfg!(feature = "garde"),
            "garde",
        ),
        (
            matches!(config.validation, ValidationMode::Newtype)
                && !cfg!(feature = "newtype-validation"),
            "newtype-validation",
        ),
        (config.schemars && !cfg!(feature = "schemars"), "schemars"),
    ]
    .into_iter()
    .find_map(|(blocked, feature)| blocked.then_some(feature));

    missing.map_or(Ok(()), |feature| {
        Err(EmitError::FeatureDisabled { feature })
    })
}

/// Returns `true` when the `bok` preset is both enabled and configured.
#[must_use]
pub(crate) const fn is_bok(config: &Config) -> bool {
    cfg!(feature = "bok") && matches!(config.preset, Preset::Bok)
}

/// Returns `true` when `garde` validation is both enabled and configured.
#[must_use]
pub(crate) const fn is_garde(config: &Config) -> bool {
    cfg!(feature = "garde") && matches!(config.validation, ValidationMode::Garde)
}

/// Returns `true` when zero-dep `TryFrom` newtype validation is enabled and
/// configured.
#[must_use]
pub(crate) const fn is_newtype_validation(config: &Config) -> bool {
    cfg!(feature = "newtype-validation") && matches!(config.validation, ValidationMode::Newtype)
}

/// Returns `true` when `schemars::JsonSchema` emission is enabled and
/// configured.
#[must_use]
pub(crate) const fn is_schemars(config: &Config) -> bool {
    cfg!(feature = "schemars") && config.schemars
}

/// Builds the `#[derive(...)]` attribute for a struct or tuple newtype.
pub(crate) fn struct_derives(
    def: &Definition,
    def_attr: &RustAttr,
    pkg_attr: &RustAttr,
    caps: TraitCaps,
    layout: StructLayout,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<TokenStream, EmitError> {
    let mut derives = vec![quote! { Clone }, quote! { Debug }, quote! { PartialEq }];
    if caps.eq {
        derives.push(quote! { Eq });
    }
    if caps.hash {
        derives.push(quote! { Hash });
    }
    if cfg!(feature = "serde") {
        imports.insert(UsedImport::Serde);
        derives.extend([quote! { Serialize }, quote! { Deserialize }]);
    }
    if is_bok(config) && matches!(layout, StructLayout::Named) {
        derives.extend([
            quote! { bok::Builder },
            quote! { bok::With },
            quote! { bok::Getter },
            quote! { bok::Partial },
        ]);
    }
    if is_garde(config) {
        derives.push(quote! { garde::Validate });
    }
    if is_schemars(config) {
        derives.push(quote! { schemars::JsonSchema });
    }
    append_extra_derives(def, def_attr, pkg_attr, config, &mut derives)?;
    Ok(quote! { #[derive(#(#derives),*)] })
}

/// Builds the `#[derive(...)]` attribute for an enum.
#[expect(
    clippy::too_many_arguments,
    reason = "enum derive assembly combines config, caps, mode, default flag, and imports"
)]
pub(crate) fn enum_derives(
    def: &Definition,
    def_attr: &RustAttr,
    pkg_attr: &RustAttr,
    caps: TraitCaps,
    mode: EnumDeriveMode,
    default_derive: EnumDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<TokenStream, EmitError> {
    let is_copy = matches!(
        mode,
        EnumDeriveMode::CopyDerived | EnumDeriveMode::BokEnumStr | EnumDeriveMode::CopyCustomCodec
    );
    let derive_serde = matches!(
        mode,
        EnumDeriveMode::CopyDerived | EnumDeriveMode::OwnedDerived
    );
    let mut derives = vec![quote! { Clone }];
    if is_copy {
        derives.push(quote! { Copy });
    }
    derives.push(quote! { Debug });
    if matches!(default_derive, EnumDefault::DeriveDefault) {
        derives.push(quote! { Default });
    }
    derives.push(quote! { PartialEq });
    if caps.eq {
        derives.push(quote! { Eq });
    }
    if caps.hash {
        derives.push(quote! { Hash });
    }
    if derive_serde && cfg!(feature = "serde") {
        imports.insert(UsedImport::Serde);
        derives.extend([quote! { Serialize }, quote! { Deserialize }]);
    }
    if matches!(mode, EnumDeriveMode::BokEnumStr) {
        derives.push(quote! { bok::EnumStr });
    }
    if is_garde(config) && matches!(mode, EnumDeriveMode::OwnedDerived) {
        derives.push(quote! { garde::Validate });
    }
    if is_schemars(config) && !matches!(mode, EnumDeriveMode::CopyCustomCodec) {
        derives.push(quote! { schemars::JsonSchema });
    }
    append_extra_derives(def, def_attr, pkg_attr, config, &mut derives)?;
    if matches!(
        mode,
        EnumDeriveMode::BokEnumStr | EnumDeriveMode::CopyCustomCodec
    ) {
        derives.retain(|derive| {
            !matches!(
                derive.to_string().as_str(),
                "Serialize" | "serde :: Serialize" | "Deserialize" | "serde :: Deserialize"
            )
        });
    }
    if is_schemars(config) && matches!(mode, EnumDeriveMode::CopyCustomCodec) {
        derives.retain(|derive| {
            !matches!(
                derive.to_string().as_str(),
                "JsonSchema" | "schemars :: JsonSchema"
            )
        });
    }
    Ok(quote! { #[derive(#(#derives),*)] })
}

pub(crate) fn append_extra_derives(
    def: &Definition,
    def_attr: &RustAttr,
    pkg_attr: &RustAttr,
    config: &Config,
    out: &mut Vec<TokenStream>,
) -> Result<(), EmitError> {
    let mut seen: BTreeSet<String> = out.iter().map(ToString::to_string).collect();
    for raw in config
        .extra_derives
        .iter()
        .chain(pkg_attr.derives.iter())
        .chain(def_attr.derives.iter())
    {
        let derive = parse_derive_path(raw, &def.cue_path, def.span.as_ref())?;
        if seen.insert(derive.to_string()) {
            out.push(derive);
        }
    }
    Ok(())
}
