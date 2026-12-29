//! Opt-in `build.rs` helper that writes Rust modules into `OUT_DIR`.
//!
//! Prefer `kyu::codegen` or `kyu::cue_include!` when you can.
//! Turn on `build-rs` when you need `OUT_DIR` files (`include!`).
//!
//! Rerun tracking watches the schema, discovered config files, `Cargo.toml`
//! manifests, and existing `.config/` directories. Root directories are not
//! added directly because Cargo scans `cargo:rerun-if-changed` directories
//! recursively (which would include `target/` and unrelated sources). When
//! adding a new root-level config file, pass [`GeneratorBuilder::config_file`]
//! or rerun the build script.

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Component, Path, PathBuf},
};

use kyu_config::{
    Backend, CallerScope, Config, CueConfigEvaluator, EnvPolicy, Layout, Preset, ValidationMode,
    discover_with_cue,
};
use kyu_emit::emit;
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::Extractor as _;
#[cfg(feature = "go")]
use kyu_extract::GoExtractor;
#[cfg(feature = "pure")]
use kyu_extract::PureExtractor;
use kyu_extract::{ExtractRequest, eval_cue_config};
use kyu_ir::{DiagnosticEntry, Schema};

use crate::Error;

struct ExtractCueEvaluator;

impl CueConfigEvaluator for ExtractCueEvaluator {
    fn eval_cue_to_json(&self, path: &Path, raw: &str) -> Result<String, String> {
        eval_cue_config(&path.display().to_string(), raw).map_err(|err| err.to_string())
    }
}

/// Env vars tracked for `build.rs` rebuilds.
const RERUN_ENV_VARS: &[&str] = &[
    "KYU_BACKEND",
    "KYU_PRESET",
    "KYU_LAYOUT",
    "KYU_VIS",
    "KYU_CLOSED_STRUCTS",
    "KYU_OPEN_STRUCTS",
    "KYU_INT_DEFAULT",
    "KYU_STRING_TYPE",
    "KYU_BYTES_TYPE",
    "KYU_LIST_TYPE",
    "KYU_BOOL_MODE",
    "KYU_RECURSIVE",
    "KYU_NON_EXHAUSTIVE",
    "KYU_NULLABLE_OPTIONAL",
    "KYU_VALIDATION",
    "KYU_SCHEMARS",
    "KYU_EMIT_DOCS",
    "KYU_EMIT_DEFAULTS",
    "KYU_UNSUPPORTED_RULE",
];

/// Files and env vars recorded by [`Generator::generate_in`] and
/// [`Generator::generate`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildReport {
    /// Files written into `OUT_DIR`.
    pub written: Vec<PathBuf>,
    /// Files printed as `cargo:rerun-if-changed`.
    pub rerun_files: Vec<PathBuf>,
    /// Env vars printed as `cargo:rerun-if-env-changed`.
    pub rerun_envs: Vec<&'static str>,
    /// Non-fatal diagnostics from schema read and code gen.
    pub diagnostics: Vec<DiagnosticEntry>,
}

/// Marker for an unset required builder slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unset;

/// Marker storing a set relative path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPath(PathBuf);

/// Destination layout inside `OUT_DIR`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildOutput {
    /// Single Rust file inside `OUT_DIR` (for example `service.rs`).
    SingleFile(PathBuf),
    /// Subdirectory inside `OUT_DIR` for multi-file layouts.
    Directory(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BuildOverrides {
    config_file: Option<PathBuf>,
    base_config: Option<Config>,
    package: Option<String>,
    backend: Option<Backend>,
    preset: Option<Preset>,
    validation: Option<ValidationMode>,
    layout: Option<Layout>,
    schemars: bool,
}

/// Cargo `build.rs` code generator built via [`Generator::builder`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generator {
    /// Relative `.cue` schema file or directory under `CARGO_MANIFEST_DIR`.
    pub schema: PathBuf,
    /// Relative destination file or directory under `OUT_DIR`.
    pub output: BuildOutput,
    overrides: BuildOverrides,
}

/// Typestate builder for [`Generator`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratorBuilder<S = Unset, O = Unset> {
    schema: S,
    output: O,
    overrides: BuildOverrides,
}

