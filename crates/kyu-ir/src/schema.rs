//! Root `Schema`, `PackageRecord`, `Definition`, and `SchemaId` types.

#[cfg(feature = "alloc")]
use alloc::{collections::BTreeMap, string::String, vec::Vec};

#[cfg(all(feature = "alloc", feature = "serde"))]
use serde::de::{Deserialize, Deserializer, Error as _};

#[cfg(feature = "alloc")]
use crate::{ConstraintRule, DiagnosticEntry, IR_VERSION, RawAttribute, Shape, SourceSpan};

/// Stable key for one item in a [`Schema`].
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct SchemaId(String);

#[cfg(feature = "alloc")]
impl SchemaId {
    /// Creates a new [`SchemaId`] from a `CUE` path.
    #[must_use]
    pub fn new(raw: impl Into<String>) -> Self {
        Self(raw.into())
    }

    /// Borrows the raw key string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Package metadata recorded in a [`Schema`].
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PackageRecord {
    /// `CUE` package name (`package service`).
    pub name: String,
    /// Import path relative to the module root.
    pub import_path: String,
    /// Package-level doc comments.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub docs: Vec<String>,
    /// Package-level raw `CUE` attributes.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub attributes: Vec<RawAttribute>,
}

/// One extracted `CUE` definition or anonymous nested schema node.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Definition {
    /// Stable key inside [`Schema::definitions`].
    pub id: SchemaId,
    /// Canonical `CUE` path (for example `service.#ServiceConfig`).
    pub cue_path: String,
    /// Suggested Rust identifier stem (`ServiceConfig`).
    pub rust_stem: String,
    /// Extracted doc comment lines.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub docs: Vec<String>,
    /// Source location of the definition.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub span: Option<SourceSpan>,
    /// Raw `CUE` attributes attached to this definition.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub attributes: Vec<RawAttribute>,
    /// Optional deprecation note if marked `@deprecated(...)`.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub deprecated: Option<String>,
    /// Additional rules attached directly to this definition.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub rules: Vec<ConstraintRule>,
    /// Underlying lossless `CUE` shape.
    pub shape: Shape,
}

/// Root schema model (`ir_version: 1`).
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct Schema {
    /// Schema `IR` version (always [`IR_VERSION`]).
    pub ir_version: u32,
    /// Evaluated `CUE` version label.
    pub cue_version: String,
    /// Optional `CUE` module path.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub module_path: Option<String>,
    /// Packages loaded into this schema graph.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub packages: Vec<PackageRecord>,
    /// Graph-indexed definitions keyed by [`SchemaId`].
    #[cfg_attr(
        feature = "serde",
        serde(
            default,
            skip_serializing_if = "BTreeMap::is_empty",
            deserialize_with = "deserialize_definitions"
        )
    )]
    pub definitions: BTreeMap<SchemaId, Definition>,
    /// Root item keys chosen for codegen.
    pub roots: Vec<SchemaId>,
    /// Messages recorded during extraction.
    pub diagnostics: Vec<DiagnosticEntry>,
}

#[cfg(feature = "alloc")]
impl Schema {
    /// Creates an empty [`Schema`] for `cue_version`.
    #[must_use]
    pub fn empty(cue_version: impl Into<String>) -> Self {
        Self {
            ir_version: IR_VERSION,
            cue_version: cue_version.into(),
            module_path: None,
            packages: Vec::new(),
            definitions: BTreeMap::new(),
            roots: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    /// Inserts a [`Definition`] into the graph by its [`SchemaId`].
    pub fn insert_definition(&mut self, definition: Definition) -> Option<Definition> {
        self.definitions.insert(definition.id.clone(), definition)
    }

    /// Looks up a [`Definition`] by its [`SchemaId`].
    #[must_use]
    pub fn definition(&self, id: &SchemaId) -> Option<&Definition> {
        self.definitions.get(id)
    }
}

#[cfg(all(feature = "alloc", feature = "serde"))]
fn deserialize_definitions<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<SchemaId, Definition>, D::Error>
where
    D: Deserializer<'de>,
{
    let defs = BTreeMap::<SchemaId, Definition>::deserialize(deserializer)?;
    for (key, def) in &defs {
        if *key != def.id {
            return Err(D::Error::custom(format_args!(
                "definition map key `{}` does not match nested definition id `{}`",
                key.as_str(),
                def.id.as_str()
            )));
        }
    }
    Ok(defs)
}
