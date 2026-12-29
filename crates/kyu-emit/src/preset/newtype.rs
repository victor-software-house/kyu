//! Checked `TryFrom` newtype emission (`validation = "newtype"`).

mod analyze;
mod render;

use std::collections::BTreeSet;

pub(crate) use analyze::analyze_schema_newtypes;
use kyu_config::{Config, ListRepr, StringRepr};
use kyu_ir::{
    BoundEdge, ConstraintRule, Definition, IntBound, ListRules, Literal, NumericBounds, Scalar,
    Shape, StringRules,
};
use proc_macro2::{Literal as ProcLiteral, TokenStream};
use quote::quote;
pub(crate) use render::CrossModuleDefault;
use render::{
    NewtypeRenderSpec, ScalarOrd, render_copy_scalar_newtype, render_list_newtype,
    render_string_newtype,
};

use crate::{
    EmitError,
    rust_syntax::{TraitCaps, UsedImport, choose_int_name, scalar_ident, string_type_tokens},
};

/// Whether a checked newtype derives `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NewtypeCopy {
    /// Wrapper derives `Copy` (number types).
    Copy,
    /// Wrapper owns heap data (`String`, `Vec`).
    Owned,
}

/// Metadata kept for one checked newtype.
#[derive(Clone, Debug)]
pub(crate) struct NewtypeMeta {
    /// Whether the wrapper derives `Copy`.
    pub(crate) copy: NewtypeCopy,
    /// Rule checked on compile-time defaults.
    pub(crate) invariant: NewtypeInvariant,
}

/// Output of one checked newtype.
pub(crate) struct ValidatedNewtype {
    /// Struct, error, and trait tokens.
    pub(crate) declarations: Vec<TokenStream>,
    /// Copy and rule metadata for callers.
    pub(crate) meta: NewtypeMeta,
    /// Rules routed to `unsupported_rule`.
    pub(crate) unmapped_rules: Vec<ConstraintRule>,
}

/// Rule that checks compile-time defaults.
#[derive(Clone, Debug)]
pub(crate) enum NewtypeInvariant {
    /// Inclusive int bounds.
    IntRange {
        min: Option<i128>,
        max: Option<i128>,
    },
    /// Finite float bounds.
    FloatRange {
        min: Option<(f64, BoundEdge)>,
        max: Option<(f64, BoundEdge)>,
    },
    /// String char-count bounds.
    StringLen {
        min_chars: Option<usize>,
        max_chars: Option<usize>,
    },
    /// List length and unique rules.
    ListLen,
}

impl NewtypeInvariant {
    /// Checks that a compile-time `CUE` literal fits the wrapper rules.
    pub(crate) fn check_literal(&self, def: &Definition, lit: &Literal) -> Result<(), EmitError> {
        let valid = match (self, lit) {
            (Self::IntRange { min, max }, Literal::Int { number }) => {
                min.is_none_or(|lo| *number >= lo) && max.is_none_or(|hi| *number <= hi)
            }
            (Self::IntRange { min, max }, Literal::Uint { number }) => i128::try_from(*number)
                .is_ok_and(|n| min.is_none_or(|lo| n >= lo) && max.is_none_or(|hi| n <= hi)),
            (Self::FloatRange { min, max }, Literal::Float { decimal }) => decimal
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .is_some_and(|v| check_float_bounds(v, *min, *max)),
            (Self::FloatRange { min, max }, Literal::Int { number }) => number
                .to_string()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .is_some_and(|v| check_float_bounds(v, *min, *max)),
            (
                Self::StringLen {
                    min_chars,
                    max_chars,
                },
                Literal::String { text },
            ) => {
                let count = text.chars().count();
                min_chars.is_none_or(|lo| count >= lo) && max_chars.is_none_or(|hi| count <= hi)
            }
            (_, Literal::Null) => true,
            _ => false,
        };
        if valid {
            Ok(())
        } else {
            Err(EmitError::unsupported_literal(
                def,
                "default literal violates the generated newtype validation bounds",
            ))
        }
    }
}

