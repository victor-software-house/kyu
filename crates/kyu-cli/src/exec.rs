//! Command execution logic for `generate`, `check`, `vet`, `ir dump`, and
//! `schema export`.

use std::{
    collections::BTreeSet,
    fs,
    io::{Error as IoError, ErrorKind},
    path::{Path, PathBuf},
};

use kyu_config::{
    Backend, CallerScope, Config, CueConfigEvaluator, DiscoveredConfig, EnvPolicy, Layout,
    TargetSpec, discover_with_cue,
};
use kyu_emit::{EmittedModule, emit, emit_schema};
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::Extractor as _;
#[cfg(feature = "go")]
use kyu_extract::GoExtractor;
#[cfg(feature = "pure")]
use kyu_extract::PureExtractor;
#[cfg(feature = "vet")]
use kyu_extract::VetRequest;
use kyu_extract::{ExtractError, ExtractRequest, eval_cue_config};
use kyu_ir::{DiagnosticEntry, Schema};

use crate::{
    CliError, Report, SchemaExportReport, SummaryReport, VetReport,
    cli::{
        Command, EmitOverrides, IrAction, IrDumpArgs, SchemaAction, SchemaExportArgs, SchemaTarget,
        VetArgs,
    },
    init,
};

struct ExtractCueEvaluator;

impl CueConfigEvaluator for ExtractCueEvaluator {
    fn eval_cue_to_json(&self, path: &Path, raw: &str) -> Result<String, String> {
        eval_cue_config(&path.display().to_string(), raw).map_err(|err| err.to_string())
    }
}

pub(crate) fn execute_cli_command(
    command: Command,
    explicit_config: Option<&Path>,
    base_dir: &Path,
) -> Result<Report, CliError> {
    match command {
        Command::Generate(args) => {
            let loaded = discover_cli_config(base_dir, explicit_config)?;
            Ok(Report::Summary(run_emit_op(
                TargetOp::Generate,
                &args,
                &loaded,
                base_dir,
            )?))
        }
        Command::Check(args) => {
            let loaded = discover_cli_config(base_dir, explicit_config)?;
            Ok(Report::Summary(run_emit_op(
                TargetOp::Check,
                &args,
                &loaded,
                base_dir,
            )?))
        }
        Command::Vet(args) => Ok(Report::Vet(run_vet(&args, base_dir)?)),
        Command::Ir(cmd) => match cmd.action {
            IrAction::Dump(args) => {
                let loaded = discover_cli_config(base_dir, explicit_config)?;
                Ok(Report::Ir(run_ir_dump(&args, &loaded, base_dir)?))
            }
        },
        Command::Schema(cmd) => match cmd.action {
            SchemaAction::Export(args) => run_schema_export(&args, base_dir),
        },
        Command::Init(args) => Ok(Report::Init(init::run_init(&args, base_dir)?)),
        Command::Completion(_) => Err(CliError::MissingSchema),
    }
}

fn discover_cli_config(
    base_dir: &Path,
    explicit_config: Option<&Path>,
) -> Result<DiscoveredConfig, CliError> {
    discover_with_cue(
        CallerScope::Cli,
        base_dir,
        explicit_config,
        EnvPolicy::Include,
        Some(&ExtractCueEvaluator),
    )
    .map_err(CliError::from)
}

#[derive(Clone, Copy)]
enum TargetOp {
    Generate,
    Check,
}

enum TargetOutput {
    SingleFile(PathBuf),
    Directory(PathBuf),
}

struct ResolvedTarget {
    schema: PathBuf,
    output: TargetOutput,
    package: Option<String>,
}

fn run_emit_op(
    op: TargetOp,
    args: &EmitOverrides,
    loaded: &DiscoveredConfig,
    base_dir: &Path,
) -> Result<SummaryReport, CliError> {
    let mut config = loaded.config.clone();
    args.apply_to(&mut config);
    let explicit_backend = args.backend.map(Backend::from).or(loaded.explicit_backend);

    let targets = resolve_targets(args, &config, explicit_backend, base_dir)?;
    run_targets(op, &targets, &config, explicit_backend)
}

fn resolve_targets(
    args: &EmitOverrides,
    config: &Config,
    explicit_backend: Option<Backend>,
    base_dir: &Path,
) -> Result<Vec<ResolvedTarget>, CliError> {
    match (args.schema.as_deref(), args.out.as_deref()) {
        (Some(schema_path), Some(out_path)) => {
            let full_out = base_dir.join(out_path);
            let output = if is_single_rs_file(out_path, config.layout) {
                TargetOutput::SingleFile(full_out)
            } else {
                TargetOutput::Directory(full_out)
            };
            Ok(vec![ResolvedTarget {
                schema: base_dir.join(schema_path),
                output,
                package: args.package.clone(),
            }])
        }
        (Some(_), None) => Err(CliError::MissingOutput),
        (None, None) if !config.targets.is_empty() => config
            .targets
            .iter()
            .map(|target| resolve_configured_target(target, explicit_backend, base_dir))
            .collect(),
        (None, _) => Err(CliError::MissingSchema),
    }
}

fn is_single_rs_file(out_path: &Path, layout: Layout) -> bool {
    out_path.extension().is_some_and(|ext| ext == "rs")
        && matches!(layout, Layout::SingleFile | Layout::ModulePerPkg)
}

fn resolve_configured_target(
    target: &TargetSpec,
    explicit_backend: Option<Backend>,
    base_dir: &Path,
) -> Result<ResolvedTarget, CliError> {
    if let Some(package) = target.package.as_deref()
        && !matches!(explicit_backend, Some(Backend::Go))
    {
        return Err(CliError::UnsupportedPackageFilter {
            schema: target.schema.clone(),
            package: package.to_owned(),
        });
    }
    Ok(ResolvedTarget {
        schema: base_dir.join(&target.schema),
        output: TargetOutput::Directory(base_dir.join(&target.out_dir)),
        package: target.package.clone(),
    })
}

