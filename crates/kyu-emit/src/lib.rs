//! Rust 2024 code emitter for `kyu`.
//!
//! `kyu-emit` turns a [`Schema`] and [`Config`] into clean Rust 2024 code.
//! It uses `quote`, `syn 3`, and `prettyplease` with no `rustfmt` calls.
//!
//! ## Cargo features
//!
//! - `serde` *(default)*: plain `serde` derives.
//! - `bok`: `bok` preset derives.
//! - `garde`: `garde` check derives.
//! - `schemars`: `schemars::JsonSchema` derives.
//! - `newtype-validation`: zero-dep `TryFrom` wrappers.
//! - `diff`: drift diff helpers.

#![cfg_attr(docsrs, feature(doc_cfg))]

mod cycles;
mod defaults;
mod disjunction;
mod emitter;
mod error;
mod fields;
mod layout;
mod literal_enum;
mod naming;
mod rust_syntax;

use std::collections::BTreeMap;

pub use error::EmitError;
use kyu_config::{Config, Layout};
use kyu_ir::{DiagnosticEntry, Schema};

/// One emitted Rust module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmittedModule {
    /// Relative module path (for example `service.rs`).
    pub path: String,
    /// Formatted Rust 2024 source text.
    pub source: String,
}

/// Complete multi-module emission result including non-fatal diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmitOutput {
    /// Emitted `.rs` modules ordered deterministically.
    pub modules: Vec<EmittedModule>,
    /// Non-fatal emitter diagnostics (such as unmapped rules under `warn`).
    pub diagnostics: Vec<DiagnosticEntry>,
}

/// Emits one or more Rust 2024 modules for `schema` under `config`.
///
/// # Errors
///
/// Returns [`EmitError`] on invalid `@rust(...)` overrides, rejected cycles or
/// open structs, unmapped rules under `unsupported_rule = "error"`, or invalid
/// generated syntax.
pub fn emit(schema: &Schema, config: &Config) -> Result<EmitOutput, EmitError> {
    emitter::emit_all(schema, config)
}

/// Emits a deterministic map of relative file paths to formatted Rust sources.
///
/// # Errors
///
/// Returns [`EmitError`] when [`emit`] fails.
pub fn emit_files(schema: &Schema, config: &Config) -> Result<BTreeMap<String, String>, EmitError> {
    let output = emit(schema, config)?;
    Ok(output
        .modules
        .into_iter()
        .map(|module| (module.path, module.source))
        .collect())
}

/// Emits a single formatted Rust 2024 module for `schema` under `config`.
///
/// Forces [`Layout::SingleFile`] so callers writing one `.rs` path always
/// receive one self-contained module.
///
/// # Errors
///
/// Returns [`EmitError`] when [`emit`] fails.
pub fn emit_schema(schema: &Schema, config: &Config) -> Result<EmittedModule, EmitError> {
    let single = config.clone().with_layout(Layout::SingleFile);
    let mut output = emit(schema, &single)?;
    Ok(output.modules.pop().unwrap_or_else(|| EmittedModule {
        path: String::from("generated.rs"),
        source: String::new(),
    }))
}

#[cfg(test)]
mod tests;
