//! Default helper code for `kyu-emit`.

use std::collections::BTreeSet;

use kyu_config::{
    AttrScope, BytesRepr, Config, FieldIndirection, StringRepr, parse_rust_attributes,
};
use kyu_ir::{Definition, DisjunctionForm, Literal, Scalar, Shape, SourceSpan};
use proc_macro2::{Ident, Literal as ProcLiteral, Span, TokenStream};
use quote::quote;

use crate::{
    EmitError, disjunction::resolve_string_enum_variants, fields::FieldSerdeContext,
    literal_enum::resolve_literal_enum_variants, naming::default_fn_name, rust_syntax::UsedImport,
};

/// Lowered default value output.
pub(crate) enum DefaultEmission {
    /// Type `Default` matches the `CUE` default.
    TraitDefault,
    /// Helper function for `#[serde(default = "...")]`.
    HelperFn {
        /// Helper function name.
        fn_name: String,
        /// Helper function tokens.
        fn_tokens: TokenStream,
    },
}

/// Target field data for one default value.
pub(crate) struct DefaultTarget<'a> {
    /// Shared field context.
    pub(crate) field_ctx: &'a FieldSerdeContext<'a>,
    /// Target def after `Ref` and `Alias` hops.
    pub(crate) resolved_def: Option<&'a Definition>,
    /// Inner shape when the target is a newtype.
    pub(crate) newtype_inner_shape: Option<&'a Shape>,
    /// Active codegen config.
    pub(crate) config: &'a Config,
}

impl DefaultTarget<'_> {
    fn cue_path(&self) -> &str {
        &self.field_ctx.parent.cue_path
    }

    fn span(&self) -> Option<&SourceSpan> {
        self.field_ctx.field.span.as_ref()
    }

    const fn nullable(&self) -> bool {
        self.field_ctx.field.nullable
    }

    const fn indirection(&self) -> Option<FieldIndirection> {
        self.field_ctx.indirection
    }
}

#[derive(Clone, Copy)]
enum FnConstness {
    Const,
    Runtime,
}

