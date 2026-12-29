//! CLI library for the `kyu` binary.
//!
//! `kyu-cli` runs [`ctl_core::App`] with `KYU_*` env vars, `kyu skill`,
//! `kyu describe`, shell scripts, `--usage-spec` (`KDL` format), `--input`
//! files, source-span errors, and plain `JSON` output.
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

mod assets;
/// Command-line flags and verbs.
pub mod cli;
#[cfg(feature = "diagnostics")]
mod diag;
mod error;
mod exec;
mod init;
mod report;
/// Skill docs and command hints.
pub mod skill;
mod skill_topics;

use std::{env, path::Path};

use anyhow::{Error as AnyhowError, Result as AnyhowResult};
use cli::{Cli, Command};
use ctl_core::{App, shell};
pub use error::CliError;
pub use init::InitReport;
pub use report::{Report, SchemaExportReport, SummaryReport, VetReport};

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
/// emitting Rust, vetting payloads, writing or comparing outputs, scaffolding,
/// or generating completions fails.
pub fn execute(cli: Cli) -> AnyhowResult<Report> {
    let cwd = env::current_dir().map_err(|source| CliError::ReadFile {
        path: String::from("."),
        source,
    })?;
    execute_in(cli, &cwd)
}

/// Runs a parsed [`Cli`] command under `base_dir`.
///
/// # Errors
///
/// Returns an error if config load, schema read, code gen, vet, file write,
/// or shell output fails.
pub fn execute_in(cli: Cli, base_dir: &Path) -> AnyhowResult<Report> {
    match cli.command {
        Command::Completion(cmd) => Ok(Report::Script(cmd.script("kyu")?)),
        other @ (Command::Generate(_)
        | Command::Check(_)
        | Command::Vet(_)
        | Command::Ir(_)
        | Command::Schema(_)
        | Command::Init(_)) => {
            let result = exec::execute_cli_command(other, cli.config.as_deref(), base_dir);
            finish_cli_result(result, base_dir)
        }
    }
}

#[cfg(feature = "diagnostics")]
fn finish_cli_result(result: Result<Report, CliError>, base_dir: &Path) -> AnyhowResult<Report> {
    result.map_err(|err| AnyhowError::new(diag::into_diagnostic_error(&err, base_dir)))
}

#[cfg(not(feature = "diagnostics"))]
fn finish_cli_result(result: Result<Report, CliError>, _base_dir: &Path) -> AnyhowResult<Report> {
    result.map_err(AnyhowError::from)
}
