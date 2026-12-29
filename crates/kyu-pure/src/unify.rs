//! Unifies `CUE` shapes (`&`) and classifies disjunctions (`|`).

use core::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use kyu_ir::{
    BoundEdge, Definition, DisjunctionBranch, DisjunctionForm, FloatBound, IntBound, Literal,
    NumericBounds, Scalar, SchemaId, Shape, SourceSpan, StringRules, StructOpenness, StructShape,
};

use crate::PureExtractError;

/// Which side of a numeric range a bound restricts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoundSide {
    Min,
    Max,
}

/// Merges two numeric bound ranges, keeping the tighter limit on each side.
pub(crate) fn merge_numeric_bounds(
    left: Option<NumericBounds>,
    right: Option<NumericBounds>,
) -> Option<NumericBounds> {
    match (left, right) {
        (None, other) | (other, None) => other,
        (Some(a), Some(b)) => Some(NumericBounds {
            int_min: tighten_int_min(a.int_min, b.int_min),
            int_max: tighten_int_max(a.int_max, b.int_max),
            float_min: b.float_min.or(a.float_min),
            float_max: b.float_max.or(a.float_max),
        }),
    }
}

fn tighten_int_min(a: Option<IntBound>, b: Option<IntBound>) -> Option<IntBound> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(x), Some(y)) => Some(match x.limit.cmp(&y.limit) {
            Ordering::Greater => x,
            Ordering::Less => y,
            Ordering::Equal => IntBound {
                limit: x.limit,
                edge: stricter_edge(x.edge, y.edge),
            },
        }),
    }
}

fn tighten_int_max(a: Option<IntBound>, b: Option<IntBound>) -> Option<IntBound> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(x), Some(y)) => Some(match x.limit.cmp(&y.limit) {
            Ordering::Less => x,
            Ordering::Greater => y,
            Ordering::Equal => IntBound {
                limit: x.limit,
                edge: stricter_edge(x.edge, y.edge),
            },
        }),
    }
}

const fn stricter_edge(left: BoundEdge, right: BoundEdge) -> BoundEdge {
    match (left, right) {
        (BoundEdge::Exclusive, _) | (_, BoundEdge::Exclusive) => BoundEdge::Exclusive,
        (BoundEdge::Inclusive, BoundEdge::Inclusive) => BoundEdge::Inclusive,
    }
}

/// Merges two string rule sets into one combined rule set.
pub(crate) fn merge_string_rules(
    left: Option<StringRules>,
    right: Option<StringRules>,
) -> Option<StringRules> {
    match (left, right) {
        (None, other) | (other, None) => other,
        (Some(mut a), Some(b)) => {
            a.min_chars = match (a.min_chars, b.min_chars) {
                (Some(x), Some(y)) => Some(x.max(y)),
                (x, y) => x.or(y),
            };
            a.max_chars = match (a.max_chars, b.max_chars) {
                (Some(x), Some(y)) => Some(x.min(y)),
                (x, y) => x.or(y),
            };
            a.non_empty |= b.non_empty;
            a.patterns.extend(b.patterns);
            a.negated_patterns.extend(b.negated_patterns);
            Some(a)
        }
    }
}

/// Builds a numeric shape with one integer bound.
pub(crate) fn int_bound_shape(limit: i128, edge: BoundEdge, side: BoundSide) -> Shape {
    let bound = IntBound { limit, edge };
    let bounds = match side {
        BoundSide::Min => NumericBounds {
            int_min: Some(bound),
            int_max: None,
            float_min: None,
            float_max: None,
        },
        BoundSide::Max => NumericBounds {
            int_min: None,
            int_max: Some(bound),
            float_min: None,
            float_max: None,
        },
    };
    Shape::Primitive {
        scalar: Scalar::Number,
        numeric_bounds: Some(bounds),
        string_rules: None,
    }
}

/// Builds a numeric shape with one float bound.
pub(crate) fn float_bound_shape(limit: String, edge: BoundEdge, side: BoundSide) -> Shape {
    let bound = FloatBound { limit, edge };
    let bounds = match side {
        BoundSide::Min => NumericBounds {
            int_min: None,
            int_max: None,
            float_min: Some(bound),
            float_max: None,
        },
        BoundSide::Max => NumericBounds {
            int_min: None,
            int_max: None,
            float_min: None,
            float_max: Some(bound),
        },
    };
    Shape::Primitive {
        scalar: Scalar::Float,
        numeric_bounds: Some(bounds),
        string_rules: None,
    }
}

