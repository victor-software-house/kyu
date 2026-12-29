//! Command-line argument definitions for `kyu`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use ctl_core::{ColorLong, EnvPrefix, FormatArgs, completion::CompletionCommand};
use kyu_config::{Backend, BoolMode, Config, Layout, Preset, UnsupportedRule, ValidationMode};

/// Lossless `CUE`-to-Rust code generator CLI.
///
/// `env_prefix` binds every long option to `KYU_<LONG>`. CLI flags win over
/// environment variables, and empty environment variables count as unset.
#[derive(Debug, Parser)]
#[command(
    name = "kyu",
    version,
    about = "Lossless CUE-to-Rust code generator",
    arg_required_else_help = true,
    env_prefix = "KYU"
)]
pub struct Cli {
    /// Output format selection shared by every command.
    #[command(flatten)]
    pub format: FormatArgs,
    /// Color selection shared by every command.
    #[command(flatten)]
    pub color: ColorLong,
    /// Explicit standalone configuration file path.
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,
    /// The command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level `kyu` subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Generate Rust 2024 modules from `CUE` schemas.
    Generate(EmitOverrides),
    /// Fail when generated Rust modules differ from `CUE` schemas.
    Check(EmitOverrides),
    /// Validate JSON payloads against a `CUE` schema using Go `cue vet`.
    Vet(VetArgs),
    /// Inspect extracted schema intermediate representation (`IR`).
    Ir(IrCommand),
    /// Export Draft 2020-12 JSON Schemas for editor autocomplete.
    Schema(SchemaCommand),
    /// Scaffold a `kyu` codegen workspace setup.
    Init(InitArgs),
    /// Print shell completion scripts.
    #[command(flatten)]
    Completion(CompletionCommand),
}

/// Extraction backend choice for CLI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliBackend {
    /// Fast pure-Rust declarative `CUE` frontend (`kyu-pure`).
    Pure,
    /// Source-built Go `cuelang.org/go` frontend (`kyu-go`).
    Go,
}

impl From<CliBackend> for Backend {
    fn from(value: CliBackend) -> Self {
        match value {
            CliBackend::Pure => Self::Pure,
            CliBackend::Go => Self::Go,
        }
    }
}

/// Emitter preset choice for CLI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliPreset {
    /// Plain `serde::Serialize` and `serde::Deserialize` derives.
    Serde,
    /// First-class `bok` derives (`EnumStr`, `Builder`, `With`, `Getter`,
    /// `Partial`).
    Bok,
}

impl From<CliPreset> for Preset {
    fn from(value: CliPreset) -> Self {
        match value {
            CliPreset::Serde => Self::Serde,
            CliPreset::Bok => Self::Bok,
        }
    }
}

/// Output module layout choice for CLI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliLayout {
    /// Emit all definitions into one `.rs` file.
    SingleFile,
    /// Emit one `.rs` file per `CUE` package.
    ModulePerPkg,
    /// Emit one `.rs` file per root definition plus a `mod.rs` barrel.
    ModulePerDef,
}

impl From<CliLayout> for Layout {
    fn from(value: CliLayout) -> Self {
        match value {
            CliLayout::SingleFile => Self::SingleFile,
            CliLayout::ModulePerPkg => Self::ModulePerPkg,
            CliLayout::ModulePerDef => Self::ModulePerDef,
        }
    }
}

/// Runtime validation preset choice for CLI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliValidation {
    /// Emit no runtime validation wrappers or derives.
    None,
    /// Emit `#[derive(garde::Validate)]` and `#[garde(...)]` attributes.
    Garde,
    /// Emit zero-dependency `TryFrom` validated newtype wrappers.
    Newtype,
}

impl From<CliValidation> for ValidationMode {
    fn from(value: CliValidation) -> Self {
        match value {
            CliValidation::None => Self::None,
            CliValidation::Garde => Self::Garde,
            CliValidation::Newtype => Self::Newtype,
        }
    }
}

/// `bok` boolean setter style for CLI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliBoolMode {
    /// Zero-argument flag toggles (`.tls()` / `.without_tls()`).
    Flag,
    /// Explicit boolean parameter setters (`#[bok(bool_param)]`).
    Param,
}

impl From<CliBoolMode> for BoolMode {
    fn from(value: CliBoolMode) -> Self {
        match value {
            CliBoolMode::Flag => Self::Flag,
            CliBoolMode::Param => Self::Param,
        }
    }
}

/// Unmapped `CUE` constraint policy for CLI flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum CliUnsupportedRule {
    /// Record a non-fatal diagnostic for unmapped rules.
    Warn,
    /// Fail codegen on unmapped rules.
    Error,
    /// Emit unmapped rules as rustdoc notes.
    Comment,
}

impl From<CliUnsupportedRule> for UnsupportedRule {
    fn from(value: CliUnsupportedRule) -> Self {
        match value {
            CliUnsupportedRule::Warn => Self::Warn,
            CliUnsupportedRule::Error => Self::Error,
            CliUnsupportedRule::Comment => Self::Comment,
        }
    }
}

