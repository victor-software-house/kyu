//! Unifies `CUE` shapes (`&`) and classifies disjunctions (`|`).

use core::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use kyu_ir::{
    BoundEdge, Definition, DisjunctionBranch, DisjunctionForm, FloatBound, IntBound, Literal,
    NumericBounds, Scalar, SchemaId, Shape, SourceSpan, StringRules, StructShape,
};

use crate::{
    PureExtractError,
    decimal::{Decimal, cmp_decimal_str},
};

/// Which side of a numeric range a bound restricts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoundSide {
    Min,
    Max,
}

/// Whether a concrete literal fits a target [`Shape`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LiteralFit {
    Fits,
    Mismatch,
    Unknown,
}

/// Whether one side of an intersection permits `null`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Nullability {
    Nullable,
    NonNull,
}

/// Intersects nullability across `&`, treating `_` (`Shape::Any`) as permitting
/// `null`.
pub(crate) const fn intersect_nullable(
    lhs: (&Shape, Nullability),
    rhs: (&Shape, Nullability),
) -> bool {
    if matches!(lhs.0, Shape::Any) {
        matches!(rhs.1, Nullability::Nullable)
    } else if matches!(rhs.0, Shape::Any) {
        matches!(lhs.1, Nullability::Nullable)
    } else {
        matches!(
            (lhs.1, rhs.1),
            (Nullability::Nullable, Nullability::Nullable)
        )
    }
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
            float_min: tighten_float_min(a.float_min, b.float_min),
            float_max: tighten_float_max(a.float_max, b.float_max),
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

fn tighten_float_min(a: Option<FloatBound>, b: Option<FloatBound>) -> Option<FloatBound> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(x), Some(y)) => Some(match cmp_decimal_str(&x.limit, &y.limit) {
            Some(Ordering::Greater) => x,
            Some(Ordering::Less) | None => y,
            Some(Ordering::Equal) => FloatBound {
                limit: x.limit,
                edge: stricter_edge(x.edge, y.edge),
            },
        }),
    }
}