/// Builds a default helper for a `CUE` literal.
pub(crate) fn emit_literal_default(
    literal: &Literal,
    target: &DefaultTarget<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<DefaultEmission>, EmitError> {
    if target.newtype_inner_shape.is_none()
        && let Some(def) = target.resolved_def
        && let Shape::Disjunction(disj) = &def.shape
    {
        emit_enum_default(literal, def, disj, target, imports)
    } else {
        emit_value_default(literal, target, imports)
    }
}

fn emit_value_default(
    literal: &Literal,
    target: &DefaultTarget<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<DefaultEmission>, EmitError> {
    let is_newtype = target.newtype_inner_shape.is_some();
    let effective_shape = target
        .newtype_inner_shape
        .or_else(|| target.resolved_def.map(|def| &def.shape));

    if !is_newtype
        && target.indirection().is_none()
        && is_trait_default(literal, effective_shape, target)
    {
        return Ok(Some(DefaultEmission::TraitDefault));
    }

    Ok(
        primitive_literal_expr(literal, effective_shape, target, imports)?.map(
            |(mut constness, mut expr)| {
                if is_newtype && !matches!(literal, Literal::Null) {
                    let base_ty = target.field_ctx.base_ty;
                    expr = quote! { #base_ty(#expr) };
                }

                let (wrapped_const, wrapped_expr) =
                    if matches!(literal, Literal::Null) && target.nullable() {
                        (FnConstness::Const, quote! { None })
                    } else {
                        let wrapped =
                            apply_indirection(expr, target.indirection(), imports, &mut constness);
                        if target.nullable() {
                            (constness, quote! { Some(#wrapped) })
                        } else {
                            (constness, wrapped)
                        }
                    };

                build_helper_fn(target, wrapped_const, &wrapped_expr)
            },
        ),
    )
}

fn emit_enum_default(
    literal: &Literal,
    def: &Definition,
    disj: &kyu_ir::DisjunctionShape,
    target: &DefaultTarget<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<DefaultEmission>, EmitError> {
    if matches!(literal, Literal::Null) && target.nullable() {
        return Ok(Some(DefaultEmission::TraitDefault));
    }
    let matched = find_matching_enum_variant(literal, def, disj)?;
    Ok(matched.map(|(is_default_variant, var_ident)| {
        if is_default_variant
            && target.config.emit_defaults
            && !target.nullable()
            && target.indirection().is_none()
        {
            DefaultEmission::TraitDefault
        } else {
            let base_ty = target.field_ctx.base_ty;
            let mut constness = FnConstness::Const;
            let wrapped = apply_indirection(
                quote! { #base_ty::#var_ident },
                target.indirection(),
                imports,
                &mut constness,
            );
            let body = if target.nullable() {
                quote! { Some(#wrapped) }
            } else {
                wrapped
            };
            build_helper_fn(target, constness, &body)
        }
    }))
}

fn find_matching_enum_variant(
    literal: &Literal,
    def: &Definition,
    disj: &kyu_ir::DisjunctionShape,
) -> Result<Option<(bool, Ident)>, EmitError> {
    match disj.form {
        DisjunctionForm::StringEnum => {
            let Literal::String { text } = literal else {
                return Ok(None);
            };
            let def_attr = parse_rust_attributes(AttrScope::Definition, &def.attributes)?;
            let variants = resolve_string_enum_variants(def, disj, &def_attr)?;
            Ok(variants
                .into_iter()
                .find(|v| v.wire == *text)
                .map(|v| (v.branch.is_default, v.var_ident)))
        }
        DisjunctionForm::LiteralEnum => {
            let variants = resolve_literal_enum_variants(def, disj)?;
            Ok(variants
                .into_iter()
                .find(|(_, branch_lit, _)| branch_lit == literal)
                .map(|(branch, _, ident)| (branch.is_default, ident)))
        }
        DisjunctionForm::Nullable
        | DisjunctionForm::TaggedStruct
        | DisjunctionForm::Untagged
        | DisjunctionForm::Mixed => Ok(None),
    }
}

fn apply_indirection(
    expr: TokenStream,
    indirection: Option<FieldIndirection>,
    imports: &mut BTreeSet<UsedImport>,
    constness: &mut FnConstness,
) -> TokenStream {
    match indirection {
        Some(FieldIndirection::Box) => {
            *constness = FnConstness::Runtime;
            quote! { Box::new(#expr) }
        }
        Some(FieldIndirection::Arc) => {
            *constness = FnConstness::Runtime;
            imports.insert(UsedImport::Arc);
            quote! { Arc::new(#expr) }
        }
        None => expr,
    }
}

fn build_helper_fn(
    target: &DefaultTarget<'_>,
    constness: FnConstness,
    body: &TokenStream,
) -> DefaultEmission {
    let field_ty = target.field_ctx.field_ty;
    let ret_ty = if target.nullable() {
        quote! { Option<#field_ty> }
    } else {
        field_ty.clone()
    };
    let fn_name = default_fn_name(target.field_ctx.parent_name, target.field_ctx.rust_name);
    let fn_ident = Ident::new(&fn_name, Span::call_site());
    let fn_tokens = match constness {
        FnConstness::Const => quote! {
            const fn #fn_ident() -> #ret_ty {
                #body
            }
        },
        FnConstness::Runtime => quote! {
            fn #fn_ident() -> #ret_ty {
                #body
            }
        },
    };
    DefaultEmission::HelperFn { fn_name, fn_tokens }
}

fn is_trait_default(literal: &Literal, shape: Option<&Shape>, target: &DefaultTarget<'_>) -> bool {
    if target.nullable() {
        return matches!(literal, Literal::Null);
    }
    match literal {
        Literal::Null => true,
        Literal::Bool { flag } => !*flag,
        Literal::Int { number } => *number == 0,
        Literal::Uint { number } => *number == 0,
        Literal::Float { decimal } => decimal
            .parse::<f64>()
            .is_ok_and(|value| value.is_finite() && value == 0.0 && value.is_sign_positive()),
        Literal::String { text } => {
            text.is_empty()
                && matches!(target.config.string_repr, StringRepr::OwnedString)
                && matches!(
                    shape,
                    None | Some(Shape::Primitive {
                        scalar: Scalar::String,
                        numeric_bounds: _,
                        string_rules: _,
                    })
                )
        }
        Literal::Bytes { bytes } => {
            bytes.is_empty() && matches!(target.config.bytes_repr, BytesRepr::VecU8)
        }
    }
}

fn primitive_literal_expr(
    literal: &Literal,
    shape: Option<&Shape>,
    target: &DefaultTarget<'_>,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<(FnConstness, TokenStream)>, EmitError> {
    match literal {
        Literal::Null => Ok(Some((FnConstness::Const, quote! { None }))),
        Literal::Bool { flag } => Ok(Some((FnConstness::Const, quote! { #flag }))),
        Literal::Int { number } => {
            let expr = if is_float_target(shape) {
                float_literal_expr(&number.to_string(), target)?
            } else {
                signed_int_expr(*number)?
            };
            Ok(Some((FnConstness::Const, expr)))
        }
        Literal::Uint { number } => {
            let expr = if is_float_target(shape) {
                float_literal_expr(&number.to_string(), target)?
            } else {
                let lit = ProcLiteral::u128_unsuffixed(*number);
                quote! { #lit }
            };
            Ok(Some((FnConstness::Const, expr)))
        }
        Literal::Float { decimal } => {
            let expr = float_literal_expr(decimal, target)?;
            Ok(Some((FnConstness::Const, expr)))
        }
        Literal::String { text } => match shape {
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
                Ok(Some((FnConstness::Runtime, expr)))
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
                | Shape::Disjunction(_)
                | Shape::Alias {
                    target: _,
                    newtype: _,
                }
                | Shape::Ref { target: _ }
                | Shape::Any
                | Shape::Constrained { inner: _, rules: _ },
            ) => Ok(None),
        },
        Literal::Bytes { bytes } => {
            let expr = match target.config.bytes_repr {
                BytesRepr::VecU8 => quote! { vec![#(#bytes),*] },
                BytesRepr::BoxSlice => quote! { Box::from([#(#bytes),*]) },
            };
            Ok(Some((FnConstness::Runtime, expr)))
        }
    }
}

const fn is_float_target(shape: Option<&Shape>) -> bool {
    matches!(
        shape,
        Some(Shape::Primitive {
            scalar: Scalar::Float | Scalar::Number,
            numeric_bounds: _,
            string_rules: _,
        })
    )
}

fn float_literal_expr(decimal: &str, target: &DefaultTarget<'_>) -> Result<TokenStream, EmitError> {
    let val = decimal
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| EmitError::UnsupportedLiteral {
            path: target.cue_path().to_owned(),
            detail: format!("float default `{decimal}` is not representable as a finite `f64`"),
            span: target.span().cloned(),
        })?;
    let lit = ProcLiteral::f64_unsuffixed(val);
    Ok(quote! { #lit })
}

fn signed_int_expr(number: i128) -> Result<TokenStream, EmitError> {
    if number >= 0 {
        let lit = ProcLiteral::u128_unsuffixed(number.unsigned_abs());
        Ok(quote! { #lit })
    } else {
        let expr: syn::Expr = syn::parse_str(&number.to_string())
            .map_err(|source| EmitError::InvalidSyntax { source })?;
        Ok(quote! { #expr })
    }
}
