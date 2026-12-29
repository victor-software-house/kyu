//! Error types returned during Rust 2024 code emission.

use kyu_config::ConfigError;
use kyu_ir::SourceSpan;
use thiserror::Error;

/// Failure while emitting Rust 2024 code from a [`kyu_ir::Schema`].
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum EmitError {
    /// Generated tokens failed `syn::parse_file`.
    #[error("generated Rust syntax failed to parse")]
    InvalidSyntax {
        /// Underlying `syn` parse error.
        #[source]
        source: syn::Error,
    },
    /// Invalid `@rust(...)` attribute on a package, type, or field.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// Recursive type cycle found under `recursive = "error"`.
    #[error(r#"recursive schema cycle at `{path}` rejected under `recursive = "error"`"#)]
    CycleRejected {
        /// `CUE` path where the cycle closed.
        path: String,
        /// Optional `CUE` source span.
        span: Option<SourceSpan>,
    },
    /// Open struct (`...`) found under `open_structs = "error"`.
    #[error(r#"open struct `{path}` rejected under `open_structs = "error"`"#)]
    OpenStructRejected {
        /// `CUE` path of the open struct.
        path: String,
        /// Optional `CUE` source span.
        span: Option<SourceSpan>,
    },
    /// Unmapped `CUE` rule found under `unsupported_rule = "error"`.
    #[error("unsupported `CUE` rule `{rule}` on `{path}`")]
    UnsupportedRule {
        /// `CUE` path carrying the rule.
        path: String,
        /// Canonical rule text.
        rule: String,
        /// Optional `CUE` source span.
        span: Option<SourceSpan>,
    },
    /// Schema referenced a definition missing from `Schema.definitions`.
    #[error("missing schema definition `{id}`")]
    MissingDefinition {
        /// Missing definition identifier.
        id: String,
    },
    /// Invalid Rust path or type supplied via config or `@rust(...)`.
    #[error("invalid Rust override on `{path}`: {detail}")]
    InvalidOverride {
        /// `CUE` path where the override appeared.
        path: String,
        /// Parse or validation detail.
        detail: String,
        /// Optional `CUE` source span.
        span: Option<SourceSpan>,
    },
    /// Concrete `CUE` literal cannot be represented in generated Rust or JSON.
    #[error("unsupported literal on `{path}`: {detail}")]
    UnsupportedLiteral {
        /// `CUE` path where the literal appeared.
        path: String,
        /// Explanation of why the literal cannot be emitted.
        detail: String,
        /// Optional `CUE` source span.
        span: Option<SourceSpan>,
    },
    /// Requested preset or option requires a disabled `kyu-emit` Cargo feature.
    #[error("requested emitter option requires the `{feature}` Cargo feature on `kyu-emit`")]
    FeatureDisabled {
        /// Required Cargo feature name.
        feature: &'static str,
    },
}

impl EmitError {
    pub(crate) fn cycle_rejected(def: &kyu_ir::Definition) -> Self {
        let span = def.span.clone();
        Self::CycleRejected {
            path: def.cue_path.clone(),
            span,
        }
    }

    pub(crate) fn open_struct_rejected(def: &kyu_ir::Definition) -> Self {
        let span = def.span.clone();
        Self::OpenStructRejected {
            path: def.cue_path.clone(),
            span,
        }
    }

    pub(crate) fn unsupported_rule(def: &kyu_ir::Definition, rule: &str) -> Self {
        let span = def.span.clone();
        Self::UnsupportedRule {
            path: def.cue_path.clone(),
            rule: rule.to_owned(),
            span,
        }
    }

    pub(crate) fn unsupported_literal(def: &kyu_ir::Definition, detail: impl Into<String>) -> Self {
        let span = def.span.clone();
        Self::UnsupportedLiteral {
            path: def.cue_path.clone(),
            detail: detail.into(),
            span,
        }
    }

    /// Returns the stable dot-namespaced diagnostic code for this failure.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidSyntax { source: _ } => "kyu.emit.invalid_syntax",
            Self::Config(err) => err.code(),
            Self::CycleRejected { path: _, span: _ } => "kyu.emit.cycle_rejected",
            Self::OpenStructRejected { path: _, span: _ } => "kyu.emit.open_struct_rejected",
            Self::UnsupportedRule {
                path: _,
                rule: _,
                span: _,
            } => "kyu.emit.unsupported_rule",
            Self::MissingDefinition { id: _ } => "kyu.emit.missing_definition",
            Self::InvalidOverride {
                path: _,
                detail: _,
                span: _,
            } => "kyu.emit.invalid_override",
            Self::UnsupportedLiteral {
                path: _,
                detail: _,
                span: _,
            } => "kyu.emit.unsupported_literal",
            Self::FeatureDisabled { feature: _ } => "kyu.emit.feature_disabled",
        }
    }

    /// Returns the `CUE` source span for this failure, if any.
    #[must_use]
    pub const fn span(&self) -> Option<&SourceSpan> {
        match self {
            Self::Config(err) => err.span(),
            Self::CycleRejected { path: _, span }
            | Self::OpenStructRejected { path: _, span }
            | Self::UnsupportedRule {
                path: _,
                rule: _,
                span,
            }
            | Self::InvalidOverride {
                path: _,
                detail: _,
                span,
            }
            | Self::UnsupportedLiteral {
                path: _,
                detail: _,
                span,
            } => span.as_ref(),
            Self::InvalidSyntax { source: _ }
            | Self::MissingDefinition { id: _ }
            | Self::FeatureDisabled { feature: _ } => None,
        }
    }
}