/// Unifies two shapes under `CUE` `&` rules.
pub(crate) fn unify_shapes(
    lhs: Shape,
    rhs: Shape,
    file: &str,
    span: SourceSpan,
) -> Result<Shape, PureExtractError> {
    match (lhs, rhs) {
        (Shape::Any, other) | (other, Shape::Any) => Ok(other),
        (
            Shape::Primitive {
                scalar: s1,
                numeric_bounds: b1,
                string_rules: r1,
            },
            Shape::Primitive {
                scalar: s2,
                numeric_bounds: b2,
                string_rules: r2,
            },
        ) => {
            let scalar =
                unify_scalars(s1, s2).ok_or_else(|| PureExtractError::UnsupportedDynamic {
                    file: file.to_owned(),
                    detail: format!("cannot unify `{s1:?}` with `{s2:?}` in pure mode"),
                    span: Some(span),
                })?;
            Ok(Shape::Primitive {
                scalar,
                numeric_bounds: merge_numeric_bounds(b1, b2),
                string_rules: merge_string_rules(r1, r2),
            })
        }
        (Shape::Struct(a), Shape::Struct(b)) => Ok(Shape::Struct(unify_structs(a, b))),
        (
            Shape::Literal { literal },
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            },
        )
        | (
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            },
            Shape::Literal { literal },
        ) => Ok(Shape::Literal { literal }),
        (
            Shape::Primitive {
                scalar: _,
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
            | Shape::Constrained { inner: _, rules: _ },
            _,
        ) => Err(PureExtractError::UnsupportedDynamic {
            file: file.to_owned(),
            detail: String::from("complex `&` unification requires the `go` backend"),
            span: Some(span),
        }),
    }
}

const fn unify_scalars(a: Scalar, b: Scalar) -> Option<Scalar> {
    match (a, b) {
        (Scalar::Bool, Scalar::Bool) => Some(Scalar::Bool),
        (Scalar::Null, Scalar::Null) => Some(Scalar::Null),
        (Scalar::String, Scalar::String) => Some(Scalar::String),
        (Scalar::Bytes, Scalar::Bytes) => Some(Scalar::Bytes),
        (Scalar::Int, Scalar::Int | Scalar::Number) | (Scalar::Number, Scalar::Int) => {
            Some(Scalar::Int)
        }
        (Scalar::Uint, Scalar::Uint | Scalar::Int | Scalar::Number)
        | (Scalar::Int | Scalar::Number, Scalar::Uint) => Some(Scalar::Uint),
        (Scalar::Float, Scalar::Float | Scalar::Number) | (Scalar::Number, Scalar::Float) => {
            Some(Scalar::Float)
        }
        (Scalar::Number, Scalar::Number) => Some(Scalar::Number),
        (
            Scalar::Bool
            | Scalar::Null
            | Scalar::String
            | Scalar::Bytes
            | Scalar::Int
            | Scalar::Uint
            | Scalar::Float
            | Scalar::Number,
            _,
        ) => None,
    }
}

fn unify_structs(mut left: StructShape, right: StructShape) -> StructShape {
    left.openness = match (left.openness, right.openness) {
        (StructOpenness::Closed, _) | (_, StructOpenness::Closed) => StructOpenness::Closed,
        (StructOpenness::ClosedWithPattern, _) | (_, StructOpenness::ClosedWithPattern) => {
            StructOpenness::ClosedWithPattern
        }
        (StructOpenness::Open, StructOpenness::Open) => StructOpenness::Open,
    };
    for incoming in right.fields {
        if let Some(existing) = left.fields.iter_mut().find(|f| f.name == incoming.name) {
            existing.optional &= incoming.optional;
            existing.required |= incoming.required;
            existing.nullable |= incoming.nullable;
            if incoming.default_literal.is_some() {
                existing.default_literal = incoming.default_literal;
            }
            if existing.docs.is_empty() {
                existing.docs = incoming.docs;
            }
            existing.attributes.extend(incoming.attributes);
            existing.schema_id = incoming.schema_id;
        } else {
            left.fields.push(incoming);
        }
    }
    left.patterns.extend(right.patterns);
    if matches!(left.openness, StructOpenness::Closed) && !left.patterns.is_empty() {
        left.openness = StructOpenness::ClosedWithPattern;
    }
    for emb in right.embeddings {
        if !left.embeddings.contains(&emb) {
            left.embeddings.push(emb);
        }
    }
    left
}

