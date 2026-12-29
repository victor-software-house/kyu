//! `garde` validation attribute emission (`#[derive(garde::Validate)]` and
//! `#[garde(...)]`).

use std::collections::BTreeSet;

use kyu_config::{Config, RustAttr};
use kyu_ir::{
    BoundEdge, ConstraintRule, Definition, DisjunctionForm, IntBound, ListRules, NumericBounds,
    Scalar, Schema, SchemaId, Shape, StringRules, StructField,
};
use proc_macro2::{Literal as ProcLiteral, TokenStream};
use quote::quote;

use crate::{EmitError, fields::resolve_default_target, rust_syntax::choose_int_name};

/// Returns `true` when `def` derives `garde::Validate`.
#[must_use]
pub(crate) fn def_derives_garde(def: &Definition) -> bool {
    match &def.shape {
        Shape::Struct(_) => true,
        Shape::Disjunction(disj) => matches!(
            disj.form,
            DisjunctionForm::TaggedStruct | DisjunctionForm::Untagged | DisjunctionForm::Mixed
        ),
        Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: _,
        }
        | Shape::Literal { literal: _ }
        | Shape::List(_)
        | Shape::Tuple(_)
        | Shape::Map(_)
        | Shape::Alias {
            target: _,
            newtype: _,
        }
        | Shape::Ref { target: _ }
        | Shape::Any
        | Shape::Constrained { inner: _, rules: _ } => false,
    }
}