impl Generator {
    /// Starts a typestate [`GeneratorBuilder`].
    #[must_use]
    pub fn builder() -> GeneratorBuilder {
        GeneratorBuilder {
            schema: Unset,
            output: Unset,
            overrides: BuildOverrides::default(),
        }
    }

    /// Runs codegen using `CARGO_MANIFEST_DIR` and `OUT_DIR` and prints
    /// `cargo:rerun-if-changed` and `cargo:rerun-if-env-changed` directives.
    ///
    /// # Errors
    ///
    /// Returns [`enum@Error`] when Cargo env vars are missing, paths escape the
    /// manifest or `OUT_DIR`, discovery fails, or schema extraction/emission
    /// fails.
    pub fn generate(&self) -> Result<BuildReport, Error> {
        let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .ok_or_else(|| Error::InvalidTarget {
                detail: String::from("`kyu::build_rs` requires `CARGO_MANIFEST_DIR` to be set"),
            })?;
        let out_dir =
            env::var_os("OUT_DIR")
                .map(PathBuf::from)
                .ok_or_else(|| Error::InvalidTarget {
                    detail: String::from("`kyu::build_rs` requires `OUT_DIR` to be set"),
                })?;
        let report = self.generate_in(&manifest_dir, &out_dir)?;
        for path in &report.rerun_files {
            println!("cargo:rerun-if-changed={}", path.display());
        }
        for key in &report.rerun_envs {
            println!("cargo:rerun-if-env-changed={key}");
        }
        for diag in &report.diagnostics {
            println!("cargo:warning=kyu {}: {}", diag.code, diag.message);
        }
        Ok(report)
    }

    /// Runs codegen against explicit `manifest_dir` and `out_dir` without
    /// emitting Cargo stdout directives (useful in tests and custom wrappers).
    ///
    /// # Errors
    ///
    /// Returns [`enum@Error`] on escaping paths, config discovery failures,
    /// extraction/emission failures, or filesystem errors.
    pub fn generate_in(&self, manifest_dir: &Path, out_dir: &Path) -> Result<BuildReport, Error> {
        let schema_path = resolve_safe_relative(manifest_dir, &self.schema)?;
        let explicit_cfg = self
            .overrides
            .config_file
            .as_deref()
            .map(|rel| resolve_safe_relative(manifest_dir, rel))
            .transpose()?;

        let mut rerun_set = BTreeSet::new();
        rerun_set.insert(schema_path.clone());

        let (mut config, explicit_backend) = if let Some(cfg) = &self.overrides.base_config {
            (cfg.clone(), Some(cfg.backend))
        } else {
            let discovered = discover_with_cue(
                CallerScope::InCode,
                manifest_dir,
                explicit_cfg.as_deref(),
                EnvPolicy::Include,
                Some(&ExtractCueEvaluator),
            )?;
            if explicit_cfg.is_none() {
                track_config_search_dirs(manifest_dir, &discovered.watched_paths, &mut rerun_set);
            }
            rerun_set.extend(discovered.watched_paths);
            (discovered.config, discovered.explicit_backend)
        };
        apply_overrides(&mut config, &self.overrides);

        let backend = self.overrides.backend.or(explicit_backend);
        if matches!(self.output, BuildOutput::SingleFile(_)) {
            config.layout = Layout::SingleFile;
        }
        let schema = load_schema(&schema_path, self.overrides.package.as_deref(), backend)?;
        let emitted = emit(&schema, &config)?;
        let mut diagnostics = schema.diagnostics;
        diagnostics.extend(emitted.diagnostics);

        let written = match &self.output {
            BuildOutput::SingleFile(rel_file) => {
                let dest = resolve_safe_relative(out_dir, rel_file)?;
                let module = emitted
                    .modules
                    .first()
                    .ok_or_else(|| Error::InvalidTarget {
                        detail: String::from("emitter produced no module for single-file output"),
                    })?;
                write_file(&dest, &module.source)?;
                vec![dest]
            }
            BuildOutput::Directory(rel_dir) => {
                let base = resolve_safe_relative(out_dir, rel_dir)?;
                let mut paths = Vec::with_capacity(emitted.modules.len());
                for module in &emitted.modules {
                    let dest = base.join(&module.path);
                    write_file(&dest, &module.source)?;
                    paths.push(dest);
                }
                paths
            }
        };

        Ok(BuildReport {
            written,
            rerun_files: rerun_set.into_iter().collect(),
            rerun_envs: RERUN_ENV_VARS.to_vec(),
            diagnostics,
        })
    }
}

