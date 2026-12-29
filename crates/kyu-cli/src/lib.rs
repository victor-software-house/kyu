//! CLI library backing the `kyu` binary.
//!
//! `kyu-cli` runs [`ctl_core::App`] with `KYU_*` env vars.
//! It serves `kyu skill`, `kyu describe`, shell completions, and `JSON` output.
//!
//! ## Cargo features
//!
//! - `pure` *(default)*: pure-Rust `CUE` frontend (`kyu-pure`).
//! - `go` *(default)*: source-built Go `CUE` frontend (`kyu-go`).
//! - `vet` *(default)*: round-trip `cue vet` checks (enables `go`).
//! - `bok` *(default)*: `bok` preset derives.
//! - `garde` *(default)*: `garde` check derives.
//! - `newtype-validation` *(default)*: zero-dep `TryFrom` wrappers.
//! - `schemars` *(default)*: `schemars::JsonSchema` derives.
//! - `diagnostics` *(default)*: source-span errors via `ctl-core`.
//! - `cue-config` *(default)*: `.cue` config files.
//! - `yaml-config` *(default)*: `.yaml` config files.
//! - `json-config` *(default)*: `.json` config files.

#![cfg_attr(docsrs, feature(doc_cfg))]

/// Command-line argument definitions.
pub mod cli;
mod error;
/// Progressive `SKILL.md` declaration and command metadata.
pub mod skill;

