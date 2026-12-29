//! Composable preset emitters (`bok`, `garde`, zero-dep `TryFrom` newtypes,
//! and `schemars`).

pub(crate) mod bok;
pub(crate) mod garde;
pub(crate) mod newtype;
pub(crate) mod schemars;

use std::collections::BTreeSet;

use kyu_config::{Config, Preset, RustAttr, ValidationMode};
use kyu_ir::Definition;
use proc_macro2::TokenStream;
use quote::quote;

use crate::{
    EmitError,
    rust_syntax::{TraitCaps, UsedImport, parse_derive_path},
};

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
    Ok(quote! { #[derive(#(#derives),*)] })
}

fn append_extra_derives(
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
        if seen.insert(raw.clone()) {
            out.push(parse_derive_path(raw, &def.cue_path, def.span.as_ref())?);
        }
    }
    Ok(())
}