impl<O> GeneratorBuilder<Unset, O> {
    /// Sets the relative `.cue` schema file or directory under
    /// `CARGO_MANIFEST_DIR`.
    #[must_use]
    pub fn schema(self, schema: impl Into<PathBuf>) -> GeneratorBuilder<SetPath, O> {
        GeneratorBuilder {
            schema: SetPath(schema.into()),
            output: self.output,
            overrides: self.overrides,
        }
    }
}

impl<S> GeneratorBuilder<S, Unset> {
    /// Writes a single generated Rust file relative to `OUT_DIR`.
    #[must_use]
    pub fn out_file(self, rel_file: impl Into<PathBuf>) -> GeneratorBuilder<S, BuildOutput> {
        GeneratorBuilder {
            schema: self.schema,
            output: BuildOutput::SingleFile(rel_file.into()),
            overrides: self.overrides,
        }
    }

    /// Writes generated Rust modules into a subdirectory relative to `OUT_DIR`.
    #[must_use]
    pub fn out_dir(self, rel_dir: impl Into<PathBuf>) -> GeneratorBuilder<S, BuildOutput> {
        GeneratorBuilder {
            schema: self.schema,
            output: BuildOutput::Directory(rel_dir.into()),
            overrides: self.overrides,
        }
    }
}

impl<S, O> GeneratorBuilder<S, O> {
    /// Supplies an explicit base [`Config`], skipping `Cargo.toml` and file
    /// discovery.
    #[must_use]
    pub fn config(mut self, config: Config) -> Self {
        self.overrides.base_config = Some(config);
        self
    }

    /// Pins a config file path under `CARGO_MANIFEST_DIR`.
    #[must_use]
    pub fn config_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.overrides.config_file = Some(path.into());
        self
    }

    /// Sets an optional `CUE` package filter for directory targets.
    #[must_use]
    pub fn package(mut self, package: impl Into<String>) -> Self {
        self.overrides.package = Some(package.into());
        self
    }

    /// Selects the extraction [`Backend`].
    #[must_use]
    pub const fn backend(mut self, backend: Backend) -> Self {
        self.overrides.backend = Some(backend);
        self
    }

    /// Selects the emitter [`Preset`].
    #[must_use]
    pub const fn preset(mut self, preset: Preset) -> Self {
        self.overrides.preset = Some(preset);
        self
    }

    /// Selects the emitter [`ValidationMode`].
    #[must_use]
    pub const fn validation(mut self, validation: ValidationMode) -> Self {
        self.overrides.validation = Some(validation);
        self
    }

    /// Selects the emitter [`Layout`].
    #[must_use]
    pub const fn layout(mut self, layout: Layout) -> Self {
        self.overrides.layout = Some(layout);
        self
    }

    /// Enables `schemars::JsonSchema` derives on emitted types.
    #[must_use]
    pub const fn schemars(mut self) -> Self {
        self.overrides.schemars = true;
        self
    }
}

impl GeneratorBuilder<SetPath, BuildOutput> {
    /// Finalizes the [`Generator`].
    #[must_use]
    pub fn build(self) -> Generator {
        let Self {
            schema: SetPath(schema),
            output,
            overrides,
        } = self;
        Generator {
            schema,
            output,
            overrides,
        }
    }

    /// Builds the [`Generator`] and writes into `OUT_DIR`.
    ///
    /// # Errors
    ///
    /// Returns [`enum@Error`] when [`Generator::generate`] fails.
    pub fn generate(self) -> Result<BuildReport, Error> {
        self.build().generate()
    }

