//! Root newtype analysis and cross-module default lookup.

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{AttrScope, Config, parse_rust_attributes};
use kyu_ir::{Definition, Scalar, Schema, SchemaId, Shape};

use super::{
    NewtypeCopy, NewtypeInvariant, NewtypeMeta, effective_max, effective_min, int_type_limits,
};
use crate::rust_syntax::{TraitCaps, choose_int_name};

/// Finds root newtypes across modules and marks ones used in sibling defaults.
pub(crate) fn analyze_schema_newtypes(
    schema: &Schema,
    config: &Config,
    trait_caps: &BTreeMap<SchemaId, TraitCaps>,
    root_owners: &BTreeMap<SchemaId, String>,
) -> (BTreeMap<SchemaId, NewtypeMeta>, BTreeSet<SchemaId>) {
    let mut roots = BTreeMap::new();
    for root_id in &schema.roots {
        let Some(def) = schema.definition(root_id) else {
            continue;
        };
        let skipped = parse_rust_attributes(AttrScope::Definition, &def.attributes)
            .is_ok_and(|attr| attr.skip);
        if skipped {
            continue;
        }
        if let Some(meta) = classify_validated_shape(def, config, trait_caps) {
            roots.insert(root_id.clone(), meta);
        }
    }

    let mut cross_defaults = BTreeSet::new();
    if config.emit_defaults {
        for (parent_id, parent_owner) in root_owners {
            let Some(def) = schema.definition(parent_id) else {
                continue;
            };
            collect_cross_defaults(def, parent_owner, &roots, root_owners, &mut cross_defaults);
        }
    }
    (roots, cross_defaults)
}

fn collect_cross_defaults(
    def: &Definition,
    parent_owner: &str,
    roots: &BTreeMap<SchemaId, NewtypeMeta>,
    root_owners: &BTreeMap<SchemaId, String>,
    out: &mut BTreeSet<SchemaId>,
) {
    let Shape::Struct(ref st) = def.shape else {
        return;
    };
    for field in &st.fields {
        if !field.optional
            && field.default_literal.is_some()
            && roots.contains_key(&field.schema_id)
            && root_owners
                .get(&field.schema_id)
                .is_some_and(|target_owner| target_owner != parent_owner)
        {
            out.insert(field.schema_id.clone());
        }
    }
}

fn classify_validated_shape(
    def: &Definition,
    config: &Config,
    trait_caps: &BTreeMap<SchemaId, TraitCaps>,
) -> Option<NewtypeMeta> {
    match &def.shape {
        Shape::Primitive {
            scalar,
            numeric_bounds: Some(bounds),
            string_rules: _,
        } => {
            if matches!(scalar, Scalar::Int | Scalar::Uint) {
                let ty_name = choose_int_name(*scalar, Some(bounds), config.int_default);
                let (ty_min, ty_max) = int_type_limits(ty_name);
                let lo = bounds.int_min.and_then(effective_min);
                let hi = bounds.int_max.and_then(effective_max);
                let needed = lo.is_some_and(|v| v > ty_min) || hi.is_some_and(|v| v < ty_max);
                needed.then_some(NewtypeMeta {
                    copy: NewtypeCopy::Copy,
                    invariant: NewtypeInvariant::IntRange { min: lo, max: hi },
                })
            } else {
                let min = bounds.float_min.as_ref().and_then(|b| {
                    b.limit
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .map(|v| (v, b.edge))
                });
                let max = bounds.float_max.as_ref().and_then(|b| {
                    b.limit
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .map(|v| (v, b.edge))
                });
                (min.is_some() || max.is_some()).then_some(NewtypeMeta {
                    copy: NewtypeCopy::Copy,
                    invariant: NewtypeInvariant::FloatRange { min, max },
                })
            }
        }
        Shape::Primitive {
            scalar: _,
            numeric_bounds: None,
            string_rules: Some(rules),
        } => {
            let min_chars = match (rules.min_chars, rules.non_empty) {
                (Some(n), true) => Some(n.max(1)),
                (Some(n), false) => Some(n),
                (None, true) => Some(1),
                (None, false) => None,
            };
            (min_chars.is_some() || rules.max_chars.is_some()).then_some(NewtypeMeta {
                copy: NewtypeCopy::Owned,
                invariant: NewtypeInvariant::StringLen {
                    min_chars,
                    max_chars: rules.max_chars,
                },
            })
        }
        Shape::List(list) => {
            let elem_eq = trait_caps.get(&list.element).is_some_and(|caps| caps.eq);
            let has_check = list.rules.min_len.is_some()
                || list.rules.max_len.is_some()
                || (list.rules.unique && elem_eq);
            has_check.then_some(NewtypeMeta {
                copy: NewtypeCopy::Owned,
                invariant: NewtypeInvariant::ListLen,
            })
        }
        Shape::Primitive {
            scalar: _,
            numeric_bounds: None,
            string_rules: None,
        }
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
        | Shape::Constrained { inner: _, rules: _ } => None,
    }
}
