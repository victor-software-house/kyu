//! Config knob enums and resolved [`Config`] struct.

use crate::generated;

/// Pure-Rust or Go extraction backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum Backend {
    /// Pure-Rust frontend (`kyu-pure`).
    #[default]
    Pure,
    /// Opt-in Go `cuelang.org/go` frontend (`kyu-go`).
    Go,
}

/// Base Rust derive preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum Preset {
    /// Plain `serde` structs and enums.
    #[default]
    Serde,
    /// First-class `bok` derives (`EnumStr`, `Builder`, `With`, `Getter`,
    /// `Partial`).
    Bok,
}

/// Generated Rust output file layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum Layout {
    /// Emit all generated definitions into one file.
    SingleFile,
    /// Emit one module per `CUE` package.
    #[default]
    ModulePerPkg,
    /// Emit one module per top-level definition.
    ModulePerDef,
}

/// Rust visibility applied to emitted items and fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Visibility {
    /// Public (`pub`).
    #[default]
    #[cfg_attr(all(feature = "serde", not(feature = "bok")), serde(rename = "pub"))]
    #[cfg_attr(feature = "bok", bok(rename = "pub"))]
    #[cfg_attr(feature = "schema", schemars(rename = "pub"))]
    Pub,
    /// Crate-visible (`pub(crate)`).
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "pub(crate)")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "pub(crate)"))]
    #[cfg_attr(feature = "schema", schemars(rename = "pub(crate)"))]
    PubCrate,
    /// Module-private.
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "private")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "private"))]
    #[cfg_attr(feature = "schema", schemars(rename = "private"))]
    Private,
}

/// Handling of closed `#Def` structs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum ClosedStructs {
    /// Emit `#[serde(deny_unknown_fields)]`.
    #[default]
    Deny,
    /// Permit extra fields when reading data.
    Allow,
}

/// Handling of open (`...`) structs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum OpenStructs {
    /// Preserve extra keys in a flattened `BTreeMap`.
    #[default]
    Flatten,
    /// Ignore extra keys without storing them.
    Ignore,
    /// Reject open structs at codegen time.
    Error,
}

/// Strategy for Rust integer widths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum IntDefault {
    /// Always emit `i64`.
    I64,
    /// Always emit `i128`.
    I128,
    /// Pick the smallest Rust int covering the `CUE` bounds.
    #[default]
    Narrowest,
}

/// Owned Rust string type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum StringRepr {
    /// `String`.
    #[default]
    #[cfg_attr(all(feature = "serde", not(feature = "bok")), serde(rename = "String"))]
    #[cfg_attr(feature = "bok", bok(rename = "String"))]
    #[cfg_attr(feature = "schema", schemars(rename = "String"))]
    OwnedString,
    /// `Box<str>`.
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "Box<str>")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "Box<str>"))]
    #[cfg_attr(feature = "schema", schemars(rename = "Box<str>"))]
    BoxStr,
    /// `Arc<str>`.
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "Arc<str>")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "Arc<str>"))]
    #[cfg_attr(feature = "schema", schemars(rename = "Arc<str>"))]
    ArcStr,
}

/// Owned Rust bytes type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum BytesRepr {
    /// `Vec<u8>`.
    #[default]
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "Vec<u8>")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "Vec<u8>"))]
    #[cfg_attr(feature = "schema", schemars(rename = "Vec<u8>"))]
    VecU8,
    /// `Box<[u8]>`.
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "Box<[u8]>")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "Box<[u8]>"))]
    #[cfg_attr(feature = "schema", schemars(rename = "Box<[u8]>"))]
    BoxSlice,
}

/// Sequence container representation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ListRepr {
    /// `Vec<T>`.
    #[default]
    #[cfg_attr(all(feature = "serde", not(feature = "bok")), serde(rename = "Vec"))]
    #[cfg_attr(feature = "bok", bok(rename = "Vec"))]
    #[cfg_attr(feature = "schema", schemars(rename = "Vec"))]
    Vec,
    /// `Box<[T]>`.
    #[cfg_attr(
        all(feature = "serde", not(feature = "bok")),
        serde(rename = "BoxSlice")
    )]
    #[cfg_attr(feature = "bok", bok(rename = "BoxSlice"))]
    #[cfg_attr(feature = "schema", schemars(rename = "BoxSlice"))]
    BoxSlice,
}

/// Bool setter style for `bok` builders and `With` methods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum BoolMode {
    /// Zero-arg flag toggles (`foo()` / `without_foo()`).
    #[default]
    Flag,
    /// Explicit `bool` arg setter (`foo(bool)`).
    Param,
}

/// Strategy for recursive schema cycles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum RecursiveMode {
    /// Wrap recursive edges in `Box<T>`.
    #[default]
    Box,
    /// Wrap recursive edges in `Arc<T>`.
    Arc,
    /// Reject recursive schemas with `kyu.emit.cycle_rejected`.
    Error,
}