/// Builds the `#[garde(...)]` attribute for a struct or variant field and
/// collects any unmapped rules (such as exclusive float bounds or negated
/// patterns).
pub(crate) fn field_garde_attr(
    schema: &Schema,
    config: &Config,
    field: &StructField,
    field_attr: &RustAttr,
    unmapped_rules: &mut Vec<ConstraintRule>,
) -> Result<TokenStream, EmitError> {
    if field_attr.type_override.is_some() {
        return Ok(quote! { #[garde(skip)] });
    }
    target_garde_attr(schema, config, &field.schema_id, unmapped_rules)
}

/// Builds the `#[garde(...)]` attribute for a flattened open/pattern map field.
#[must_use]
pub(crate) fn extra_field_garde_attr(
    schema: &Schema,
    entry_schema: Option<&SchemaId>,
) -> TokenStream {
    if entry_schema.is_some_and(|id| target_needs_dive(schema, id)) {
        quote! { #[garde(dive)] }
    } else {
        quote! { #[garde(skip)] }
    }
}

/// Builds `#[garde(...)]` for an enum variant or field targeting `schema_id`.
pub(crate) fn target_garde_attr(
    schema: &Schema,
    config: &Config,
    schema_id: &SchemaId,
    unmapped_rules: &mut Vec<ConstraintRule>,
) -> Result<TokenStream, EmitError> {
    let def = match resolve_default_target(schema, schema_id) {
        (_, Some(_)) => return Ok(quote! { #[garde(dive)] }),
        (Some(def), None) => def,
        (None, None) => return Ok(quote! { #[garde(skip)] }),
    };

    let mut rules = Vec::new();
    match &def.shape {
        Shape::Primitive {
            scalar,
            numeric_bounds,
            string_rules,
        } => {
            if let Some(bounds) = numeric_bounds {
                push_numeric_rules(def, *scalar, bounds, config, &mut rules, unmapped_rules)?;
            }
            if let Some(str_rules) = string_rules {
                push_string_rules(str_rules, &mut rules, unmapped_rules);
            }
        }
        Shape::List(list) => {
            push_list_rules(&list.rules, &mut rules, unmapped_rules);
            if target_needs_dive(schema, &list.element) {
                rules.push(quote! { dive });
            }
        }
        Shape::Map(map) => {
            if target_needs_dive(schema, &map.entry_schema) {
                rules.push(quote! { dive });
            }
        }
        Shape::Struct(_) => rules.push(quote! { dive }),
        Shape::Disjunction(disj) => match disj.form {
            DisjunctionForm::TaggedStruct | DisjunctionForm::Untagged | DisjunctionForm::Mixed => {
                rules.push(quote! { dive });
            }
            DisjunctionForm::Nullable => {
                let inner_dive = disj
                    .branches
                    .iter()
                    .find(|b| !matches!(b.literal, Some(kyu_ir::Literal::Null)))
                    .is_some_and(|b| target_needs_dive(schema, &b.schema_id));
                if inner_dive {
                    rules.push(quote! { dive });
                }
            }
            DisjunctionForm::StringEnum | DisjunctionForm::LiteralEnum => {}
        },
        Shape::Literal { literal: _ }
        | Shape::Tuple(_)
        | Shape::Alias {
            target: _,
            newtype: _,
        }
        | Shape::Ref { target: _ }
        | Shape::Any
        | Shape::Constrained { inner: _, rules: _ } => {}
    }

    if rules.is_empty() {
        Ok(quote! { #[garde(skip)] })
    } else {
        Ok(quote! { #[garde(#(#rules),*)] })
    }
}

/// Returns `true` when `schema_id` resolves to a type that derives
/// `garde::Validate`.
#[must_use]
pub(crate) fn target_needs_dive(schema: &Schema, start: &SchemaId) -> bool {
    let mut visited = BTreeSet::new();
    let mut current = start;
    while visited.insert(current.clone()) {
        let Some(def) = schema.definition(current) else {
            return false;
        };
        match &def.shape {
            Shape::Ref { target }
            | Shape::Alias {
                target,
                newtype: false,
            }
            | Shape::Constrained {
                inner: target,
                rules: _,
            } => current = target,
            Shape::Alias {
                target: _,
                newtype: true,
            } => return true,
            Shape::List(list) => current = &list.element,
            Shape::Map(map) => current = &map.entry_schema,
            Shape::Disjunction(disj) if matches!(disj.form, DisjunctionForm::Nullable) => {
                let Some(branch) = disj
                    .branches
                    .iter()
                    .find(|b| !matches!(b.literal, Some(kyu_ir::Literal::Null)))
                else {
                    return false;
                };
                current = &branch.schema_id;
            }
            Shape::Struct(_)
            | Shape::Disjunction(_)
            | Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            }
            | Shape::Literal { literal: _ }
            | Shape::Tuple(_)
            | Shape::Any => return def_derives_garde(def),
        }
    }
    false
}

fn push_numeric_rules(
    def: &Definition,
    scalar: Scalar,
    bounds: &NumericBounds,
    config: &Config,
    out: &mut Vec<TokenStream>,
    unmapped: &mut Vec<ConstraintRule>,
) -> Result<(), EmitError> {
    let is_int = matches!(scalar, Scalar::Int | Scalar::Uint);
    if is_int {
        let ty_name = choose_int_name(scalar, Some(bounds), config.int_default);
        let lo = bounds.int_min.and_then(effective_min);
        let hi = bounds.int_max.and_then(effective_max);
        let mut range_parts = Vec::new();
        if let Some(min_v) = lo {
            let expr = typed_int_expr(min_v, ty_name)?;
            range_parts.push(quote! { min = #expr });
        }
        if let Some(max_v) = hi {
            let expr = typed_int_expr(max_v, ty_name)?;
            range_parts.push(quote! { max = #expr });
        }
        if !range_parts.is_empty() {
            out.push(quote! { range(#(#range_parts),*) });
        }
        return Ok(());
    }

    let mut range_parts = Vec::new();
    if let Some(ref bound) = bounds.float_min {
        match bound.edge {
            BoundEdge::Inclusive => {
                let lit = parse_finite_f64_lit(def, &bound.limit)?;
                range_parts.push(quote! { min = #lit });
            }
            BoundEdge::Exclusive => unmapped.push(ConstraintRule::RawExpr {
                expr: format!(">{}", bound.limit),
            }),
        }
    }
    if let Some(ref bound) = bounds.float_max {
        match bound.edge {
            BoundEdge::Inclusive => {
                let lit = parse_finite_f64_lit(def, &bound.limit)?;
                range_parts.push(quote! { max = #lit });
            }
            BoundEdge::Exclusive => unmapped.push(ConstraintRule::RawExpr {
                expr: format!("<{}", bound.limit),
            }),
        }
    }
    if !range_parts.is_empty() {
        out.push(quote! { range(#(#range_parts),*) });
    }
    Ok(())
}

fn push_string_rules(
    rules: &StringRules,
    out: &mut Vec<TokenStream>,
    unmapped: &mut Vec<ConstraintRule>,
) {
    let min = match (rules.min_chars, rules.non_empty) {
        (Some(n), true) => Some(n.max(1)),
        (Some(n), false) => Some(n),
        (None, true) => Some(1),
        (None, false) => None,
    };
    let mut len_parts = Vec::new();
    if let Some(min_v) = min {
        let lit = ProcLiteral::usize_unsuffixed(min_v);
        len_parts.push(quote! { min = #lit });
    }
    if let Some(max_v) = rules.max_chars {
        let lit = ProcLiteral::usize_unsuffixed(max_v);
        len_parts.push(quote! { max = #lit });
    }
    if !len_parts.is_empty() {
        out.push(quote! { length(chars, #(#len_parts),*) });
    }
    for pat in &rules.patterns {
        out.push(quote! { pattern(#pat) });
    }
    for neg in &rules.negated_patterns {
        unmapped.push(ConstraintRule::RawExpr {
            expr: format!(r#"!~"{neg}""#),
        });
    }
}

fn push_list_rules(
    rules: &ListRules,
    out: &mut Vec<TokenStream>,
    unmapped: &mut Vec<ConstraintRule>,
) {
    let mut len_parts = Vec::new();
    if let Some(min_v) = rules.min_len {
        let lit = ProcLiteral::usize_unsuffixed(min_v);
        len_parts.push(quote! { min = #lit });
    }
    if let Some(max_v) = rules.max_len {
        let lit = ProcLiteral::usize_unsuffixed(max_v);
        len_parts.push(quote! { max = #lit });
    }
    if !len_parts.is_empty() {
        out.push(quote! { length(#(#len_parts),*) });
    }
    if rules.unique {
        unmapped.push(ConstraintRule::RawExpr {
            expr: String::from("list.UniqueItems()"),
        });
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

fn typed_int_expr(value: i128, ty_name: &str) -> Result<TokenStream, EmitError> {
    let raw = format!("{value}_{ty_name}");
    let expr: syn::Expr =
        syn::parse_str(&raw).map_err(|source| EmitError::InvalidSyntax { source })?;
    Ok(quote! { #expr })
}

fn parse_finite_f64_lit(def: &Definition, decimal: &str) -> Result<TokenStream, EmitError> {
    let val = decimal
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| {
            EmitError::unsupported_literal(
                def,
                format!("float bound `{decimal}` is not a finite `f64`"),
            )
        })?;
    let lit = ProcLiteral::f64_unsuffixed(val);
    Ok(quote! { #lit })
}