use std::{
    collections::BTreeSet,
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use cli::{CheckArgs, Cli, Command, GenerateArgs};
use ctl_core::{
    App,
    prelude::{Document, Present, doc},
    shell::{self, Script},
};
pub use error::CliError;
use kyu_config::{
    Backend, CallerScope, Config, CueConfigEvaluator, DiscoveredConfig, EnvPolicy, TargetSpec,
    discover_with_cue,
};
use kyu_emit::emit_schema;
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::Extractor as _;
#[cfg(feature = "go")]
use kyu_extract::GoExtractor;
#[cfg(feature = "pure")]
use kyu_extract::PureExtractor;
use kyu_extract::{ExtractError, ExtractRequest, eval_cue_config};
use kyu_ir::{DiagnosticEntry, Schema};
use serde::Serialize;

struct ExtractCueEvaluator;

impl CueConfigEvaluator for ExtractCueEvaluator {
    fn eval_cue_to_json(&self, path: &Path, raw: &str) -> Result<String, String> {
        eval_cue_config(&path.display().to_string(), raw).map_err(|err| err.to_string())
    }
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
        let ir_version = self.ir_version;
        let bytes = self.bytes;
        let diagnostics = &self.diagnostics;
        doc! {
            p {
                code("kyu") " " strong(verb) " " code(output)
                " (ir_version=" code { #(ir_version) } ", " code { #(bytes) } " bytes)"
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
                let version = schema.ir_version;
                let cue_version = &schema.cue_version;
                let roots = schema.roots.len();
                let diagnostics = schema.diagnostics.len();
                doc! {
                    p {
                        code("kyu ir") " version=" code { #(version) }
                        " cue=" code(cue_version)
                        " roots=" code { #(roots) }
                        " diagnostics=" code { #(diagnostics) }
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
            let loaded = discover_with_cue(
                CallerScope::Cli,
                base_dir,
                cli.config.as_deref(),
                EnvPolicy::Include,
                Some(&ExtractCueEvaluator),
            )?;
            let summary = run_generate(&args, &loaded, base_dir)?;
            Ok(Report::Summary(summary))
        }
        Command::Check(args) => {
            let loaded = discover_with_cue(
                CallerScope::Cli,
                base_dir,
                cli.config.as_deref(),
                EnvPolicy::Include,
                Some(&ExtractCueEvaluator),
            )?;
            let summary = run_check(&args, &loaded, base_dir)?;
            Ok(Report::Summary(summary))
        }
        Command::Ir(args) => {
            let loaded = discover_with_cue(
                CallerScope::Cli,
                base_dir,
                cli.config.as_deref(),
                EnvPolicy::Include,
                Some(&ExtractCueEvaluator),
            )?;
            let schema_path = base_dir.join(&args.schema);
            let schema = load_schema(&schema_path, None, loaded.explicit_backend)?;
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

struct ResolvedTarget {
    schema: PathBuf,
    output: PathBuf,
    package: Option<String>,
}

fn run_generate(
    args: &GenerateArgs,
    loaded: &DiscoveredConfig,
    base_dir: &Path,
) -> Result<SummaryReport, CliError> {
    let targets = resolve_targets(
        args.schema.as_deref(),
        args.out.as_deref(),
        &loaded.config,
        loaded.explicit_backend,
        base_dir,
    )?;
    run_targets(TargetOp::Generate, &targets, loaded)
}

fn run_check(
    args: &CheckArgs,
    loaded: &DiscoveredConfig,
    base_dir: &Path,
) -> Result<SummaryReport, CliError> {
    let targets = resolve_targets(
        args.schema.as_deref(),
        args.out.as_deref(),
        &loaded.config,
        loaded.explicit_backend,
        base_dir,
    )?;
    run_targets(TargetOp::Check, &targets, loaded)
}

fn resolve_targets(
    schema: Option<&Path>,
    out: Option<&Path>,
    config: &Config,
    explicit_backend: Option<Backend>,
    base_dir: &Path,
) -> Result<Vec<ResolvedTarget>, CliError> {
    match (schema, out) {
        (Some(schema_path), Some(out_path)) => Ok(vec![ResolvedTarget {
            schema: base_dir.join(schema_path),
            output: base_dir.join(out_path),
            package: None,
        }]),
        (Some(_), None) => Err(CliError::MissingOutput),
        (None, None) if !config.targets.is_empty() => {
            let mut seen_outputs = BTreeSet::new();
            config
                .targets
                .iter()
                .map(|target| {
                    resolve_configured_target(target, explicit_backend, base_dir, &mut seen_outputs)
                })
                .collect()
        }
        (None, _) => Err(CliError::MissingSchema),
    }
}

fn resolve_configured_target(
    target: &TargetSpec,
    explicit_backend: Option<Backend>,
    base_dir: &Path,
    seen_outputs: &mut BTreeSet<PathBuf>,
) -> Result<ResolvedTarget, CliError> {
    if let Some(package) = target.package.as_deref()
        && !matches!(explicit_backend, Some(Backend::Go))
    {
        return Err(CliError::UnsupportedPackageFilter {
            schema: target.schema.clone(),
            package: package.to_owned(),
        });
    }
    let schema_path = base_dir.join(&target.schema);
    let stem = schema_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("generated");
    let out_path = base_dir.join(&target.out_dir).join(format!("{stem}.rs"));
    seen_outputs
        .insert(out_path.clone())
        .then(|| ResolvedTarget {
            schema: schema_path,
            output: out_path.clone(),
            package: target.package.clone(),
        })
        .ok_or_else(|| CliError::DuplicateTargetOutput {
            path: out_path.display().to_string(),
        })
}

fn run_targets(
    op: TargetOp,
    targets: &[ResolvedTarget],
    loaded: &DiscoveredConfig,
) -> Result<SummaryReport, CliError> {
    let mut total_bytes = 0usize;
    let mut ir_version = kyu_ir::IR_VERSION;
    let mut diagnostics = Vec::new();
    let mut drifted = Vec::new();
    let mut last_output = String::new();

    for target in targets {
        let schema = load_schema(
            &target.schema,
            target.package.as_deref(),
            loaded.explicit_backend,
        )?;
        ir_version = schema.ir_version;
        let emitted = emit_schema(&schema, &loaded.config)?;
        match op {
            TargetOp::Generate => write_output(&target.output, &emitted.source)?,
            TargetOp::Check => {
                if !is_output_fresh(&target.output, &emitted.source)? {
                    drifted.push(format!("`{}`", target.output.display()));
                }
            }
        }
        total_bytes = total_bytes.saturating_add(emitted.source.len());
        diagnostics.extend(schema.diagnostics);
        last_output = target.output.display().to_string();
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

fn load_schema(
    path: &Path,
    package: Option<&str>,
    explicit_backend: Option<Backend>,
) -> Result<Schema, CliError> {
    match (path.is_dir(), package, explicit_backend) {
        (true, pkg, Some(Backend::Go)) => {
            let request = ExtractRequest::from_dir(path, pkg.map(str::to_owned));
            extract_go(&request).map_err(CliError::from)
        }
        (true, _, _) => Err(CliError::DirectorySchemaUnsupported {
            path: path.display().to_string(),
        }),
        (false, Some(pkg), _) => Err(CliError::UnsupportedPackageFilter {
            schema: path.display().to_string(),
            package: pkg.to_owned(),
        }),
        (false, None, backend) => {
            let raw = fs::read_to_string(path).map_err(|source| CliError::ReadFile {
                path: path.display().to_string(),
                source,
            })?;
            let request = ExtractRequest::from_source(path.display().to_string(), raw);
            extract_request(&request, backend).map_err(CliError::from)
        }
    }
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
