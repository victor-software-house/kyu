//! Lossless `CUE` shapes, literals, structs, lists, maps, and unions.

#[cfg(feature = "alloc")]
use alloc::{string::String, vec::Vec};

#[cfg(feature = "alloc")]
use crate::{
    ConstraintRule, ListRules, NumericBounds, RawAttribute, SchemaId, SourceSpan, StringRules,
};

/// Basic scalar type in `CUE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Scalar {
    /// `bool`
    Bool,
    /// `null`
    Null,
    /// `string`
    String,
    /// `bytes`
    Bytes,
    /// Signed `int`
    Int,
    /// Non-negative integer (`uint` / `>=0`)
    Uint,
    /// `float`
    Float,
    /// `number` (`int | float`)
    Number,
}

/// Concrete literal extracted from `*default | ...` or literal unions.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "literal", rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Literal {
    /// `null` literal.
    Null,
    /// Boolean literal.
    Bool {
        /// Concrete boolean.
        flag: bool,
    },
    /// Signed integer literal.
    Int {
        /// Concrete 128-bit integer.
        #[cfg_attr(feature = "serde", serde(with = "crate::wire_int::signed"))]
        #[cfg_attr(feature = "schema", schemars(with = "String"))]
        number: i128,
    },
    /// Unsigned integer literal.
    Uint {
        /// Concrete 128-bit unsigned integer.
        #[cfg_attr(feature = "serde", serde(with = "crate::wire_int::unsigned"))]
        #[cfg_attr(feature = "schema", schemars(with = "String"))]
        number: u128,
    },
    /// Floating-point literal stored as decimal text.
    Float {
        /// Exact decimal string.
        decimal: String,
    },
    /// String literal.
    String {
        /// Unescaped `UTF-8` text.
        text: String,
    },
    /// Raw byte literal.
    Bytes {
        /// Raw bytes.
        bytes: Vec<u8>,
    },
}

/// Openness model for a `CUE` struct.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum StructOpenness {
    /// Closed `#Def` rejecting unknown keys.
    Closed,
    /// Open struct allowing extra keys (`...`).
    Open,
    /// Closed struct permitting only keys matching pattern constraints.
    ClosedWithPattern,
}

/// One named field in a `CUE` struct.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StructField {
    /// `CUE` and JSON field key.
    pub name: String,
    /// Schema key for the field shape.
    pub schema_id: SchemaId,
    /// Optional marker (`field?: T`).
    pub optional: bool,
    /// Explicit required marker (`field!: T`).
    pub required: bool,
    /// Nullability (`null | T`), kept separate from `optional`.
    pub nullable: bool,
    /// Default value from `*default | T`, if set.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub default_literal: Option<Literal>,
    /// Extracted doc lines.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub docs: Vec<String>,
    /// Source span of this field.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub span: Option<SourceSpan>,
    /// Raw `CUE` attributes on this field.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub attributes: Vec<RawAttribute>,
}

/// Pattern rule in a `CUE` struct (`[=~"..."]: T`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PatternConstraint {
    /// Regex or label pattern on keys (`None` for `[string]`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub key_pattern: Option<String>,
    /// Schema key for matched entries.
    pub entry_schema: SchemaId,
}

/// Named-field `CUE` struct shape.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StructShape {
    /// Whether extra keys are rejected or kept.
    pub openness: StructOpenness,
    /// Ordered struct fields.
    pub fields: Vec<StructField>,
    /// Pattern rules (`[=~"..."]: T`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub patterns: Vec<PatternConstraint>,
    /// Embedded definition keys.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub embeddings: Vec<SchemaId>,
}

/// Uniform `CUE` list shape (`[...T]`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ListShape {
    /// Element schema key.
    pub element: SchemaId,
    /// Length and unique-item rules.
    #[cfg_attr(feature = "serde", serde(default))]
    pub rules: ListRules,
}

/// Fixed-length `CUE` tuple shape (`[A, B]`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TupleShape {
    /// Ordered element schema keys.
    pub elements: Vec<SchemaId>,
    /// Optional open tail element (`[..., Rest]`).
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub tail: Option<SchemaId>,
}

/// String-keyed map shape (`{[string]: T}`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct MapShape {
    /// Optional regex key rule.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub key_pattern: Option<String>,
    /// Entry schema key.
    pub entry_schema: SchemaId,
}

/// Form of a `CUE` union (`A | B | ...`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum DisjunctionForm {
    /// Pure string literal union (`"json" | "yaml"`).
    StringEnum,
    /// Non-string literal union (`1 | 2 | 3`).
    LiteralEnum,
    /// Struct union with one shared tag field.
    TaggedStruct,
    /// `null | T`.
    Nullable,
    /// Struct or mixed union emitted as an untagged enum.
    Untagged,
    /// Mixed scalar and struct union.
    Mixed,
}

/// One arm of a `CUE` union.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DisjunctionBranch {
    /// Arm schema key.
    pub schema_id: SchemaId,
    /// Whether this arm has the `*` default mark.
    pub is_default: bool,
    /// Optional literal tag when this arm is a literal.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub literal: Option<Literal>,
    /// Extracted doc lines for this arm.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub docs: Vec<String>,
    /// Raw `CUE` attributes on this arm.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub attributes: Vec<RawAttribute>,
}

/// Union shape (`A | B | ...`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DisjunctionShape {
    /// Form that guides Rust enum codegen.
    pub form: DisjunctionForm,
    /// Tag field name when `form` is `TaggedStruct`.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub tag_field: Option<String>,
    /// Ordered union arms.
    pub branches: Vec<DisjunctionBranch>,
}

/// Lossless shape for one [`crate::Definition`].
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(tag = "shape", rename_all = "kebab-case"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Shape {
    /// Scalar value with optional number or string rules.
    Primitive {
        /// Basic scalar type.
        scalar: Scalar,
        /// Number bounds.
        #[cfg_attr(
            feature = "serde",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        numeric_bounds: Option<NumericBounds>,
        /// String length and regex rules.
        #[cfg_attr(
            feature = "serde",
            serde(default, skip_serializing_if = "Option::is_none")
        )]
        string_rules: Option<StringRules>,
    },
    /// Concrete single literal.
    Literal {
        /// Literal value.
        literal: Literal,
    },
    /// Named-field `CUE` struct.
    Struct(StructShape),
    /// Uniform list.
    List(ListShape),
    /// Fixed-length tuple.
    Tuple(TupleShape),
    /// String-keyed map.
    Map(MapShape),
    /// Union (`A | B`).
    Disjunction(DisjunctionShape),
    /// Named alias or newtype wrapping another item.
    Alias {
        /// Target schema key.
        target: SchemaId,
        /// Emit a Rust newtype instead of a type alias.
        newtype: bool,
    },
    /// Direct ref to another item in `Schema.definitions`.
    Ref {
        /// Target schema key.
        target: SchemaId,
    },
    /// Top (`_`) open dynamic JSON value.
    Any,
    /// Extra rules attached to an inner shape.
    Constrained {
        /// Inner schema key.
        inner: SchemaId,
        /// Extra rules.
        rules: Vec<ConstraintRule>,
    },
}