fn tighten_float_max(a: Option<FloatBound>, b: Option<FloatBound>) -> Option<FloatBound> {
    match (a, b) {
        (None, other) | (other, None) => other,
        (Some(x), Some(y)) => Some(match cmp_decimal_str(&x.limit, &y.limit) {
            Some(Ordering::Less) => x,
            Some(Ordering::Greater) | None => y,
            Some(Ordering::Equal) => FloatBound {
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

/// Checks whether a concrete [`Literal`] satisfies a target [`Shape`].
pub(crate) fn check_literal_against_shape(literal: &Literal, shape: &Shape) -> LiteralFit {
    match shape {
        Shape::Any => LiteralFit::Fits,
        Shape::Literal { literal: other } if literal == other => LiteralFit::Fits,
        Shape::Primitive {
            scalar,
            numeric_bounds,
            string_rules,
        } => check_literal_against_primitive(
            literal,
            *scalar,
            numeric_bounds.as_ref(),
            string_rules.as_ref(),
        ),
        Shape::Literal { literal: _ }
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
        | Shape::Constrained { inner: _, rules: _ } => LiteralFit::Mismatch,
    }
}

fn check_literal_against_primitive(
    literal: &Literal,
    scalar: Scalar,
    numeric_bounds: Option<&NumericBounds>,
    string_rules: Option<&StringRules>,
) -> LiteralFit {
    match (literal, scalar) {
        (Literal::Null, Scalar::Null)
        | (Literal::Bool { flag: _ }, Scalar::Bool)
        | (Literal::Bytes { bytes: _ }, Scalar::Bytes) => LiteralFit::Fits,
        (Literal::String { text }, Scalar::String) => check_string_rules(text, string_rules),
        (Literal::Int { number }, Scalar::Int | Scalar::Number) => {
            check_numeric_bounds(&number.to_string(), numeric_bounds)
        }
        (Literal::Int { number }, Scalar::Uint) if *number >= 0 => {
            check_numeric_bounds(&number.to_string(), numeric_bounds)
        }
        (Literal::Uint { number }, Scalar::Uint | Scalar::Int | Scalar::Number) => {
            check_numeric_bounds(&number.to_string(), numeric_bounds)
        }
        (Literal::Float { decimal }, Scalar::Float | Scalar::Number) => {
            check_numeric_bounds(decimal, numeric_bounds)
        }
        (
            Literal::Null
            | Literal::Bool { flag: _ }
            | Literal::Bytes { bytes: _ }
            | Literal::String { text: _ }
            | Literal::Int { number: _ }
            | Literal::Uint { number: _ }
            | Literal::Float { decimal: _ },
            Scalar::Null
            | Scalar::Bool
            | Scalar::Int
            | Scalar::Uint
            | Scalar::Float
            | Scalar::Number
            | Scalar::String
            | Scalar::Bytes,
        ) => LiteralFit::Mismatch,
    }
}

fn check_string_rules(text: &str, rules: Option<&StringRules>) -> LiteralFit {
    rules.map_or(LiteralFit::Fits, |rules| {
        let char_count = text.chars().count();
        let violates_len = (rules.non_empty && text.is_empty())
            || rules.min_chars.is_some_and(|min| char_count < min)
            || rules.max_chars.is_some_and(|max| char_count > max);
        if violates_len {
            LiteralFit::Mismatch
        } else if !rules.patterns.is_empty() || !rules.negated_patterns.is_empty() {
            LiteralFit::Unknown
        } else {
            LiteralFit::Fits
        }
    })
}

fn check_numeric_bounds(value_decimal: &str, bounds: Option<&NumericBounds>) -> LiteralFit {
    bounds.map_or(LiteralFit::Fits, |bounds| {
        Decimal::parse(value_decimal).map_or(LiteralFit::Unknown, |value| {
            let ok = bounds
                .int_min
                .is_none_or(|min| satisfies_min(&value, &min.limit.to_string(), min.edge))
                && bounds
                    .int_max
                    .is_none_or(|max| satisfies_max(&value, &max.limit.to_string(), max.edge))
                && bounds
                    .float_min
                    .as_ref()
                    .is_none_or(|min| satisfies_min(&value, &min.limit, min.edge))
                && bounds
                    .float_max
                    .as_ref()
                    .is_none_or(|max| satisfies_max(&value, &max.limit, max.edge));
            if ok { LiteralFit::Fits } else { LiteralFit::Mismatch }
        })
    })
}

fn satisfies_min(value: &Decimal, limit_raw: &str, edge: BoundEdge) -> bool {
    let Some(limit) = Decimal::parse(limit_raw) else {
        return false;
    };
    match edge {
        BoundEdge::Inclusive => value >= &limit,
        BoundEdge::Exclusive => value > &limit,
    }
}

fn satisfies_max(value: &Decimal, limit_raw: &str, edge: BoundEdge) -> bool {
    let Some(limit) = Decimal::parse(limit_raw) else {
        return false;
    };
    match edge {
        BoundEdge::Inclusive => value <= &limit,
        BoundEdge::Exclusive => value < &limit,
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
        scalar: Scalar::Number,
        numeric_bounds: Some(bounds),
        string_rules: None,
    }
}

/// Unifies two non-struct shapes under `CUE` `&` rules.
pub(crate) fn unify_non_struct_shapes(
    lhs: Shape,
    rhs: Shape,
    file: &str,
    span: SourceSpan,
) -> Result<Shape, PureExtractError> {
    match (lhs, rhs) {
        (Shape::Any, other) | (other, Shape::Any) => Ok(other),
        (Shape::Literal { literal: left }, Shape::Literal { literal: right }) if left == right => {
            Ok(Shape::Literal { literal: left })
        }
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
        (
            Shape::Literal { literal },
            prim @ Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            },
        )
        | (
            prim @ Shape::Primitive {
                scalar: _,
                numeric_bounds: _,
                string_rules: _,
            },
            Shape::Literal { literal },
        ) => match check_literal_against_shape(&literal, &prim) {
            LiteralFit::Fits => Ok(Shape::Literal { literal }),
            LiteralFit::Mismatch => Err(PureExtractError::UnsupportedDynamic {
                file: file.to_owned(),
                detail: String::from("literal does not satisfy primitive constraint"),
                span: Some(span),
            }),
            LiteralFit::Unknown => Err(PureExtractError::UnsupportedDynamic {
                file: file.to_owned(),
                detail: String::from(
                    "literal compatibility with regex constraint requires the `go` backend",
                ),
                span: Some(span),
            }),
        },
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

fn resolve_shape<'a>(
    id: &'a SchemaId,
    defs: &'a BTreeMap<SchemaId, Definition>,
) -> Option<&'a Shape> {
    let mut seen = BTreeSet::new();
    let mut cur = id;
    while seen.insert(cur) {
        let def = defs.get(cur)?;
        if let Shape::Ref { ref target } = def.shape {
            cur = target;
        } else {
            return Some(&def.shape);
        }
    }
    None
}

fn classify_non_literal_disjunction(
    branches: &[DisjunctionBranch],
    defs: &BTreeMap<SchemaId, Definition>,
) -> (DisjunctionForm, Option<String>) {
    let structs: Vec<&StructShape> = branches
        .iter()
        .filter_map(|b| match resolve_shape(&b.schema_id, defs) {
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
            resolve_shape(&branch.schema_id, defs),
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
    id: &'a SchemaId,
    defs: &'a BTreeMap<SchemaId, Definition>,
) -> Option<&'a str> {
    match resolve_shape(id, defs) {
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