/// Shared options for `kyu generate` and `kyu check`.
#[derive(Clone, Debug, Default, Args)]
pub struct EmitOverrides {
    /// Input `CUE` schema file or directory path.
    #[arg(long, value_name = "PATH")]
    pub schema: Option<PathBuf>,
    /// Destination Rust file or directory path.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Optional `CUE` package filter when `--schema` is a directory.
    #[arg(long, value_name = "NAME")]
    pub package: Option<String>,
    /// Override the extraction backend (`pure` or `go`).
    #[arg(long, value_enum)]
    pub backend: Option<CliBackend>,
    /// Override the emitter derive preset (`serde` or `bok`).
    #[arg(long, value_enum)]
    pub preset: Option<CliPreset>,
    /// Override the output file layout.
    #[arg(long, value_enum)]
    pub layout: Option<CliLayout>,
    /// Override the runtime validation preset (`none`, `garde`, or `newtype`).
    #[arg(long, value_enum)]
    pub validation: Option<CliValidation>,
    /// Emit `#[derive(schemars::JsonSchema)]` on generated types.
    #[arg(long)]
    pub schemars: bool,
    /// Override `bok` boolean setter mode (`flag` or `param`).
    #[arg(long, value_enum)]
    pub bool_mode: Option<CliBoolMode>,
    /// Override unmapped `CUE` rule handling (`warn`, `error`, or `comment`).
    #[arg(long, value_enum)]
    pub unsupported_rule: Option<CliUnsupportedRule>,
}

impl EmitOverrides {
    /// Applies non-empty CLI overrides onto a discovered [`Config`].
    pub fn apply_to(&self, config: &mut Config) {
        if let Some(backend) = self.backend {
            config.backend = backend.into();
        }
        if let Some(preset) = self.preset {
            config.preset = preset.into();
        }
        if let Some(layout) = self.layout {
            config.layout = layout.into();
        }
        if let Some(validation) = self.validation {
            config.validation = validation.into();
        }
        if self.schemars {
            config.schemars = true;
        }
        if let Some(bool_mode) = self.bool_mode {
            config.bool_mode = bool_mode.into();
        }
        if let Some(unsupported_rule) = self.unsupported_rule {
            config.unsupported_rule = unsupported_rule.into();
        }
    }
}

/// Options for `kyu vet`.
#[derive(Clone, Debug, Args)]
pub struct VetArgs {
    /// Input `CUE` schema file or directory path.
    #[arg(long, value_name = "PATH")]
    pub schema: PathBuf,
    /// Optional `CUE` definition name (for example `#ServiceConfig`).
    #[arg(long, value_name = "DEF")]
    pub def: Option<String>,
    /// One or more JSON payload files to validate against `--schema`.
    #[arg(required = true, value_name = "PAYLOAD")]
    pub payloads: Vec<PathBuf>,
}

/// Subcommands under `kyu ir`.
#[derive(Clone, Debug, Args)]
pub struct IrCommand {
    /// `ir` action to run.
    #[command(subcommand)]
    pub action: IrAction,
}

/// Actions for `kyu ir`.
#[derive(Clone, Debug, Subcommand)]
pub enum IrAction {
    /// Extract and print a versioned schema `IR` document.
    Dump(IrDumpArgs),
}

/// Options for `kyu ir dump`.
#[derive(Clone, Debug, Args)]
pub struct IrDumpArgs {
    /// Input `CUE` schema file or directory path.
    #[arg(value_name = "SCHEMA")]
    pub schema: PathBuf,
    /// Override the extraction backend (`pure` or `go`).
    #[arg(long, value_enum)]
    pub backend: Option<CliBackend>,
    /// Optional `CUE` package filter when `SCHEMA` is a directory.
    #[arg(long, value_name = "NAME")]
    pub package: Option<String>,
}

/// Subcommands under `kyu schema`.
#[derive(Clone, Debug, Args)]
pub struct SchemaCommand {
    /// `schema` action to run.
    #[command(subcommand)]
    pub action: SchemaAction,
}

/// Actions for `kyu schema`.
#[derive(Clone, Debug, Subcommand)]
pub enum SchemaAction {
    /// Export a Draft 2020-12 JSON Schema for `kyu` config or `IR`.
    Export(SchemaExportArgs),
}

/// Which JSON Schema to export from `kyu schema export`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum SchemaTarget {
    /// Configuration schema for `.config/kyu.*`, `.kyu.*`, and `kyu.*`.
    #[default]
    Config,
    /// Versioned `IR` wire schema (`ir_version: 1`).
    Ir,
}

/// Options for `kyu schema export`.
#[derive(Clone, Debug, Args)]
pub struct SchemaExportArgs {
    /// Destination file path; omit to print schema output directly.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
    /// Schema document to export (`config` or `ir`).
    #[arg(long = "kind", value_enum, default_value_t = SchemaTarget::Config)]
    pub target: SchemaTarget,
}

/// Options for `kyu init`.
#[derive(Clone, Debug, Args)]
pub struct InitArgs {
    /// Scaffold an excluded `codegen/` crate and `mise-tasks/codegen.toml`.
    #[arg(long, required = true)]
    pub codegen: bool,
    /// Target workspace root directory (defaults to current working directory).
    #[arg(long, value_name = "DIR")]
    pub root: Option<PathBuf>,
    /// Emitter preset configured in the scaffolded `codegen/src/main.rs`.
    #[arg(long, value_enum, default_value_t = CliPreset::Bok)]
    pub preset: CliPreset,
    /// Validation mode configured in the scaffolded `codegen/src/main.rs`.
    #[arg(long, value_enum, default_value_t = CliValidation::Newtype)]
    pub validation: CliValidation,
    /// Also scaffold `examples/generate_tool.cue` for `cue cmd generate`.
    #[arg(long)]
    pub cue_tool: bool,
    /// Overwrite existing files if present.
    #[arg(long)]
    pub force: bool,
}
