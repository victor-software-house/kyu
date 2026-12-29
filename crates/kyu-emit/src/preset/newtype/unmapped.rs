//! Unmapped rules for newtype checks.

use std::collections::BTreeSet;

use kyu_config::Config;
use kyu_ir::{
    BoundEdge, ConstraintRule, Definition, DisjunctionForm, ListRules, Literal, NumericBounds,
    Scalar, Schema, SchemaId, Shape, StringRules,
};

use super::{effective_max, effective_min, int_type_limits};
use crate::{
    preset::effective_float_bounds,
    rust_syntax::{TraitCaps, choose_int_name},
};

/// Lists `CUE` rules on `shape` and child values that newtype checks cannot
/// enforce.
#[must_use]
pub(crate) fn collect_unmapped_rules(
    schema: &Schema,
    config: &Config,
    shape: &Shape,
    elem_caps: TraitCaps,
) -> Vec<ConstraintRule> {
    let mut unmapped = Vec::new();
    let mut visited = BTreeSet::new();
    match shape {
        Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: Some(rules),
        } => {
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
        }
        Shape::List(list) => {
            if list.rules.unique && !elem_caps.eq {
                unmapped.push(ConstraintRule::RawExpr {
                    expr: String::from("list.UniqueItems()"),
                });
            }
            collect_inline_child_rules(
                schema,
                config,
                &list.element,
                "list element",
                &mut visited,
                &mut unmapped,
            );
        }
        Shape::Map(map) => {
            collect_inline_child_rules(
                schema,
                config,
                &map.entry_schema,
                "map value",
                &mut visited,
                &mut unmapped,
            );
        }
        Shape::Tuple(tuple) => {
            for (idx, elem_id) in tuple.elements.iter().enumerate() {
                let ctx = format!("tuple[{idx}]");
                let mut elem_visited = visited.clone();
                collect_inline_child_rules(
                    schema,
                    config,
                    elem_id,
                    &ctx,
                    &mut elem_visited,
                    &mut unmapped,
                );
            }
            if let Some(tail_id) = &tuple.tail {
                let mut tail_visited = visited.clone();
                collect_inline_child_rules(
                    schema,
                    config,
                    tail_id,
                    "tuple[..]",
                    &mut tail_visited,
                    &mut unmapped,
                );
            }
        }
        Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: None,
        }
        | Shape::Literal { literal: _ }
        | Shape::Struct(_)
        | Shape::Disjunction(_)
        | Shape::Alias {
            target: _,
            newtype: _,
        }
        | Shape::Ref { target: _ }
        | Shape::Any
        | Shape::Constrained { inner: _, rules: _ } => {}
    }
    unmapped
}

/// Lists inline rules under `target_id` that newtype checks cannot enforce.
#[must_use]
pub(crate) fn collect_inline_unmapped_rules(
    schema: &Schema,
    config: &Config,
    target_id: &SchemaId,
    context: &str,
) -> Vec<ConstraintRule> {
    let mut unmapped = Vec::new();
    let mut visited = BTreeSet::new();
    collect_inline_child_rules(
        schema,
        config,
        target_id,
        context,
        &mut visited,
        &mut unmapped,
    );
    unmapped
}

fn collect_inline_child_rules(
    schema: &Schema,
    config: &Config,
    target_id: &SchemaId,
    context: &str,
    visited: &mut BTreeSet<SchemaId>,
    out: &mut Vec<ConstraintRule>,
) {
    if schema.roots.contains(target_id) || !visited.insert(target_id.clone()) {
        return;
    }
    let Some(def) = schema.definition(target_id) else {
        return;
    };
    match &def.shape {
        Shape::Primitive {
            scalar,
            numeric_bounds,
            string_rules,
        } => {
            if let Some(bounds) = numeric_bounds {
                push_unenforced_numeric_rules(def, *scalar, bounds, config, context, out);
            }
            if let Some(rules) = string_rules {
                push_unenforced_string_rules(rules, context, out);
            }
        }
        Shape::List(list) => {
            push_unenforced_list_rules(&list.rules, context, out);
            let nested = format!("{context} element");
            collect_inline_child_rules(schema, config, &list.element, &nested, visited, out);
        }
        Shape::Map(map) => {
            let nested = format!("{context} value");
            collect_inline_child_rules(schema, config, &map.entry_schema, &nested, visited, out);
        }
        Shape::Tuple(tuple) => {
            for (idx, elem_id) in tuple.elements.iter().enumerate() {
                let nested = format!("{context}[{idx}]");
                let mut elem_visited = visited.clone();
                collect_inline_child_rules(
                    schema,
                    config,
                    elem_id,
                    &nested,
                    &mut elem_visited,
                    out,
                );
            }
            if let Some(tail_id) = &tuple.tail {
                let nested = format!("{context}[..]");
                let mut tail_visited = visited.clone();
                collect_inline_child_rules(
                    schema,
                    config,
                    tail_id,
                    &nested,
                    &mut tail_visited,
                    out,
                );
            }
        }
        Shape::Ref { target }
        | Shape::Alias {
            target,
            newtype: false,
        }
        | Shape::Constrained {
            inner: target,
            rules: _,
        } => {
            collect_inline_child_rules(schema, config, target, context, visited, out);
        }
        Shape::Disjunction(disj) if matches!(disj.form, DisjunctionForm::Nullable) => {
            if let Some(branch) = disj
                .branches
                .iter()
                .find(|b| !matches!(b.literal, Some(Literal::Null)))
            {
                collect_inline_child_rules(
                    schema,
                    config,
                    &branch.schema_id,
                    context,
                    visited,
                    out,
                );
            }
        }
        Shape::Struct(_)
        | Shape::Disjunction(_)
        | Shape::Alias {
            target: _,
            newtype: true,
        }
        | Shape::Literal { literal: _ }
        | Shape::Any => {}
    }
}