/// Strategy for optional and nullable (`null | T`) fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum NullableOptional {
    /// Collapse into `Option<T>`.
    #[default]
    Option,
    /// Keep absent vs `null` as `Option<Option<T>>`.
    DoubleOption,
}

/// Validation code mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum ValidationMode {
    /// Emit no validation checks.
    #[default]
    None,
    /// Emit `garde` derives and checks.
    Garde,
    /// Emit `TryFrom` checked newtypes.
    Newtype,
}

/// Behavior for a `CUE` rule that cannot map to Rust.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(
    all(feature = "serde", not(feature = "bok")),
    serde(rename_all = "kebab-case")
)]
#[cfg_attr(feature = "bok", derive(bok::EnumStr))]
#[cfg_attr(all(feature = "bok", feature = "serde"), bok(serde))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename_all = "kebab-case"))]
pub enum UnsupportedRule {
    /// Emit a warning and go on.
    #[default]
    Warn,
    /// Fail codegen with an error.
    Error,
    /// Emit a doc note for the unmapped rule.
    Comment,
}

/// One schema-to-output target.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct TargetSpec {
    /// Schema file or package directory path.
    pub schema: String,
    /// Output directory for generated Rust modules.
    pub out_dir: String,
    /// Optional `CUE` package filter.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub package: Option<String>,
}

/// Resolved settings for extraction and Rust codegen.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default, deny_unknown_fields))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "bok", derive(bok::With))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "matches the four independent boolean knobs in schemas/config.cue"
)]
pub struct Config {
    /// Relative path to a base config file (Cargo metadata only).
    #[cfg_attr(
        feature = "serde",
        serde(rename = "config", default, skip_serializing_if = "Option::is_none")
    )]
    pub base_file: Option<String>,
    /// Extraction backend (`pure` or `go`).
    pub backend: Backend,
    /// Base derive preset (`serde` or `bok`).
    pub preset: Preset,
    /// Output module layout.
    pub layout: Layout,
    /// Item visibility.
    pub vis: Visibility,
    /// Closed struct handling.
    pub closed_structs: ClosedStructs,
    /// Open struct handling.
    pub open_structs: OpenStructs,
    /// Integer width rule.
    pub int_default: IntDefault,
    /// Owned string type.
    #[cfg_attr(feature = "serde", serde(rename = "string_type"))]
    pub string_repr: StringRepr,
    /// Owned bytes type.
    #[cfg_attr(feature = "serde", serde(rename = "bytes_type"))]
    pub bytes_repr: BytesRepr,
    /// Sequence list type.
    #[cfg_attr(feature = "serde", serde(rename = "list_type"))]
    pub list_repr: ListRepr,
    /// Bool setter mode under `preset = "bok"`.
    pub bool_mode: BoolMode,
    /// Cycle strategy.
    pub recursive: RecursiveMode,
    /// Emit `#[non_exhaustive]` on emitted structs and enums.
    pub non_exhaustive: bool,
    /// Handling for optional nullable fields.
    pub nullable_optional: NullableOptional,
    /// Validation mode.
    pub validation: ValidationMode,
    /// Emit `#[derive(schemars::JsonSchema)]` on emitted types.
    pub schemars: bool,
    /// Copy `CUE` comments to Rust `///` doc comments.
    pub emit_docs: bool,
    /// Emit defaults from `*default | ...` rules.
    pub emit_defaults: bool,
    /// Handling for unmapped rules.
    pub unsupported_rule: UnsupportedRule,
    /// Extra derives added to emitted structs and enums.
    pub extra_derives: Vec<String>,
    /// Custom header lines at the top of emitted files.
    pub header: Vec<String>,
    /// Targets run by batch CLI calls.
    pub targets: Vec<TargetSpec>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            base_file: None,
            backend: Backend::Pure,
            preset: Preset::Serde,
            layout: Layout::ModulePerPkg,
            vis: Visibility::Pub,
            closed_structs: ClosedStructs::Deny,
            open_structs: OpenStructs::Flatten,
            int_default: IntDefault::Narrowest,
            string_repr: StringRepr::OwnedString,
            bytes_repr: BytesRepr::VecU8,
            list_repr: ListRepr::Vec,
            bool_mode: BoolMode::Flag,
            recursive: RecursiveMode::Box,
            non_exhaustive: generated::DEFAULT_NON_EXHAUSTIVE,
            nullable_optional: NullableOptional::Option,
            validation: ValidationMode::None,
            schemars: generated::DEFAULT_SCHEMARS,
            emit_docs: generated::DEFAULT_EMIT_DOCS,
            emit_defaults: generated::DEFAULT_EMIT_DEFAULTS,
            unsupported_rule: UnsupportedRule::Warn,
            extra_derives: Vec::new(),
            header: Vec::new(),
            targets: Vec::new(),
        }
    }
}