    /// Builds the [`Generator`] and writes against explicit `manifest_dir` and
    /// `out_dir`.
    ///
    /// # Errors
    ///
    /// Returns [`enum@Error`] when [`Generator::generate_in`] fails.
    pub fn generate_in(self, manifest_dir: &Path, out_dir: &Path) -> Result<BuildReport, Error> {
        self.build().generate_in(manifest_dir, out_dir)
    }
}

fn track_config_search_dirs(
    manifest_dir: &Path,
    watched_paths: &[PathBuf],
    rerun_set: &mut BTreeSet<PathBuf>,
) {
    let mut roots = BTreeSet::new();
    roots.insert(manifest_dir.to_path_buf());
    for watched in watched_paths {
        if watched.file_name().is_some_and(|name| name == "Cargo.toml")
            && let Some(parent) = watched.parent()
        {
            roots.insert(parent.to_path_buf());
        }
    }
    for root in roots {
        let dot_config = root.join(".config");
        if dot_config.is_dir() {
            rerun_set.insert(dot_config);
        }
    }
}

fn apply_overrides(config: &mut Config, overrides: &BuildOverrides) {
    if let Some(backend) = overrides.backend {
        config.backend = backend;
    }
    if let Some(preset) = overrides.preset {
        config.preset = preset;
    }
    if let Some(validation) = overrides.validation {
        config.validation = validation;
    }
    if let Some(layout) = overrides.layout {
        config.layout = layout;
    }
    if overrides.schemars {
        config.schemars = true;
    }
}

fn resolve_safe_relative(base: &Path, rel: &Path) -> Result<PathBuf, Error> {
    if rel.as_os_str().is_empty()
        || rel
            .components()
            .any(|comp| !matches!(comp, Component::Normal(_) | Component::CurDir))
    {
        return Err(Error::InvalidPath {
            path: rel.display().to_string(),
        });
    }
    Ok(base.join(rel))
}

fn write_file(dest: &Path, content: &str) -> Result<(), Error> {
    if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: dest.display().to_string(),
            source,
        })?;
    }
    fs::write(dest, content).map_err(|source| Error::Io {
        path: dest.display().to_string(),
        source,
    })
}

fn load_schema(
    path: &Path,
    package: Option<&str>,
    explicit_backend: Option<Backend>,
) -> Result<Schema, Error> {
    match (path.is_dir(), explicit_backend) {
        (true, Some(Backend::Go)) => {
            let req = ExtractRequest::from_dir(path, package.map(str::to_owned));
            extract_go(&req)
        }
        (true, Some(Backend::Pure) | None) if cfg!(feature = "go") => Err(Error::InvalidTarget {
            detail: format!(
                r#"directory schema `{}` requires `backend = "go"`"#,
                path.display()
            ),
        }),
        (true, Some(Backend::Pure) | None) => Err(Error::FeatureDisabled { feature: "go" }),
        (false, backend) => {
            if let Some(pkg) = package {
                return Err(Error::InvalidTarget {
                    detail: format!(
                        "`package` filter `{pkg}` requires a directory schema target, not single file `{}`",
                        path.display()
                    ),
                });
            }
            let raw = fs::read_to_string(path).map_err(|source| Error::Io {
                path: path.display().to_string(),
                source,
            })?;
            let req = ExtractRequest::from_source(path.display().to_string(), raw);
            match backend {
                Some(Backend::Go) => extract_go(&req),
                Some(Backend::Pure) | None => extract_pure(&req),
            }
        }
    }
}

#[cfg(feature = "pure")]
fn extract_pure(request: &ExtractRequest) -> Result<Schema, Error> {
    PureExtractor::new().extract(request).map_err(Error::from)
}

#[cfg(not(feature = "pure"))]
const fn extract_pure(_request: &ExtractRequest) -> Result<Schema, Error> {
    Err(Error::FeatureDisabled { feature: "pure" })
}

#[cfg(feature = "go")]
fn extract_go(request: &ExtractRequest) -> Result<Schema, Error> {
    GoExtractor::new().extract(request).map_err(Error::from)
}

#[cfg(not(feature = "go"))]
const fn extract_go(_request: &ExtractRequest) -> Result<Schema, Error> {
    Err(Error::FeatureDisabled { feature: "go" })
}
