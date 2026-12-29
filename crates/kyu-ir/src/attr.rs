//! Raw `CUE` attributes captured in the schema `IR`.

#[cfg(feature = "alloc")]
use alloc::string::String;

#[cfg(feature = "alloc")]
use crate::SourceSpan;

/// One unparsed `CUE` attribute such as `@rust(bool_mode = "param")`.
#[cfg(feature = "alloc")]
#[cfg_attr(docsrs, doc(cfg(feature = "alloc")))]
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RawAttribute {
    /// Attribute name without the leading `@` (for example `"rust"`).
    pub name: String,
    /// Raw text inside the parentheses of `@name(...)`.
    pub body: String,
    /// Source span of the attribute in the `CUE` file.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub span: Option<SourceSpan>,
}
