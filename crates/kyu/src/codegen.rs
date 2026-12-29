//! Helpers for excluded `codegen/` crates.
//!
//! Keep codegen code in an excluded `codegen/` crate so published crates stay
//! free of `kyu` and Go deps.

use std::{
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

use kyu_config::{
    Backend, CallerScope, Config, EnvPolicy, Layout, Preset, TargetSpec, ValidationMode, discover,
};
use kyu_emit::emit;
use kyu_extract::ExtractRequest;
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::Extractor as _;
#[cfg(feature = "go")]
use kyu_extract::GoExtractor;
#[cfg(feature = "pure")]
use kyu_extract::PureExtractor;
use kyu_ir::Schema;

use crate::Error;

/// Sync mode for `codegen/` binaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Write generated Rust modules to disk.
    Write,
    /// Fail when generated files differ.
    Check,
}

impl Mode {
    /// Parses CLI flags for a `codegen/` binary.
    ///
    /// Empty args select [`Mode::Write`]; `--check` selects [`Mode::Check`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgs`] on unknown flags or extra args.
    pub fn from_args<I, S>(args: I) -> Result<Self, Error>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let collected: Vec<OsString> = args.into_iter().map(Into::into).collect();
        match collected.as_slice() {
            [] => Ok(Self::Write),
            [single] if single == "--check" => Ok(Self::Check),
            [first, ..] => Err(Error::InvalidArgs {
                arg: first.to_string_lossy().into_owned(),
            }),
        }
    }
}

/// Marker for an unset required builder slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unset;

/// Marker storing a set builder path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetPath(PathBuf);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BuilderOptions {
    package: Option<String>,
    config: Config,
}

impl BuilderOptions {
    fn into_parts(self) -> (Option<String>, Config) {
        (self.package, self.config)
    }
}

/// Codegen runner built via [`Generator::builder`].
///
/// Relative `schema` and `out_dir` paths stay under `root` with no `..` hops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generator {
    /// Repo root for relative paths.
    pub root: PathBuf,
    /// Schema `.cue` file or folder under `root`.
    pub schema: PathBuf,
    /// Output folder for generated `.rs` files under `root`.
    pub out_dir: PathBuf,
    /// Optional `CUE` package name (requires `go` on a folder).
    pub package: Option<String>,
    /// Resolved codegen [`Config`].
    pub config: Config,
}

/// Typestate builder for [`Generator`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratorBuilder<R = Unset, S = Unset, O = Unset> {
    paths: (R, S, O),
    options: BuilderOptions,
}

impl Generator {
    /// Starts a typestate [`GeneratorBuilder`].
    #[must_use]
    pub fn builder() -> GeneratorBuilder {
        GeneratorBuilder {
            paths: (Unset, Unset, Unset),
            options: BuilderOptions::default(),
        }
    }

    /// Writes generated files or checks for drift.
    ///
    /// # Errors
    ///
    /// Returns [`enum@Error`] on bad paths, extract/emit errors, I/O errors, or
    /// drift under [`Mode::Check`].
    pub fn sync(&self, mode: Mode) -> Result<(), Error> {
        let schema_path = resolve_under_root(&self.root, &self.schema)?;
        let out_dir = resolve_under_root(&self.root, &self.out_dir)?;
        sync_target(
            &schema_path,
            &out_dir,
            self.package.as_deref(),
            &self.config,
            Some(self.config.backend),
            mode,
        )
    }
}

impl<S, O> GeneratorBuilder<Unset, S, O> {
    /// Sets the repo root path.
    #[must_use]
    pub fn root(self, root: impl Into<PathBuf>) -> GeneratorBuilder<SetPath, S, O> {
        let Self {
            paths: (Unset, schema, out_dir),
            options,
        } = self;
        GeneratorBuilder {
            paths: (SetPath(root.into()), schema, out_dir),
            options,
        }
    }
}

impl<R, O> GeneratorBuilder<R, Unset, O> {
    /// Sets the schema `.cue` file or folder under `root`.
    #[must_use]
    pub fn schema(self, schema: impl Into<PathBuf>) -> GeneratorBuilder<R, SetPath, O> {
        let Self {
            paths: (root, Unset, out_dir),
            options,
        } = self;
        GeneratorBuilder {
            paths: (root, SetPath(schema.into()), out_dir),
            options,
        }
    }
}

impl<R, S> GeneratorBuilder<R, S, Unset> {
    /// Sets the output folder under `root`.
    #[must_use]
    pub fn out_dir(self, out_dir: impl Into<PathBuf>) -> GeneratorBuilder<R, S, SetPath> {
        let Self {
            paths: (root, schema, Unset),
            options,
        } = self;
        GeneratorBuilder {
            paths: (root, schema, SetPath(out_dir.into())),
            options,
        }
    }
}

impl<R, S, O> GeneratorBuilder<R, S, O> {
    /// Replaces the base [`Config`].
    #[must_use]
    pub fn config(mut self, config: Config) -> Self {
        self.options.config = config;
        self
    }

    /// Sets an optional `CUE` package filter.
    #[must_use]
    pub fn package(mut self, package: impl Into<String>) -> Self {
        self.options.package = Some(package.into());
        self
    }

    /// Sets [`Backend`] on the builder config.
    #[must_use]
    pub fn backend(mut self, backend: Backend) -> Self {
        self.options.config.backend = backend;
        self
    }

    /// Sets [`Preset`] on the builder config.
    #[must_use]
    pub fn preset(mut self, preset: Preset) -> Self {
        self.options.config.preset = preset;
        self
    }

    /// Sets [`ValidationMode`] on the builder config.
    #[must_use]
    pub fn validation(mut self, validation: ValidationMode) -> Self {
        self.options.config.validation = validation;
        self
    }

