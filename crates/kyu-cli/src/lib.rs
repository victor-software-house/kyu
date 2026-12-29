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

use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};

use cli::{Cli, Command};
use ctl_core::{
    App,
    prelude::{Document, Present, doc},
    shell::{self, Script},
};
use kyu_config::{Backend, Config, ConfigError};
use kyu_emit::emit_schema;
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::Extractor as _;
#[cfg(feature = "go")]
use kyu_extract::GoExtractor;
#[cfg(feature = "pure")]
use kyu_extract::PureExtractor;
use kyu_extract::{ExtractError, ExtractRequest};
use kyu_ir::Schema;
use serde::Serialize;
use thiserror::Error;

/// Failure returned by `kyu` CLI command execution.
#[derive(Debug, Error)]
pub enum CliError {
    /// Failed to read an input or config file from disk.
    #[error("failed to read `{path}`")]
    ReadFile {
        /// Path that failed to read.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Failed to write a generated Rust module to disk.
    #[error("failed to write `{path}`")]
    WriteFile {
        /// Destination path that failed to write.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
    /// Required `--schema` path was omitted.
    #[error("no schema given; pass `--schema <PATH>`")]
    MissingSchema,
    /// Required `--out` path was omitted.
    #[error("no output path given; pass `--out <PATH>`")]
    MissingOutput,
    /// Generated Rust file is missing or differs from the schema output.
    #[error("generated module `{path}` is out of date; run `kyu generate`")]
    Drift {
        /// Path of the missing or stale generated Rust file.
        path: String,
    },
    /// Config file extension is not supported in this build.
    #[error("unsupported config file format for `{path}`: {detail}")]
    UnsupportedConfigFormat {
        /// Config file path.
        path: String,
        /// Human-readable reason or required feature hint.
        detail: &'static str,
    },
    /// Configuration decoding failed.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// Schema extraction failed.
    #[error(transparent)]
    Extract(#[from] ExtractError),
    /// Code emission failed.
    #[error(transparent)]
    Emit(#[from] kyu_emit::EmitError),
}

/// Summary report emitted by `kyu generate` and `kyu check`.
#[derive(Clone, Debug, Serialize)]
pub struct SummaryReport {
    /// Executed command verb (`generate` or `check`).
    pub command: &'static str,
    /// Output Rust file path written or verified.
    pub output: String,
    /// Schema wire version produced.
    pub ir_version: u32,
    /// Number of emitted output bytes.
    pub bytes: usize,
}

impl Present for SummaryReport {
    fn present(&self) -> Document {
        let verb = self.command;
        let output = &self.output;
        let ir_version = self.ir_version.to_string();
        let bytes = self.bytes.to_string();
        doc! {
            p {
                code("kyu") " " strong(verb) " " code(output)
                " (ir_version=" code(ir_version) ", " code(bytes) " bytes)"
            }
        }
    }
}

/// Unified command output rendered by [`ctl_core::App`].
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Report {
    /// Summary of schema code generation or drift check.
    Summary(SummaryReport),
    /// Extracted versioned schema `IR`.
    Ir(Schema),
    /// Shell completion script output.
    Script(Script),
}

impl Present for Report {
    fn present(&self) -> Document {
        match self {
            Self::Summary(report) => report.present(),
            Self::Ir(schema) => {
                let version = schema.ir_version.to_string();
                let cue_version = &schema.cue_version;
                let roots = schema.roots.len().to_string();
                let diagnostics = schema.diagnostics.len().to_string();
                doc! {
                    p {
                        code("kyu ir") " version=" code(version)
                        " cue=" code(cue_version)
                        " roots=" code(roots)
                        " diagnostics=" code(diagnostics)
                    }
                }
            }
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
/// Returns an error if loading `--config`, reading inputs, extracting `CUE`,
/// emitting Rust, writing or comparing `--out`, or generating completions
/// fails.
pub fn execute(cli: Cli) -> anyhow::Result<Report> {
    match cli.command {
        Command::Generate(args) => {
            let config = load_config(cli.config.as_deref())?;
            let schema = load_schema(args.schema.as_deref(), config.backend)?;
            let out_path = args.out.as_deref().ok_or(CliError::MissingOutput)?;
            let emitted = emit_schema(&schema, &config).map_err(CliError::from)?;
            write_output(out_path, &emitted.source)?;
            Ok(Report::Summary(SummaryReport {
                command: "generate",
                output: out_path.display().to_string(),
                ir_version: schema.ir_version,
                bytes: emitted.source.len(),
            }))
        }
        Command::Check(args) => {
            let config = load_config(cli.config.as_deref())?;
            let schema = load_schema(args.schema.as_deref(), config.backend)?;
            let out_path = args.out.as_deref().ok_or(CliError::MissingOutput)?;
            let emitted = emit_schema(&schema, &config).map_err(CliError::from)?;
            verify_output(out_path, &emitted.source)?;
            Ok(Report::Summary(SummaryReport {
                command: "check",
                output: out_path.display().to_string(),
                ir_version: schema.ir_version,
                bytes: emitted.source.len(),
            }))
        }
        Command::Ir(args) => {
            let config = load_config(cli.config.as_deref())?;
            let schema = load_schema(Some(&args.schema), config.backend)?;
            Ok(Report::Ir(schema))
        }
        Command::Completion(cmd) => Ok(Report::Script(cmd.script("kyu")?)),
    }
}

fn load_config(path: Option<&Path>) -> Result<Config, CliError> {
    let Some(path) = path else {
        return Ok(Config::default());
    };
    let raw = fs::read_to_string(path).map_err(|source| CliError::ReadFile {
        path: path.display().to_string(),
        source,
    })?;
    decode_config(path, &raw)
}

fn decode_config(path: &Path, raw: &str) -> Result<Config, CliError> {
    let ext = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("toml") => kyu_config::from_toml_str(raw).map_err(CliError::from),
        Some("yaml" | "yml") => decode_yaml_config(path, raw),
        Some("json") => decode_json_config(path, raw),
        _ => Err(CliError::UnsupportedConfigFormat {
            path: path.display().to_string(),
            detail: "expected `.toml`, `.yaml`, `.yml`, or `.json`",
        }),
    }
}

#[cfg(feature = "yaml-config")]
fn decode_yaml_config(_path: &Path, raw: &str) -> Result<Config, CliError> {
    kyu_config::from_yaml_str(raw).map_err(CliError::from)
}

#[cfg(not(feature = "yaml-config"))]
fn decode_yaml_config(path: &Path, _raw: &str) -> Result<Config, CliError> {
    Err(CliError::UnsupportedConfigFormat {
        path: path.display().to_string(),
        detail: "enable the `yaml-config` feature",
    })
}

#[cfg(feature = "json-config")]
fn decode_json_config(_path: &Path, raw: &str) -> Result<Config, CliError> {
    kyu_config::from_json_str(raw).map_err(CliError::from)
}

#[cfg(not(feature = "json-config"))]
fn decode_json_config(path: &Path, _raw: &str) -> Result<Config, CliError> {
    Err(CliError::UnsupportedConfigFormat {
        path: path.display().to_string(),
        detail: "enable the `json-config` feature",
    })
}

fn write_output(path: &Path, source: &str) -> Result<(), CliError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| CliError::WriteFile {
            path: path.display().to_string(),
            source,
        })?;
    }
    fs::write(path, source).map_err(|source| CliError::WriteFile {
        path: path.display().to_string(),
        source,
    })
}

fn verify_output(path: &Path, expected: &str) -> Result<(), CliError> {
    match fs::read_to_string(path) {
        Ok(existing) if existing == expected => Ok(()),
        Ok(_) => Err(CliError::Drift {
            path: path.display().to_string(),
        }),
        Err(err) if err.kind() == ErrorKind::NotFound => Err(CliError::Drift {
            path: path.display().to_string(),
        }),
        Err(source) => Err(CliError::ReadFile {
            path: path.display().to_string(),
            source,
        }),
    }
}

fn load_schema(path: Option<&Path>, backend: Backend) -> Result<Schema, CliError> {
    let path = path.ok_or(CliError::MissingSchema)?;
    let raw = fs::read_to_string(path).map_err(|source| CliError::ReadFile {
        path: path.display().to_string(),
        source,
    })?;
    let request = ExtractRequest::from_source(path.display().to_string(), raw);
    extract_request(&request, backend).map_err(CliError::from)
}

fn extract_request(request: &ExtractRequest, backend: Backend) -> Result<Schema, ExtractError> {
    match backend {
        Backend::Pure => extract_pure(request),
        Backend::Go => extract_go(request),
    }
}

#[cfg(feature = "pure")]
fn extract_pure(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    PureExtractor::new().extract(request)
}

#[cfg(all(not(feature = "pure"), feature = "go"))]
fn extract_pure(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    GoExtractor::new().extract(request)
}

#[cfg(not(any(feature = "pure", feature = "go")))]
const fn extract_pure(_request: &ExtractRequest) -> Result<Schema, ExtractError> {
    Err(ExtractError::NoBackend)
}

#[cfg(feature = "go")]
fn extract_go(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    GoExtractor::new().extract(request)
}

#[cfg(not(feature = "go"))]
const fn extract_go(_request: &ExtractRequest) -> Result<Schema, ExtractError> {
    Err(ExtractError::NoBackend)
}
