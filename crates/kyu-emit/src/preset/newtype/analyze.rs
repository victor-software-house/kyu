//! Root newtype analysis and cross-module default lookup.

use std::collections::{BTreeMap, BTreeSet};

use kyu_config::{AttrScope, Config, parse_rust_attributes};
use kyu_ir::{Definition, Literal, Scalar, Schema, SchemaId, Shape};

use super::{
    NewtypeCopy, NewtypeInvariant, NewtypeMeta, effective_max, effective_min, int_type_limits,
};
use crate::{
    fields::resolve_default_target,
    preset::effective_float_bounds,
    rust_syntax::{TraitCaps, choose_int_name},
};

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
            let mut visited = BTreeSet::new();
            collect_cross_defaults_in_module(
                schema,
                parent_id,
                parent_owner,
                &roots,
                root_owners,
                &mut visited,
                &mut cross_defaults,
            );
        }
    }
    (roots, cross_defaults)
}

fn collect_cross_defaults_in_module(
    schema: &Schema,
    def_id: &SchemaId,
    parent_owner: &str,
    roots: &BTreeMap<SchemaId, NewtypeMeta>,
    root_owners: &BTreeMap<SchemaId, String>,
    visited: &mut BTreeSet<SchemaId>,
    out: &mut BTreeSet<SchemaId>,
) {
    if !visited.insert(def_id.clone()) {
        return;
    }
    let Some(def) = schema.definition(def_id).filter(|def| {
        !parse_rust_attributes(AttrScope::Definition, &def.attributes).is_ok_and(|attr| attr.skip)
    }) else {
        return;
    };

    let children: Vec<SchemaId> = match &def.shape {
        Shape::Struct(st) => {
            for field in &st.fields {
                let overridden = parse_rust_attributes(AttrScope::Field, &field.attributes)
                    .is_ok_and(|attr| {
                        attr.skip || attr.default_override.is_some() || attr.type_override.is_some()
                    });
                if !field.optional
                    && !overridden
                    && field
                        .default_literal
                        .as_ref()
                        .is_some_and(|lit| !matches!(lit, Literal::Null))
                {
                    let resolved_id = resolve_default_target(schema, &field.schema_id)
                        .0
                        .filter(|target_def| roots.contains_key(&target_def.id))
                        .map_or(&field.schema_id, |target_def| &target_def.id);
                    if roots.contains_key(resolved_id)
                        && root_owners
                            .get(resolved_id)
                            .is_some_and(|target_owner| target_owner != parent_owner)
                    {
                        out.insert(resolved_id.clone());
                    }
                }
            }
            st.fields
                .iter()
                .map(|f| f.schema_id.clone())
                .chain(st.patterns.iter().map(|p| p.entry_schema.clone()))
                .collect()
        }
        Shape::Disjunction(disj) => disj.branches.iter().map(|b| b.schema_id.clone()).collect(),
        Shape::List(list) => vec![list.element.clone()],
        Shape::Map(map) => vec![map.entry_schema.clone()],
        Shape::Tuple(tuple) => tuple
            .elements
            .iter()
            .cloned()
            .chain(tuple.tail.iter().cloned())
            .collect(),
        Shape::Alias { target, newtype: _ }
        | Shape::Ref { target }
        | Shape::Constrained {
            inner: target,
            rules: _,
        } => vec![target.clone()],
        Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: _,
        }
        | Shape::Literal { literal: _ }
        | Shape::Any => Vec::new(),
    };

    for child_id in children {
        // Stay within `parent_owner`'s module: other roots are walked in their
        // own owner pass.
        if root_owners.contains_key(&child_id) {
            continue;
        }
        collect_cross_defaults_in_module(
            schema,
            &child_id,
            parent_owner,
            roots,
            root_owners,
            visited,
            out,
        );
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
                let (min_lim, max_lim) = effective_float_bounds(def, bounds).ok()?;
                let min = min_lim.map(|l| (l.limit, l.edge));
                let max = max_lim.map(|l| (l.limit, l.edge));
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