    /// Sets [`Layout`] on the builder config.
    #[must_use]
    pub fn layout(mut self, layout: Layout) -> Self {
        self.options.config.layout = layout;
        self
    }

    /// Enables `schemars::JsonSchema` derives on emitted types.
    #[must_use]
    pub const fn schemars(mut self) -> Self {
        self.options.config.schemars = true;
        self
    }
}

impl GeneratorBuilder<SetPath, SetPath, SetPath> {
    /// Finalizes the [`Generator`].
    #[must_use]
    pub fn build(self) -> Generator {
        let Self {
            paths: (SetPath(root), SetPath(schema), SetPath(out_dir)),
            options,
        } = self;
        let (package, config) = options.into_parts();
        Generator {
            root,
            schema,
            out_dir,
            package,
            config,
        }
    }

    /// Builds the [`Generator`] and runs sync in `mode`.
    ///
    /// # Errors
    ///
    /// Returns [`enum@Error`] on bad paths, extract/emit errors, I/O errors, or
    /// drift under [`Mode::Check`].
    pub fn sync(self, mode: Mode) -> Result<(), Error> {
        self.build().sync(mode)
    }
}

/// Loads `.config/kyu.*`, `.kyu.*`, or `kyu.*` under `root` and syncs all
/// `[[targets]]`.
///
/// # Errors
///
/// Returns [`enum@Error`] if discovery fails, `[[targets]]` is empty, or any
/// target fails extract, emit, I/O, or drift checks.
pub fn sync_from_root(root: impl AsRef<Path>, mode: Mode) -> Result<(), Error> {
    let root = root.as_ref();
    let discovered = discover(CallerScope::Cli, root, None, EnvPolicy::Include)?;
    let targets = (!discovered.config.targets.is_empty())
        .then_some(discovered.config.targets.as_slice())
        .ok_or(Error::MissingTarget)?;
    let mut drifted = Vec::new();
    for target in targets {
        run_configured_target(
            root,
            target,
            &discovered.config,
            discovered.explicit_backend,
            mode,
            &mut drifted,
        )?;
    }
    drifted
        .is_empty()
        .then_some(())
        .ok_or_else(|| Error::Drift {
            paths: drifted.join(", "),
        })
}

fn run_configured_target(
    root: &Path,
    target: &TargetSpec,
    config: &Config,
    explicit_backend: Option<Backend>,
    mode: Mode,
    drifted: &mut Vec<String>,
) -> Result<(), Error> {
    let schema_path = resolve_under_root(root, Path::new(&target.schema))?;
    let out_dir = resolve_under_root(root, Path::new(&target.out_dir))?;
    let schema = load_schema(&schema_path, target.package.as_deref(), explicit_backend)?;
    let emitted = emit(&schema, config)?;
    apply_modules(&out_dir, &emitted.modules, mode, drifted)
}

fn sync_target(
    schema_path: &Path,
    out_dir: &Path,
    package: Option<&str>,
    config: &Config,
    explicit_backend: Option<Backend>,
    mode: Mode,
) -> Result<(), Error> {
    let schema = load_schema(schema_path, package, explicit_backend)?;
    let emitted = emit(&schema, config)?;
    let mut drifted = Vec::new();
    apply_modules(out_dir, &emitted.modules, mode, &mut drifted)?;
    drifted
        .is_empty()
        .then_some(())
        .ok_or_else(|| Error::Drift {
            paths: drifted.join(", "),
        })
}

fn apply_modules(
    out_dir: &Path,
    modules: &[kyu_emit::EmittedModule],
    mode: Mode,
    drifted: &mut Vec<String>,
) -> Result<(), Error> {
    for module in modules {
        let dest = out_dir.join(&module.path);
        match mode {
            Mode::Write => {
                if let Some(parent) = dest.parent()
                    && !parent.as_os_str().is_empty()
                {
                    fs::create_dir_all(parent).map_err(|source| Error::Io {
                        path: dest.display().to_string(),
                        source,
                    })?;
                }
                fs::write(&dest, &module.source).map_err(|source| Error::Io {
                    path: dest.display().to_string(),
                    source,
                })?;
            }
            Mode::Check => match fs::read_to_string(&dest) {
                Ok(existing) if existing == module.source => {}
                Ok(_) => drifted.push(format!("`{}`", dest.display())),
                Err(err) if err.kind() == ErrorKind::NotFound => {
                    drifted.push(format!("`{}`", dest.display()));
                }
                Err(source) => {
                    return Err(Error::Io {
                        path: dest.display().to_string(),
                        source,
                    });
                }
            },
        }
    }
    Ok(())
}

fn resolve_under_root(root: &Path, rel: &Path) -> Result<PathBuf, Error> {
    if rel.is_absolute()
        || rel
            .components()
            .any(|comp| matches!(comp, Component::ParentDir))
    {
        return Err(Error::InvalidPath {
            path: rel.display().to_string(),
        });
    }
    Ok(root.join(rel))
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
fn extract_pure(req: &ExtractRequest) -> Result<Schema, Error> {
    PureExtractor::new().extract(req).map_err(Error::from)
}

#[cfg(not(feature = "pure"))]
const fn extract_pure(_req: &ExtractRequest) -> Result<Schema, Error> {
    Err(Error::FeatureDisabled { feature: "pure" })
}

#[cfg(feature = "go")]
fn extract_go(req: &ExtractRequest) -> Result<Schema, Error> {
    GoExtractor::new().extract(req).map_err(Error::from)
}

#[cfg(not(feature = "go"))]
const fn extract_go(_req: &ExtractRequest) -> Result<Schema, Error> {
    Err(Error::FeatureDisabled { feature: "go" })
}
