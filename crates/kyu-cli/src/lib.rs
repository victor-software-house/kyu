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
    collections::BTreeSet,
    env, fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use cli::{CheckArgs, Cli, Command, GenerateArgs};
use ctl_core::{
    App,
    prelude::{Document, Present, doc},
    shell::{self, Script},
};
use kyu_config::{
    Backend, CallerScope, Config, ConfigError, DiscoveredConfig, EnvPolicy, TargetSpec, discover,
};
use kyu_emit::emit_schema;
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::Extractor as _;
#[cfg(feature = "go")]
use kyu_extract::GoExtractor;
#[cfg(feature = "pure")]
use kyu_extract::PureExtractor;
use kyu_extract::{ExtractError, ExtractRequest};
use kyu_ir::{DiagnosticEntry, Schema};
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
    /// Required `--schema` path (or `[[targets]]`) was omitted.
    #[error("no schema given; pass `--schema <PATH>` or configure `[[targets]]`")]
    MissingSchema,
    /// Required `--out` path was omitted.
    #[error("no output path given; pass `--out <PATH>`")]
    MissingOutput,
    /// One or more generated Rust files are missing or differ from the schema
    /// output.
    #[error("generated module(s) out of date: {paths}; run `kyu generate`")]
    Drift {
        /// Comma-separated backtick-quoted paths of missing or stale modules.
        paths: String,
    },
    /// Two configured targets resolved to the same output path.
    #[error("duplicate target output path `{path}`")]
    DuplicateTargetOutput {
        /// Colliding output file path.
        path: String,
    },
    /// A target configured a `package` filter before package filtering is
    /// wired.
    #[error("target `package` filter `{package}` for `{schema}` is not yet supported")]
    UnsupportedPackageFilter {
        /// Schema path from the target entry.
        schema: String,
        /// Configured `CUE` package name.
        package: String,
    },
    /// Schema input points to a directory rather than a single `.cue` file.
    #[error("directory schema input `{path}` is not yet supported; pass a `.cue` file")]
    DirectorySchemaUnsupported {
        /// Directory path passed as schema input.
        path: String,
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
    /// Non-fatal diagnostics recorded during schema extraction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<DiagnosticEntry>,
}