/// Classifies a disjunction form and optional tag field name.
pub(crate) fn classify_disjunction(
    branches: &[DisjunctionBranch],
    defs: &BTreeMap<SchemaId, Definition>,
) -> (DisjunctionForm, Option<String>) {
    let is_nullable = branches.len() == 2 && branches.iter().any(|b| is_null_branch(b, defs));
    let is_string_enum = !branches.is_empty()
        && branches
            .iter()
            .all(|b| matches!(b.literal, Some(Literal::String { text: _ })));
    let is_literal_enum = !branches.is_empty() && branches.iter().all(|b| b.literal.is_some());
    match (is_nullable, is_string_enum, is_literal_enum) {
        (true, _, _) => (DisjunctionForm::Nullable, None),
        (false, true, _) => (DisjunctionForm::StringEnum, None),
        (false, false, true) => (DisjunctionForm::LiteralEnum, None),
        (false, false, false) => classify_non_literal_disjunction(branches, defs),
    }
}

fn classify_non_literal_disjunction(
    branches: &[DisjunctionBranch],
    defs: &BTreeMap<SchemaId, Definition>,
) -> (DisjunctionForm, Option<String>) {
    let structs: Vec<&StructShape> = branches
        .iter()
        .filter_map(|b| match defs.get(&b.schema_id).map(|d| &d.shape) {
            Some(Shape::Struct(st)) => Some(st),
            Some(
                Shape::Primitive {
                    scalar: _,
                    numeric_bounds: _,
                    string_rules: _,
                }
                | Shape::Literal { literal: _ }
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
            )
            | None => None,
        })
        .collect();
    if structs.len() == branches.len() && !structs.is_empty() {
        detect_struct_tag(&structs, defs).map_or((DisjunctionForm::Untagged, None), |tag| {
            (DisjunctionForm::TaggedStruct, Some(tag))
        })
    } else {
        (DisjunctionForm::Mixed, None)
    }
}

fn is_null_branch(branch: &DisjunctionBranch, defs: &BTreeMap<SchemaId, Definition>) -> bool {
    matches!(branch.literal, Some(Literal::Null))
        || matches!(
            defs.get(&branch.schema_id).map(|d| &d.shape),
            Some(
                Shape::Primitive {
                    scalar: Scalar::Null,
                    numeric_bounds: _,
                    string_rules: _,
                } | Shape::Literal {
                    literal: Literal::Null,
                }
            )
        )
}

fn detect_struct_tag(
    structs: &[&StructShape],
    defs: &BTreeMap<SchemaId, Definition>,
) -> Option<String> {
    let first = structs.first()?;
    for field in &first.fields {
        let mut seen = BTreeSet::new();
        let mut all_match = true;
        for st in structs {
            let Some(found) = st.fields.iter().find(|f| f.name == field.name) else {
                all_match = false;
                break;
            };
            let Some(tag_lit) = string_literal_for_schema(&found.schema_id, defs) else {
                all_match = false;
                break;
            };
            if !seen.insert(tag_lit) {
                all_match = false;
                break;
            }
        }
        if all_match && seen.len() == structs.len() {
            return Some(field.name.clone());
        }
    }
    None
}

fn string_literal_for_schema<'a>(
    id: &SchemaId,
    defs: &'a BTreeMap<SchemaId, Definition>,
) -> Option<&'a str> {
    match defs.get(id).map(|d| &d.shape) {
        Some(Shape::Literal {
            literal: Literal::String { text },
        }) => Some(text.as_str()),
        Some(
            Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            }
            | Shape::Literal {
                literal:
                    Literal::Null
                    | Literal::Bool { flag: _ }
                    | Literal::Int { number: _ }
                    | Literal::Uint { number: _ }
                    | Literal::Float { decimal: _ }
                    | Literal::Bytes { bytes: _ },
            }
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
        )
        | None => None,
    }
}
