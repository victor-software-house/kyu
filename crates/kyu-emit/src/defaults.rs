//! Default value helper generation for `kyu-emit`.

use std::collections::BTreeSet;

use kyu_config::{BytesRepr, Config, StringRepr};
use kyu_ir::{Literal, Scalar, Shape};
use proc_macro2::{Ident, Literal as ProcLiteral, Span, TokenStream};
use quote::quote;

use crate::{
    naming::{default_fn_name, to_pascal_case},
    rust_syntax::UsedImport,
};

/// Result of lowering one field default into Serde attributes and helper code.
pub(crate) enum DefaultEmission {
    /// Field type's `Default::default()` already matches the `CUE` default.
    TraitDefault,
    /// Dedicated helper function referenced by `#[serde(default = "...")]`.
    HelperFn {
        /// Function name for `#[serde(default = "...")]`.
        fn_name: String,
        /// Emitted helper function tokens.
        fn_tokens: TokenStream,
    },
}

/// Information describing a field's default target type.
pub(crate) struct DefaultTarget<'a> {
    /// Parent Rust type name.
    pub(crate) parent_name: &'a str,
    /// Field wire name.
    pub(crate) field_name: &'a str,
    /// Resolved inner Rust type tokens (before `Option<...>`).
    pub(crate) inner_ty: &'a TokenStream,
    /// Underlying `CUE` shape of the inner type, if available.
    pub(crate) inner_shape: Option<&'a Shape>,
    /// Whether the field is nullable (`Option<inner_ty>`).
    pub(crate) nullable: bool,
    /// Resolved codegen configuration.
    pub(crate) config: &'a Config,
}

/// Builds a [`DefaultEmission`] for a concrete `CUE` [`Literal`].
pub(crate) fn emit_literal_default(
    literal: &Literal,
    target: &DefaultTarget<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Option<DefaultEmission> {
    if is_trait_default(literal, target) {
        return Some(DefaultEmission::TraitDefault);
    }

    let (is_const, raw_expr) = literal_expr(literal, target, imports)?;
    let (ret_ty, body) = if target.nullable {
        let inner = target.inner_ty;
        (quote! { Option<#inner> }, quote! { Some(#raw_expr) })
    } else {
        (target.inner_ty.clone(), raw_expr)
    };

    let fn_name = default_fn_name(target.parent_name, target.field_name);
    let fn_ident = Ident::new(&fn_name, Span::call_site());
    let fn_tokens = if is_const {
        quote! {
            const fn #fn_ident() -> #ret_ty {
                #body
            }
        }
    } else {
        quote! {
            fn #fn_ident() -> #ret_ty {
                #body
            }
        }
    };
    Some(DefaultEmission::HelperFn { fn_name, fn_tokens })
}

fn is_trait_default(literal: &Literal, target: &DefaultTarget<'_>) -> bool {
    if target.nullable {
        return matches!(literal, Literal::Null);
    }
    match literal {
        Literal::Null => true,
        Literal::Bool { flag } => !*flag,
        Literal::Int { number } => *number == 0,
        Literal::Uint { number } => *number == 0,
        Literal::Float { decimal } => decimal
            .parse::<f64>()
            .is_ok_and(|value| value == 0.0 && value.is_sign_positive()),
        Literal::String { text } => {
            text.is_empty() && matches!(target.config.string_repr, StringRepr::OwnedString)
        }
        Literal::Bytes { bytes } => {
            bytes.is_empty() && matches!(target.config.bytes_repr, BytesRepr::VecU8)
        }
    }
}

fn literal_expr(
    literal: &Literal,
    target: &DefaultTarget<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Option<(bool, TokenStream)> {
    match literal {
        Literal::Null => Some((true, quote! { None })),
        Literal::Bool { flag } => Some((true, quote! { #flag })),
        Literal::Int { number } => {
            let expr = signed_int_expr(*number)?;
            Some((true, expr))
        }
        Literal::Uint { number } => {
            let lit = ProcLiteral::u128_unsuffixed(*number);
            Some((true, quote! { #lit }))
        }
        Literal::Float { decimal } => {
            let val: f64 = decimal.parse().ok()?;
            let lit = ProcLiteral::f64_unsuffixed(val);
            Some((true, quote! { #lit }))
        }
        Literal::String { text } => match target.inner_shape {
            Some(Shape::Disjunction(_)) => {
                let variant = Ident::new(&to_pascal_case(text), Span::call_site());
                let ty = target.inner_ty;
                Some((true, quote! { #ty::#variant }))
            }
            Some(Shape::Primitive {
                scalar: Scalar::String,
                numeric_bounds: _,
                string_rules: _,
            })
            | None => {
                let expr = match target.config.string_repr {
                    StringRepr::OwnedString => quote! { String::from(#text) },
                    StringRepr::BoxStr => quote! { Box::from(#text) },
                    StringRepr::ArcStr => {
                        imports.insert(UsedImport::Arc);
                        quote! { Arc::from(#text) }
                    }
                };
                Some((false, expr))
            }
            Some(
                Shape::Primitive {
                    scalar:
                        Scalar::Bool
                        | Scalar::Null
                        | Scalar::Bytes
                        | Scalar::Int
                        | Scalar::Uint
                        | Scalar::Float
                        | Scalar::Number,
                    numeric_bounds: _,
                    string_rules: _,
                }
                | Shape::Literal { literal: _ }
                | Shape::Struct(_)
                | Shape::List(_)
                | Shape::Tuple(_)
                | Shape::Map(_)
                | Shape::Alias {
                    target: _,
                    newtype: _,
                }
                | Shape::Ref { target: _ }
                | Shape::Any
                | Shape::Constrained { inner: _, rules: _ },
            ) => None,
        },
        Literal::Bytes { bytes } => {
            let expr = match target.config.bytes_repr {
                BytesRepr::VecU8 => quote! { vec![#(#bytes),*] },
                BytesRepr::BoxSlice => quote! { Box::from([#(#bytes),*]) },
            };
            Some((false, expr))
        }
    }
}

fn signed_int_expr(number: i128) -> Option<TokenStream> {
    if number >= 0 {
        let lit = ProcLiteral::u128_unsuffixed(number.unsigned_abs());
        Some(quote! { #lit })
    } else {
        let expr: syn::Expr = syn::parse_str(&number.to_string()).ok()?;
        Some(quote! { #expr })
    }
}
