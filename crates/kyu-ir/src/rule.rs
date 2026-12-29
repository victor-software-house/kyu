//! Lossless `CUE` constraint rules preserved in the schema `IR`.

#[cfg(feature = "alloc")]
use alloc::{string::String, vec::Vec};

/// Whether a numeric bound includes or excludes its endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BoundEdge {
    /// Inclusive bound (`>=` or `<=`).
    Inclusive,
    /// Exclusive bound (`>` or `<`).
    Exclusive,
}

/// One integer comparison bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct IntBound {
    /// Bound endpoint.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire_int::signed"))]
    #[cfg_attr(feature = "schema", schemars(with = "String"))]
    pub limit: i128,
    /// Inclusive or exclusive endpoint.
    pub edge: BoundEdge,
}

/// One floating-point comparison bound stored as exact decimal text.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct FloatBound {
    /// Canonical decimal literal text (preserves exact precision and `Eq`).
    pub limit: String,
    /// Inclusive or exclusive endpoint.
    pub edge: BoundEdge,
}

/// Numeric bounds extracted from `CUE` integer or float constraints.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct NumericBounds {
    /// Lower integer bound (`>=` or `>`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub int_min: Option<IntBound>,
    /// Upper integer bound (`<=` or `<`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub int_max: Option<IntBound>,
    /// Lower float bound (`>=` or `>`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub float_min: Option<FloatBound>,
    /// Upper float bound (`<=` or `<`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub float_max: Option<FloatBound>,
}

/// String rules extracted from `CUE` string constraints.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StringRules {
    /// Minimum character count (`strings.MinRunes`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub min_chars: Option<usize>,
    /// Maximum character count (`strings.MaxRunes`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub max_chars: Option<usize>,
    /// Forbids empty string (`!=""`).
    #[cfg_attr(feature = "serde", serde(default))]
    pub non_empty: bool,
    /// Required regular expressions (`=~"..."`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub patterns: Vec<String>,
    /// Forbidden regular expressions (`!~"..."`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub negated_patterns: Vec<String>,
}

/// List length and uniqueness rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ListRules {
    /// Minimum list length (`list.MinItems`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub min_len: Option<usize>,
    /// Maximum list length (`list.MaxItems`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub max_len: Option<usize>,
    /// Requires distinct elements (`list.UniqueItems`).
    #[cfg_attr(feature = "serde", serde(default))]
    pub unique: bool,
}

/// Additional `CUE` constraint attached to a definition or field.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "rule", rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ConstraintRule {
    /// Minimum struct field count (`struct.MinFields`).
    MinFields {
        /// Minimum allowed field count.
        count: usize,
    },
    /// Maximum struct field count (`struct.MaxFields`).
    MaxFields {
        /// Maximum allowed field count.
        count: usize,
    },
    /// Raw `CUE` expression kept as written when no direct Rust rule fits.
    RawExpr {
        /// Canonical `CUE` expression text.
        expr: String,
    },
}
