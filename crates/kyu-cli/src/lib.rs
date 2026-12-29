//! Command-line library backing the `kyu` executable.
//!
//! `kyu-cli` wires [`ctl_core::App`] with `KYU_*` environment bindings,
//! progressive `kyu skill` and `kyu describe` surfaces, shell completions,
//! Usage `KDL` export, and structured output formats (`pretty`, `tsv`, `csv`,
//! `markdown`, and `ANSI`-free `json`).
//!
//! ## Cargo features
//!
//! - `pure` *(default)*: pure-Rust declarative `CUE` extractor (`kyu-pure`).
//! - `go` *(default)*: opt-in source-built Go `CUE` extractor (`kyu-go`).
//! - `vet` *(default)*: round-trip `cue vet` validation (enables `go`).
//! - `bok` *(default)*: first-class `bok` emitter preset.
//! - `garde` *(default)*: `garde` validation preset.
//! - `newtype-validation` *(default)*: zero-dependency `TryFrom` newtypes.
//! - `schemars` *(default)*: `schemars::JsonSchema` preset.
//! - `diagnostics` *(default)*: structured span rendering via
//!   `ctl-core/diagnostics`.
//! - `cue-config`: `CUE` standalone config files.
//! - `yaml-config`: `YAML` standalone config files.
//! - `json-config`: `JSON` standalone config files.

#![cfg_attr(docsrs, feature(doc_cfg))]

/// Command-line argument definitions.
pub mod cli;
/// Progressive `SKILL.md` declaration and command metadata.
pub mod skill;

use std::{fs, io, path::Path};

use cli::{Cli, Command};
use ctl_core::{
    App,
    prelude::{Document, Present},
    shell::{self, Script},
};
use kyu_config::Config;
use kyu_emit::emit_schema;
use kyu_extract::{ExtractError, ExtractRequest};
#[cfg(feature = "pure")]
use kyu_extract::{Extractor as _, PureExtractor};
use kyu_ir::Schema;
use serde::Serialize;
use thiserror::Error;

/// Failure returned by `kyu` CLI command execution.
#[derive(Debug, Error)]
pub enum CliError {
    /// Failed to read a schema file from disk.
    #[error("failed to read {path}: {source}")]
    ReadFile {
        /// Path that failed to read.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Schema extraction failed.
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// Code emission failed.
    #[error(transparent)]
    Emit(#[from] kyu_emit::EmitError),
    /// JSON serialization failed.
    #[error("failed to serialize schema IR: {0}")]
    Json(#[from] serde_json::Error),
}

/// Summary report emitted by `kyu generate` and `kyu check`.
#[derive(Clone, Debug, Serialize)]
pub struct SummaryReport {
    /// Executed command verb (`generate`, `check`, or `ir`).
    pub command: &'static str,
    /// Schema wire version produced.
    pub ir_version: u32,
    /// Number of emitted output bytes or JSON bytes.
    pub bytes: usize,
}

impl Present for SummaryReport {
    fn present(&self) -> Document {
        Document::new().paragraph(format!(
            "kyu {}: ir_version={} ({} bytes)",
            self.command, self.ir_version, self.bytes
        ))
    }
}

/// Unified command output rendered by [`ctl_core::App`].
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Report {
    /// Summary of schema extraction or code generation.
    Summary(SummaryReport),
    /// Shell completion script output.
    Script(Script),
}

impl Present for Report {
    fn present(&self) -> Document {
        match self {
            Self::Summary(report) => report.present(),
            Self::Script(script) => script.present(),
        }
    }
}

/// Builds the configured [`App`] for `kyu`.
#[must_use]
pub fn app() -> App<Cli> {
    App::<Cli>::new("kyu")
        .completion()
        .mounted_as("kyu")
        .command_metas(skill::command_meta())
        .skill(skill::doc())
        .view(|cli| {
            if matches!(cli.command, Command::Completion(_)) {
                shell::view(cli.format.format)
            } else {
                cli.format.view(cli.color.color())
            }
        })
}

/// Executes a parsed [`Cli`] command and returns its structured [`Report`].
///
/// # Errors
///
/// Returns an error if reading inputs, extracting `CUE`, emitting Rust, or
/// generating completions fails.
pub fn execute(cli: Cli) -> anyhow::Result<Report> {
    match cli.command {
        Command::Generate(args) => {
            let schema = load_schema(args.schema.as_deref())?;
            let emitted = emit_schema(&schema, &Config::default()).map_err(CliError::from)?;
            Ok(Report::Summary(SummaryReport {
                command: "generate",
                ir_version: schema.ir_version,
                bytes: emitted.source.len(),
            }))
        }
        Command::Check(args) => {
            let schema = load_schema(args.schema.as_deref())?;
            let emitted = emit_schema(&schema, &Config::default()).map_err(CliError::from)?;
            Ok(Report::Summary(SummaryReport {
                command: "check",
                ir_version: schema.ir_version,
                bytes: emitted.source.len(),
            }))
        }
        Command::Ir(args) => {
            let schema = load_schema(Some(&args.schema))?;
            let json = serde_json::to_string(&schema).map_err(CliError::from)?;
            Ok(Report::Summary(SummaryReport {
                command: "ir",
                ir_version: schema.ir_version,
                bytes: json.len(),
            }))
        }
        Command::Completion(cmd) => Ok(Report::Script(cmd.script("kyu")?)),
    }
}

fn load_schema(path: Option<&Path>) -> Result<Schema, CliError> {
    let Some(path) = path else {
        return Ok(Schema::empty("pure"));
    };
    let raw = fs::read_to_string(path).map_err(|source| CliError::ReadFile {
        path: path.display().to_string(),
        source,
    })?;
    let request = ExtractRequest::from_source(path.display().to_string(), raw);
    extract_request(&request).map_err(CliError::from)
}

#[cfg(feature = "pure")]
fn extract_request(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    PureExtractor::new().extract(request)
}

#[cfg(not(feature = "pure"))]
const fn extract_request(_request: &ExtractRequest) -> Result<Schema, ExtractError> {
    Err(ExtractError::NoBackend)
}