fn run_targets(
    op: TargetOp,
    targets: &[ResolvedTarget],
    config: &Config,
    explicit_backend: Option<Backend>,
) -> Result<SummaryReport, CliError> {
    let mut total_bytes = 0usize;
    let mut ir_version = kyu_ir::IR_VERSION;
    let mut diagnostics = Vec::new();
    let mut drifted = Vec::new();
    let mut seen_outputs = BTreeSet::new();
    let mut outputs = Vec::new();

    for target in targets {
        let schema = load_schema(&target.schema, target.package.as_deref(), explicit_backend)?;
        ir_version = schema.ir_version;
        let modules = emit_target_modules(&schema, target, config, &mut diagnostics)?;
        diagnostics.extend(schema.diagnostics);

        for (dest, source) in modules {
            if !seen_outputs.insert(dest.clone()) {
                return Err(CliError::DuplicateTargetOutput {
                    path: dest.display().to_string(),
                });
            }
            match op {
                TargetOp::Generate => write_output(&dest, &source)?,
                TargetOp::Check => {
                    if !is_output_fresh(&dest, &source)? {
                        drifted.push(format!("`{}`", dest.display()));
                    }
                }
            }
            total_bytes = total_bytes.saturating_add(source.len());
            outputs.push(dest.display().to_string());
        }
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
    let output = outputs.last().cloned().unwrap_or_default();
    Ok(SummaryReport {
        command,
        output,
        outputs,
        ir_version,
        bytes: total_bytes,
        diagnostics,
    })
}

fn emit_target_modules(
    schema: &Schema,
    target: &ResolvedTarget,
    config: &Config,
    diagnostics: &mut Vec<DiagnosticEntry>,
) -> Result<Vec<(PathBuf, String)>, CliError> {
    match &target.output {
        TargetOutput::SingleFile(path) => {
            let emitted = emit_schema(schema, config)?;
            Ok(vec![(path.clone(), emitted.source)])
        }
        TargetOutput::Directory(out_dir) => {
            let emitted = emit(schema, config)?;
            diagnostics.extend(emitted.diagnostics);
            let mapped = emitted
                .modules
                .into_iter()
                .map(|EmittedModule { path, source }| (out_dir.join(path), source))
                .collect();
            Ok(mapped)
        }
    }
}

fn run_ir_dump(
    args: &IrDumpArgs,
    loaded: &DiscoveredConfig,
    base_dir: &Path,
) -> Result<Schema, CliError> {
    let schema_path = base_dir.join(&args.schema);
    let backend = args.backend.map(Backend::from).or(loaded.explicit_backend);
    load_schema(&schema_path, args.package.as_deref(), backend)
}

fn run_schema_export(args: &SchemaExportArgs, base_dir: &Path) -> Result<Report, CliError> {
    let (schema_label, schema) = match args.target {
        SchemaTarget::Config => ("config", schemars::schema_for!(Config)),
        SchemaTarget::Ir => ("ir", schemars::schema_for!(Schema)),
    };
    let value = serde_json::to_value(&schema).map_err(|err| CliError::WriteFile {
        path: String::from("<stdout>"),
        source: IoError::other(err),
    })?;
    if let Some(ref out_rel) = args.out {
        let dest = base_dir.join(out_rel);
        let mut rendered =
            serde_json::to_string_pretty(&value).map_err(|err| CliError::WriteFile {
                path: dest.display().to_string(),
                source: IoError::other(err),
            })?;
        rendered.push('\n');
        write_output(&dest, &rendered)?;
        Ok(Report::SchemaFile(SchemaExportReport {
            target: schema_label,
            output: dest.display().to_string(),
            bytes: rendered.len(),
        }))
    } else {
        Ok(Report::SchemaJson(value))
    }
}

#[cfg(feature = "vet")]
fn run_vet(args: &VetArgs, base_dir: &Path) -> Result<VetReport, CliError> {
    let schema_path = base_dir.join(&args.schema);
    let inline_schema = if schema_path.is_dir() {
        None
    } else {
        Some(
            fs::read_to_string(&schema_path).map_err(|source| CliError::ReadFile {
                path: schema_path.display().to_string(),
                source,
            })?,
        )
    };
    let extractor = GoExtractor::new();
    let mut verified = Vec::with_capacity(args.payloads.len());

    for rel_payload in &args.payloads {
        let payload_path = base_dir.join(rel_payload);
        let payload_bytes = fs::read(&payload_path).map_err(|source| CliError::ReadFile {
            path: payload_path.display().to_string(),
            source,
        })?;
        let mut req = match &inline_schema {
            Some(src) => VetRequest::from_source(
                schema_path.display().to_string(),
                src.clone(),
                payload_bytes,
            ),
            None => VetRequest::new(schema_path.display().to_string(), payload_bytes),
        };
        if let Some(ref def) = args.def {
            req = req.with_definition(def.clone());
        }
        extractor.vet(&req).map_err(|err| CliError::VetFailed {
            payload: payload_path.display().to_string(),
            schema: schema_path.display().to_string(),
            detail: err.to_string(),
            span: err.span().cloned(),
        })?;
        verified.push(payload_path.display().to_string());
    }

    Ok(VetReport {
        schema: schema_path.display().to_string(),
        definition: args.def.clone(),
        verified,
    })
}

#[cfg(not(feature = "vet"))]
fn run_vet(_args: &VetArgs, _base_dir: &Path) -> Result<VetReport, CliError> {
    Err(CliError::FeatureDisabled { feature: "vet" })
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