/// Emits a checked newtype when `shape` adds real runtime bounds.
#[expect(
    clippy::too_many_arguments,
    reason = "newtype entry passes definition metadata, visibility, cross-module default flag, and imports"
)]
pub(crate) fn maybe_emit_newtype(
    def: &Definition,
    shape: &Shape,
    type_name: &str,
    vis: &TokenStream,
    docs_lines: &[String],
    cross_module_default: CrossModuleDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<ValidatedNewtype>, EmitError> {
    match shape {
        Shape::Primitive {
            scalar,
            numeric_bounds,
            string_rules,
        } => match (numeric_bounds, string_rules) {
            (Some(bounds), _) => emit_numeric_newtype(
                def,
                *scalar,
                bounds,
                type_name,
                vis,
                docs_lines,
                cross_module_default,
                config,
                imports,
            ),
            (None, Some(rules)) => emit_string_newtype(
                def,
                rules,
                type_name,
                vis,
                docs_lines,
                cross_module_default,
                config,
                imports,
            ),
            (None, None) => Ok(None),
        },
        Shape::List(_)
        | Shape::Literal { literal: _ }
        | Shape::Struct(_)
        | Shape::Tuple(_)
        | Shape::Map(_)
        | Shape::Disjunction(_)
        | Shape::Alias {
            target: _,
            newtype: _,
        }
        | Shape::Ref { target: _ }
        | Shape::Any
        | Shape::Constrained { inner: _, rules: _ } => Ok(None),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "newtype codegen passes definition metadata, visibility, and module import set"
)]
fn emit_numeric_newtype(
    def: &Definition,
    scalar: Scalar,
    bounds: &NumericBounds,
    type_name: &str,
    vis: &TokenStream,
    docs_lines: &[String],
    cross_module_default: CrossModuleDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<ValidatedNewtype>, EmitError> {
    if matches!(scalar, Scalar::Int | Scalar::Uint) {
        return emit_int_newtype(
            def,
            scalar,
            bounds,
            type_name,
            vis,
            docs_lines,
            cross_module_default,
            config,
            imports,
        );
    }
    emit_float_newtype(
        def,
        bounds,
        type_name,
        vis,
        docs_lines,
        cross_module_default,
        config,
        imports,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "int newtype codegen passes definition metadata, visibility, and module import set"
)]
fn emit_int_newtype(
    def: &Definition,
    scalar: Scalar,
    bounds: &NumericBounds,
    type_name: &str,
    vis: &TokenStream,
    docs_lines: &[String],
    cross_module_default: CrossModuleDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<ValidatedNewtype>, EmitError> {
    let ty_name = choose_int_name(scalar, Some(bounds), config.int_default);
    let (ty_min, ty_max) = int_type_limits(ty_name);
    let lo = bounds.int_min.and_then(effective_min);
    let hi = bounds.int_max.and_then(effective_max);

    let need_lo = lo.filter(|v| *v > ty_min);
    let need_hi = hi.filter(|v| *v < ty_max);
    if need_lo.is_none() && need_hi.is_none() {
        return Ok(None);
    }

    let mut checks = Vec::new();
    let mut summary_parts = Vec::new();
    match (need_lo, need_hi) {
        (Some(min_v), Some(max_v)) => {
            let lo_lit = int_literal_tokens(min_v)?;
            let hi_lit = int_literal_tokens(max_v)?;
            checks.push(quote! { (#lo_lit..=#hi_lit).contains(&value) });
        }
        (Some(min_v), None) => {
            let lo_lit = int_literal_tokens(min_v)?;
            checks.push(quote! { value >= #lo_lit });
        }
        (None, Some(max_v)) => {
            let hi_lit = int_literal_tokens(max_v)?;
            checks.push(quote! { value <= #hi_lit });
        }
        (None, None) => {}
    }
    if let Some(min_v) = lo {
        summary_parts.push(format!(">={min_v}"));
    }
    if let Some(max_v) = hi {
        summary_parts.push(format!("<={max_v}"));
    }

    let inner_ident = scalar_ident(ty_name);
    let inner_ty = quote! { #inner_ident };
    let cond = quote! { #(#checks)&&* };
    let summary = summary_parts.join(" & ");
    let spec = NewtypeRenderSpec {
        def,
        type_name,
        inner_str: ty_name,
        inner_ty: &inner_ty,
        vis,
        docs_lines,
        summary: &summary,
        cond: &cond,
        cross_module_default,
        config,
    };
    let decls = render_copy_scalar_newtype(&spec, ScalarOrd::Total, imports)?;

    Ok(Some(ValidatedNewtype {
        declarations: decls,
        meta: NewtypeMeta {
            copy: NewtypeCopy::Copy,
            invariant: NewtypeInvariant::IntRange { min: lo, max: hi },
        },
        unmapped_rules: Vec::new(),
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "float newtype codegen passes definition metadata, visibility, cross-module flag, and imports"
)]
fn emit_float_newtype(
    def: &Definition,
    bounds: &NumericBounds,
    type_name: &str,
    vis: &TokenStream,
    docs_lines: &[String],
    cross_module_default: CrossModuleDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<ValidatedNewtype>, EmitError> {
    if bounds.float_min.is_none() && bounds.float_max.is_none() {
        return Ok(None);
    }
    let mut checks = vec![quote! { value.is_finite() }];
    let mut summary_parts = Vec::new();
    let mut min_bound = None;
    let mut max_bound = None;

    if let Some(ref bound) = bounds.float_min {
        let val = parse_finite_f64(def, &bound.limit)?;
        min_bound = Some((val, bound.edge));
        match bound.edge {
            BoundEdge::Inclusive => summary_parts.push(format!(">={}", bound.limit)),
            BoundEdge::Exclusive => summary_parts.push(format!(">{}", bound.limit)),
        }
    }
    if let Some(ref bound) = bounds.float_max {
        let val = parse_finite_f64(def, &bound.limit)?;
        max_bound = Some((val, bound.edge));
        match bound.edge {
            BoundEdge::Inclusive => summary_parts.push(format!("<={}", bound.limit)),
            BoundEdge::Exclusive => summary_parts.push(format!("<{}", bound.limit)),
        }
    }
    match (min_bound, max_bound) {
        (Some((lo, BoundEdge::Inclusive)), Some((hi, BoundEdge::Inclusive))) => {
            let lo_lit = ProcLiteral::f64_unsuffixed(lo);
            let hi_lit = ProcLiteral::f64_unsuffixed(hi);
            checks.push(quote! { (#lo_lit..=#hi_lit).contains(&value) });
        }
        (Some((lo, BoundEdge::Inclusive)), Some((hi, BoundEdge::Exclusive))) => {
            let lo_lit = ProcLiteral::f64_unsuffixed(lo);
            let hi_lit = ProcLiteral::f64_unsuffixed(hi);
            checks.push(quote! { (#lo_lit..#hi_lit).contains(&value) });
        }
        (lo_opt, hi_opt) => {
            if let Some((lo, edge)) = lo_opt {
                let lo_lit = ProcLiteral::f64_unsuffixed(lo);
                checks.push(match edge {
                    BoundEdge::Inclusive => quote! { value >= #lo_lit },
                    BoundEdge::Exclusive => quote! { value > #lo_lit },
                });
            }
            if let Some((hi, edge)) = hi_opt {
                let hi_lit = ProcLiteral::f64_unsuffixed(hi);
                checks.push(match edge {
                    BoundEdge::Inclusive => quote! { value <= #hi_lit },
                    BoundEdge::Exclusive => quote! { value < #hi_lit },
                });
            }
        }
    }

    let inner_ty = quote! { f64 };
    let cond = quote! { #(#checks)&&* };
    let summary = summary_parts.join(" & ");
    let spec = NewtypeRenderSpec {
        def,
        type_name,
        inner_str: "f64",
        inner_ty: &inner_ty,
        vis,
        docs_lines,
        summary: &summary,
        cond: &cond,
        cross_module_default,
        config,
    };
    let decls = render_copy_scalar_newtype(&spec, ScalarOrd::Float, imports)?;

    Ok(Some(ValidatedNewtype {
        declarations: decls,
        meta: NewtypeMeta {
            copy: NewtypeCopy::Copy,
            invariant: NewtypeInvariant::FloatRange {
                min: min_bound,
                max: max_bound,
            },
        },
        unmapped_rules: Vec::new(),
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "string newtype codegen passes definition metadata, visibility, cross-module flag, and imports"
)]
fn emit_string_newtype(
    def: &Definition,
    rules: &StringRules,
    type_name: &str,
    vis: &TokenStream,
    docs_lines: &[String],
    cross_module_default: CrossModuleDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<ValidatedNewtype>, EmitError> {
    let mut unmapped = Vec::new();
    for pat in &rules.patterns {
        unmapped.push(ConstraintRule::RawExpr {
            expr: format!(r#"=~"{pat}" (regex requires validation = "garde")"#),
        });
    }
    for neg in &rules.negated_patterns {
        unmapped.push(ConstraintRule::RawExpr {
            expr: format!(r#"!~"{neg}" (regex requires validation = "garde")"#),
        });
    }

    let min_chars = match (rules.min_chars, rules.non_empty) {
        (Some(n), true) => Some(n.max(1)),
        (Some(n), false) => Some(n),
        (None, true) => Some(1),
        (None, false) => None,
    };
    let max_chars = rules.max_chars;
    if min_chars.is_none() && max_chars.is_none() {
        return Ok(None);
    }

    let mut checks = Vec::new();
    let mut summary_parts = Vec::new();
    match (min_chars, max_chars) {
        (Some(lo), Some(hi)) => {
            let lo_lit = ProcLiteral::usize_unsuffixed(lo);
            let hi_lit = ProcLiteral::usize_unsuffixed(hi);
            checks.push(quote! { (#lo_lit..=#hi_lit).contains(&len) });
        }
        (Some(lo), None) => {
            let lo_lit = ProcLiteral::usize_unsuffixed(lo);
            checks.push(quote! { len >= #lo_lit });
        }
        (None, Some(hi)) => {
            let hi_lit = ProcLiteral::usize_unsuffixed(hi);
            checks.push(quote! { len <= #hi_lit });
        }
        (None, None) => {}
    }
    if let Some(lo) = min_chars {
        summary_parts.push(if lo == 1 && rules.min_chars.is_none() {
            String::from(r#"!="""#)
        } else {
            format!("strings.MinRunes({lo})")
        });
    }
    if let Some(hi) = max_chars {
        summary_parts.push(format!("strings.MaxRunes({hi})"));
    }

    let inner_ty = string_type_tokens(config.string_repr, imports);
    let inner_str = match config.string_repr {
        StringRepr::OwnedString => "String",
        StringRepr::BoxStr => "Box<str>",
        StringRepr::ArcStr => "Arc<str>",
    };
    let summary = summary_parts.join(" & ");
    let cond = quote! { #(#checks)&&* };
    let spec = NewtypeRenderSpec {
        def,
        type_name,
        inner_str,
        inner_ty: &inner_ty,
        vis,
        docs_lines,
        summary: &summary,
        cond: &cond,
        cross_module_default,
        config,
    };
    let decls = render_string_newtype(&spec, imports)?;

    Ok(Some(ValidatedNewtype {
        declarations: decls,
        meta: NewtypeMeta {
            copy: NewtypeCopy::Owned,
            invariant: NewtypeInvariant::StringLen {
                min_chars,
                max_chars,
            },
        },
        unmapped_rules: unmapped,
    }))
}

/// Emits a checked list newtype around `elem_ty`.
#[expect(
    clippy::too_many_arguments,
    reason = "list newtype codegen requires resolved element type tokens, rules, and imports"
)]
pub(crate) fn emit_validated_list_newtype(
    def: &Definition,
    rules: &ListRules,
    elem_ty: &TokenStream,
    elem_caps: TraitCaps,
    type_name: &str,
    vis: &TokenStream,
    docs_lines: &[String],
    cross_module_default: CrossModuleDefault,
    config: &Config,
    imports: &mut BTreeSet<UsedImport>,
) -> Result<Option<ValidatedNewtype>, EmitError> {
    let mut unmapped = Vec::new();
    let mut checks = Vec::new();
    let mut summary_parts = Vec::new();
    match (rules.min_len, rules.max_len) {
        (Some(lo), Some(hi)) => {
            let lo_lit = ProcLiteral::usize_unsuffixed(lo);
            let hi_lit = ProcLiteral::usize_unsuffixed(hi);
            checks.push(quote! { (#lo_lit..=#hi_lit).contains(&value.len()) });
        }
        (Some(1), None) => checks.push(quote! { !value.is_empty() }),
        (Some(lo), None) => {
            let lo_lit = ProcLiteral::usize_unsuffixed(lo);
            checks.push(quote! { value.len() >= #lo_lit });
        }
        (None, Some(hi)) => {
            let hi_lit = ProcLiteral::usize_unsuffixed(hi);
            checks.push(quote! { value.len() <= #hi_lit });
        }
        (None, None) => {}
    }
    if let Some(lo) = rules.min_len {
        summary_parts.push(format!("list.MinItems({lo})"));
    }
    if let Some(hi) = rules.max_len {
        summary_parts.push(format!("list.MaxItems({hi})"));
    }
    if rules.unique {
        if elem_caps.eq {
            checks.push(quote! {
                value.iter().enumerate().all(|(idx, item)| {
                    value.get(..idx).is_some_and(|prefix| !prefix.contains(item))
                })
            });
            summary_parts.push(String::from("list.UniqueItems()"));
        } else {
            unmapped.push(ConstraintRule::RawExpr {
                expr: String::from("list.UniqueItems()"),
            });
        }
    }
    if checks.is_empty() {
        return Ok(None);
    }

    let inner_ty = match config.list_repr {
        ListRepr::Vec => quote! { Vec<#elem_ty> },
        ListRepr::BoxSlice => quote! { Box<[#elem_ty]> },
    };
    let inner_str = inner_ty.to_string().replace(' ', "");
    let summary = summary_parts.join(" & ");
    let cond = quote! { #(#checks)&&* };
    let spec = NewtypeRenderSpec {
        def,
        type_name,
        inner_str: &inner_str,
        inner_ty: &inner_ty,
        vis,
        docs_lines,
        summary: &summary,
        cond: &cond,
        cross_module_default,
        config,
    };
    let decls = render_list_newtype(&spec, elem_ty, elem_caps, imports)?;

    Ok(Some(ValidatedNewtype {
        declarations: decls,
        meta: NewtypeMeta {
            copy: NewtypeCopy::Owned,
            invariant: NewtypeInvariant::ListLen,
        },
        unmapped_rules: unmapped,
    }))
}

pub(super) const fn effective_min(bound: IntBound) -> Option<i128> {
    match bound.edge {
        BoundEdge::Inclusive => Some(bound.limit),
        BoundEdge::Exclusive => bound.limit.checked_add(1),
    }
}

pub(super) const fn effective_max(bound: IntBound) -> Option<i128> {
    match bound.edge {
        BoundEdge::Inclusive => Some(bound.limit),
        BoundEdge::Exclusive => bound.limit.checked_sub(1),
    }
}

pub(super) fn int_type_limits(ty_name: &str) -> (i128, i128) {
    match ty_name {
        "u8" => (0, i128::from(u8::MAX)),
        "u16" => (0, i128::from(u16::MAX)),
        "u32" => (0, i128::from(u32::MAX)),
        "u64" => (0, i128::from(u64::MAX)),
        "u128" => (0, i128::MAX),
        "i8" => (i128::from(i8::MIN), i128::from(i8::MAX)),
        "i16" => (i128::from(i16::MIN), i128::from(i16::MAX)),
        "i32" => (i128::from(i32::MIN), i128::from(i32::MAX)),
        "i64" => (i128::from(i64::MIN), i128::from(i64::MAX)),
        _ => (i128::MIN, i128::MAX),
    }
}

fn int_literal_tokens(value: i128) -> Result<TokenStream, EmitError> {
    if value >= 0 {
        let lit = ProcLiteral::u128_unsuffixed(value.unsigned_abs());
        Ok(quote! { #lit })
    } else {
        let expr: syn::Expr = syn::parse_str(&value.to_string())
            .map_err(|source| EmitError::InvalidSyntax { source })?;
        Ok(quote! { #expr })
    }
}

fn parse_finite_f64(def: &Definition, decimal: &str) -> Result<f64, EmitError> {
    decimal
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| {
            EmitError::unsupported_literal(
                def,
                format!("float bound `{decimal}` is not a finite `f64`"),
            )
        })
}

fn check_float_bounds(
    value: f64,
    min: Option<(f64, BoundEdge)>,
    max: Option<(f64, BoundEdge)>,
) -> bool {
    let min_ok = min.is_none_or(|(lo, edge)| match edge {
        BoundEdge::Inclusive => value >= lo,
        BoundEdge::Exclusive => value > lo,
    });
    let max_ok = max.is_none_or(|(hi, edge)| match edge {
        BoundEdge::Inclusive => value <= hi,
        BoundEdge::Exclusive => value < hi,
    });
    min_ok && max_ok
}