impl Present for SummaryReport {
    fn present(&self) -> Document {
        let verb = self.command;
        let output = &self.output;
        let ir_version = self.ir_version.to_string();
        let bytes = self.bytes.to_string();
        let diagnostics = &self.diagnostics;
        doc! {
            p {
                code("kyu") " " strong(verb) " " code(output)
                " (ir_version=" code(ir_version) ", " code(bytes) " bytes)"
            }
            @if !diagnostics.is_empty() {
                ul {
                    @for diag in diagnostics {
                        li {
                            code(&diag.code) ": " (diag.message.as_str())
                        }
                    }
                }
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

/// Executes a parsed [`Cli`] command in the current working directory.
///
/// # Errors
///
/// Returns an error if config discovery, reading inputs, extracting `CUE`,
/// emitting Rust, writing or comparing outputs, or generating completions
/// fails.
pub fn execute(cli: Cli) -> anyhow::Result<Report> {
    let cwd = env::current_dir().map_err(|source| CliError::ReadFile {
        path: String::from("."),
        source,
    })?;
    execute_in(cli, &cwd)
}

/// Executes a parsed [`Cli`] command with `base_dir` for config discovery and
/// relative target paths.
///
/// # Errors
///
/// Returns an error if config discovery, reading inputs, extracting `CUE`,
/// emitting Rust, writing or comparing outputs, or generating completions
/// fails.
pub fn execute_in(cli: Cli, base_dir: &Path) -> anyhow::Result<Report> {
    match cli.command {
        Command::Generate(args) => {
            let loaded = discover(
                CallerScope::Cli,
                base_dir,
                cli.config.as_deref(),
                EnvPolicy::Include,
            )?;
            let summary = run_generate(&args, &loaded, base_dir)?;
            Ok(Report::Summary(summary))
        }
        Command::Check(args) => {
            let loaded = discover(
                CallerScope::Cli,
                base_dir,
                cli.config.as_deref(),
                EnvPolicy::Include,
            )?;
            let summary = run_check(&args, &loaded, base_dir)?;
            Ok(Report::Summary(summary))
        }
        Command::Ir(args) => {
            let loaded = discover(
                CallerScope::Cli,
                base_dir,
                cli.config.as_deref(),
                EnvPolicy::Include,
            )?;
            let schema_path = base_dir.join(&args.schema);
            let schema = load_schema(&schema_path, loaded.explicit_backend)?;
            Ok(Report::Ir(schema))
        }
        Command::Completion(cmd) => Ok(Report::Script(cmd.script("kyu")?)),
    }
}

#[derive(Clone, Copy)]
enum TargetOp {
    Generate,
    Check,
}

fn run_generate(
    args: &GenerateArgs,
    loaded: &DiscoveredConfig,
    base_dir: &Path,
) -> Result<SummaryReport, CliError> {
    let pairs = resolve_target_pairs(
        args.schema.as_deref(),
        args.out.as_deref(),
        &loaded.config,
        base_dir,
    )?;
    run_target_pairs(TargetOp::Generate, &pairs, loaded)
}

fn run_check(
    args: &CheckArgs,
    loaded: &DiscoveredConfig,
    base_dir: &Path,
) -> Result<SummaryReport, CliError> {
    let pairs = resolve_target_pairs(
        args.schema.as_deref(),
        args.out.as_deref(),
        &loaded.config,
        base_dir,
    )?;
    run_target_pairs(TargetOp::Check, &pairs, loaded)
}

fn resolve_target_pairs(
    schema: Option<&Path>,
    out: Option<&Path>,
    config: &Config,
    base_dir: &Path,
) -> Result<Vec<(PathBuf, PathBuf)>, CliError> {
    match (schema, out) {
        (Some(schema_path), Some(out_path)) => {
            Ok(vec![(base_dir.join(schema_path), base_dir.join(out_path))])
        }
        (Some(_), None) => Err(CliError::MissingOutput),
        (None, None) if !config.targets.is_empty() => {
            let mut seen_outputs = BTreeSet::new();
            config
                .targets
                .iter()
                .map(|target| resolve_configured_target(target, base_dir, &mut seen_outputs))
                .collect()
        }
        (None, _) => Err(CliError::MissingSchema),
    }
}

fn resolve_configured_target(
    target: &TargetSpec,
    base_dir: &Path,
    seen_outputs: &mut BTreeSet<PathBuf>,
) -> Result<(PathBuf, PathBuf), CliError> {
    target.package.as_deref().map_or_else(
        || {
            let schema_path = base_dir.join(&target.schema);
            let stem = schema_path
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("generated");
            let out_path = base_dir.join(&target.out_dir).join(format!("{stem}.rs"));
            seen_outputs
                .insert(out_path.clone())
                .then_some((schema_path, out_path.clone()))
                .ok_or_else(|| CliError::DuplicateTargetOutput {
                    path: out_path.display().to_string(),
                })
        },
        |package| {
            Err(CliError::UnsupportedPackageFilter {
                schema: target.schema.clone(),
                package: package.to_owned(),
            })
        },
    )
}

fn run_target_pairs(
    op: TargetOp,
    pairs: &[(PathBuf, PathBuf)],
    loaded: &DiscoveredConfig,
) -> Result<SummaryReport, CliError> {
    let mut total_bytes = 0usize;
    let mut ir_version = kyu_ir::IR_VERSION;
    let mut diagnostics = Vec::new();
    let mut drifted = Vec::new();
    let mut last_output = String::new();

    for (schema_path, out_path) in pairs {
        let schema = load_schema(schema_path, loaded.explicit_backend)?;
        ir_version = schema.ir_version;
        let emitted = emit_schema(&schema, &loaded.config)?;
        match op {
            TargetOp::Generate => write_output(out_path, &emitted.source)?,
            TargetOp::Check => {
                if !is_output_fresh(out_path, &emitted.source)? {
                    drifted.push(format!("`{}`", out_path.display()));
                }
            }
        }
        total_bytes = total_bytes.saturating_add(emitted.source.len());
        diagnostics.extend(schema.diagnostics);
        last_output = out_path.display().to_string();
    }

    if !drifted.is_empty() {
        return Err(CliError::Drift {
            paths: drifted.join(", "),
        });
    }

    let command = match op {
        TargetOp::Generate => "generate",
        TargetOp::Check => "check",
    };
    Ok(SummaryReport {
        command,
        output: last_output,
        ir_version,
        bytes: total_bytes,
        diagnostics,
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

fn is_output_fresh(path: &Path, expected: &str) -> Result<bool, CliError> {
    match fs::read_to_string(path) {
        Ok(existing) => Ok(existing == expected),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(source) => Err(CliError::ReadFile {
            path: path.display().to_string(),
            source,
        }),
    }
}

fn load_schema(path: &Path, explicit_backend: Option<Backend>) -> Result<Schema, CliError> {
    if path.is_dir() {
        return Err(CliError::DirectorySchemaUnsupported {
            path: path.display().to_string(),
        });
    }
    let raw = fs::read_to_string(path).map_err(|source| CliError::ReadFile {
        path: path.display().to_string(),
        source,
    })?;
    let request = ExtractRequest::from_source(path.display().to_string(), raw);
    extract_request(&request, explicit_backend).map_err(CliError::from)
}

fn extract_request(
    request: &ExtractRequest,
    explicit_backend: Option<Backend>,
) -> Result<Schema, ExtractError> {
    match explicit_backend {
        Some(Backend::Pure) => extract_pure(request),
        Some(Backend::Go) => extract_go(request),
        None => extract_default(request),
    }
}

#[cfg(feature = "pure")]
fn extract_default(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    extract_pure(request)
}

#[cfg(all(not(feature = "pure"), feature = "go"))]
fn extract_default(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    extract_go(request)
}

#[cfg(not(any(feature = "pure", feature = "go")))]
const fn extract_default(_request: &ExtractRequest) -> Result<Schema, ExtractError> {
    Err(ExtractError::NoBackend)
}

#[cfg(feature = "pure")]
fn extract_pure(request: &ExtractRequest) -> Result<Schema, ExtractError> {
    PureExtractor::new().extract(request)
}

#[cfg(not(feature = "pure"))]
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
