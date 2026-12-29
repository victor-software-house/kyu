//! Command-line argument definitions for `kyu`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use ctl_core::{ColorLong, EnvPrefix, FormatArgs, completion::CompletionCommand};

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
    Generate(GenerateArgs),
    /// Fail when generated Rust modules differ from `CUE` schemas.
    Check(CheckArgs),
    /// Dump the extracted versioned schema `IR` as JSON.
    Ir(IrArgs),
    /// Print shell completion scripts.
    #[command(flatten)]
    Completion(CompletionCommand),
}

/// Options for `kyu generate`.
#[derive(Debug, Args)]
pub struct GenerateArgs {
    /// Input `CUE` schema file path.
    #[arg(long, value_name = "PATH")]
    pub schema: Option<PathBuf>,
    /// Destination Rust file path to write.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

/// Options for `kyu check`.
#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Input `CUE` schema file path.
    #[arg(long, value_name = "PATH")]
    pub schema: Option<PathBuf>,
    /// Existing generated Rust file path to verify against.
    #[arg(long, value_name = "PATH")]
    pub out: Option<PathBuf>,
}

/// Options for `kyu ir`.
#[derive(Debug, Args)]
pub struct IrArgs {
    /// Input `CUE` schema file path.
    #[arg(value_name = "PATH")]
    pub schema: PathBuf,
}
