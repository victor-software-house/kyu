//! `schemars::JsonSchema` derive and attribute emission (`schemars = true`).

use std::collections::BTreeSet;

use kyu_ir::{Definition, Literal};
use proc_macro2::{Ident, Literal as ProcLiteral, TokenStream};
use quote::quote;

use crate::{EmitError, naming::serde_kebab_case, rust_syntax::UsedImport};

/// Whether every string-enum variant matches Serde/Schemars `kebab-case`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SchemarsCaseStyle {
    /// Every variant matches `kebab-case`.
    KebabAll,
    /// Emit explicit per-variant `#[schemars(rename = "...")]`.
    Mixed,
}

/// Returns the `#[schemars(...)]` container attribute for a `bok::EnumStr`
/// enum (which omits `#[serde(...)]`).
#[must_use]
pub(crate) fn bok_enum_container_attr(style: SchemarsCaseStyle) -> TokenStream {
    match style {
        SchemarsCaseStyle::KebabAll => quote! { #[schemars(rename_all = "kebab-case")] },
        SchemarsCaseStyle::Mixed => quote! {},
    }
}

/// Returns the `#[schemars(...)]` variant attribute for a `bok::EnumStr`
/// variant.
#[must_use]
pub(crate) fn bok_enum_variant_attr(
    wire: &str,
    ident_name: &str,
    style: SchemarsCaseStyle,
) -> TokenStream {
    if matches!(style, SchemarsCaseStyle::Mixed) && wire != ident_name {
        quote! { #[schemars(rename = #wire)] }
    } else {
        quote! {}
    }
}

/// Decides `SchemarsCaseStyle` for a slice of `(ident_name, wire)` pairs.
#[must_use]
pub(crate) fn classify_enum_case<'a>(
    pairs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> SchemarsCaseStyle {
    if pairs
        .into_iter()
        .all(|(ident, wire)| serde_kebab_case(ident) == wire)
    {
        SchemarsCaseStyle::KebabAll
    } else {
        SchemarsCaseStyle::Mixed
    }
}

/// Emits a custom `schemars::JsonSchema` impl for a `LiteralEnum` whose wire
/// values are JSON integers, booleans, floats, or mixed literals.
pub(crate) fn emit_literal_enum_json_schema(
    def: &Definition,
    ident: &Ident,
    type_name: &str,
    literals: &[Literal],
    imports: &mut BTreeSet<UsedImport>,
) -> Result<TokenStream, EmitError> {
    let mut json_elems = Vec::with_capacity(literals.len());
    for lit in literals {
        json_elems.push(literal_to_json_macro_token(def, lit)?);
    }
    imports.insert(UsedImport::Borrow);
    let expect_deprecated = if def.deprecated.is_some() {
        quote! { #[expect(deprecated, reason = "generated impl for deprecated type")] }
    } else {
        quote! {}
    };
    Ok(quote! {
        #expect_deprecated
        impl schemars::JsonSchema for #ident {
            fn schema_name() -> borrow::Cow<'static, str> {
                borrow::Cow::Borrowed(#type_name)
            }

            fn schema_id() -> borrow::Cow<'static, str> {
                borrow::Cow::Owned(format!("{}::{}", module_path!(), #type_name))
            }

            fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "enum": [#(#json_elems),*]
                })
            }
        }
    })
}

fn literal_to_json_macro_token(def: &Definition, lit: &Literal) -> Result<TokenStream, EmitError> {
    match lit {
        Literal::Null => Ok(quote! { null }),
        Literal::Bool { flag } => Ok(quote! { #flag }),
        Literal::Int { number } => match (i64::try_from(*number), u64::try_from(*number)) {
            (Ok(val), _) => {
                let tok = ProcLiteral::i64_suffixed(val);
                Ok(quote! { #tok })
            }
            (Err(_), Ok(val)) => {
                let tok = ProcLiteral::u64_suffixed(val);
                Ok(quote! { #tok })
            }
            (Err(_), Err(_)) => Err(EmitError::unsupported_literal(
                def,
                format!("integer literal `{number}` exceeds JSON 64-bit range"),
            )),
        },
        Literal::Uint { number } => match u64::try_from(*number) {
            Ok(val) => {
                let tok = ProcLiteral::u64_suffixed(val);
                Ok(quote! { #tok })
            }
            Err(err) => Err(EmitError::unsupported_literal(
                def,
                format!("unsigned literal `{number}` exceeds JSON 64-bit range: {err}"),
            )),
        },
        Literal::Float { decimal } => {
            let val = decimal
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    EmitError::unsupported_literal(
                        def,
                        format!("float literal `{decimal}` is not a finite `f64`"),
                    )
                })?;
            let tok = ProcLiteral::f64_unsuffixed(val);
            Ok(quote! { #tok })
        }
        Literal::String { text } => Ok(quote! { #text }),
        Literal::Bytes { bytes } => Ok(quote! { [#(#bytes),*] }),
    }
}