fn push_unenforced_numeric_rules(
    def: &Definition,
    scalar: Scalar,
    bounds: &NumericBounds,
    config: &Config,
    context: &str,
    out: &mut Vec<ConstraintRule>,
) {
    if matches!(scalar, Scalar::Int | Scalar::Uint) {
        let ty_name = choose_int_name(scalar, Some(bounds), config.int_default);
        let (ty_min, ty_max) = int_type_limits(ty_name);
        let lo = bounds.int_min.and_then(effective_min);
        let hi = bounds.int_max.and_then(effective_max);
        let mut parts = Vec::new();
        if let Some(min_v) = lo.filter(|v| *v > ty_min) {
            parts.push(format!(">={min_v}"));
        }
        if let Some(max_v) = hi.filter(|v| *v < ty_max) {
            parts.push(format!("<={max_v}"));
        }
        if !parts.is_empty() {
            out.push(ConstraintRule::RawExpr {
                expr: format!("{context}: {}", parts.join(" & ")),
            });
        }
    } else if let Ok((float_min, float_max)) = effective_float_bounds(def, bounds) {
        let mut parts = Vec::new();
        if let Some(bound) = float_min {
            match bound.edge {
                BoundEdge::Inclusive => parts.push(format!(">={}", bound.display)),
                BoundEdge::Exclusive => parts.push(format!(">{}", bound.display)),
            }
        }
        if let Some(bound) = float_max {
            match bound.edge {
                BoundEdge::Inclusive => parts.push(format!("<={}", bound.display)),
                BoundEdge::Exclusive => parts.push(format!("<{}", bound.display)),
            }
        }
        if !parts.is_empty() {
            out.push(ConstraintRule::RawExpr {
                expr: format!("{context}: {}", parts.join(" & ")),
            });
        }
    }
}

fn push_unenforced_string_rules(rules: &StringRules, context: &str, out: &mut Vec<ConstraintRule>) {
    let min_chars = match (rules.min_chars, rules.non_empty) {
        (Some(n), true) => Some(n.max(1)),
        (Some(n), false) => Some(n),
        (None, true) => Some(1),
        (None, false) => None,
    };
    if let Some(lo) = min_chars {
        let expr = if lo == 1 && rules.min_chars.is_none() {
            format!(r#"{context}: !="""#)
        } else {
            format!("{context}: strings.MinRunes({lo})")
        };
        out.push(ConstraintRule::RawExpr { expr });
    }
    if let Some(hi) = rules.max_chars {
        out.push(ConstraintRule::RawExpr {
            expr: format!("{context}: strings.MaxRunes({hi})"),
        });
    }
    for pat in &rules.patterns {
        out.push(ConstraintRule::RawExpr {
            expr: format!(r#"{context}: =~"{pat}" (regex requires validation = "garde")"#),
        });
    }
    for neg in &rules.negated_patterns {
        out.push(ConstraintRule::RawExpr {
            expr: format!(r#"{context}: !~"{neg}" (regex requires validation = "garde")"#),
        });
    }
}

fn push_unenforced_list_rules(rules: &ListRules, context: &str, out: &mut Vec<ConstraintRule>) {
    if let Some(lo) = rules.min_len {
        out.push(ConstraintRule::RawExpr {
            expr: format!("{context}: list.MinItems({lo})"),
        });
    }
    if let Some(hi) = rules.max_len {
        out.push(ConstraintRule::RawExpr {
            expr: format!("{context}: list.MaxItems({hi})"),
        });
    }
    if rules.unique {
        out.push(ConstraintRule::RawExpr {
            expr: format!("{context}: list.UniqueItems()"),
        });
    }
}
