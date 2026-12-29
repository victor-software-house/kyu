//! `kyu init --codegen` scaffolding for excluded `codegen/` crates and
//! `mise-tasks/codegen.toml`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use indoc::{formatdoc, indoc};
use serde::Serialize;

use crate::{
    CliError,
    assets::CODEGEN_MAIN_TEMPLATE,
    cli::{CliPreset, CliValidation, InitArgs},
};

/// Report emitted by `kyu init --codegen`.
#[derive(Clone, Debug, Serialize)]
pub struct InitReport {
    /// Root workspace directory scaffolded.
    pub root: String,
    /// Relative paths of created or updated files.
    pub files: Vec<String>,
}

/// Scaffolds an excluded `codegen/` crate, `mise-tasks/codegen.toml`, and
/// optional `examples/generate_tool.cue`.
pub(crate) fn run_init(args: &InitArgs, base_dir: &Path) -> Result<InitReport, CliError> {
    let root = args
        .root
        .as_deref()
        .map_or_else(|| base_dir.to_path_buf(), |rel| base_dir.join(rel));

    let mut planned: Vec<(PathBuf, String)> = vec![
        (
            PathBuf::from("codegen/Cargo.toml"),
            render_codegen_cargo(args.preset, args.validation),
        ),
        (
            PathBuf::from("codegen/src/main.rs"),
            render_codegen_main(args.preset, args.validation),
        ),
        (PathBuf::from("mise-tasks/codegen.toml"), render_mise_task()),
    ];
    if args.cue_tool {
        planned.push((
            PathBuf::from("examples/generate_tool.cue"),
            render_cue_tool(),
        ));
    }

    if !args.force {
        for (rel, _) in &planned {
            let full = root.join(rel);
            if full.exists() {
                return Err(CliError::InitFileExists {
                    path: full.display().to_string(),
                });
            }
        }
    }

    let mut written = Vec::with_capacity(planned.len());
    for (rel, content) in planned {
        let full = root.join(&rel);
        if let Some(parent) = full.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| CliError::WriteFile {
                path: full.display().to_string(),
                source,
            })?;
        }
        fs::write(&full, content).map_err(|source| CliError::WriteFile {
            path: full.display().to_string(),
            source,
        })?;
        written.push(rel.display().to_string());
    }

    Ok(InitReport {
        root: root.display().to_string(),
        files: written,
    })
}

fn render_codegen_cargo(preset: CliPreset, validation: CliValidation) -> String {
    let mut features = Vec::new();
    if matches!(preset, CliPreset::Bok) {
        features.push("bok");
    }
    match validation {
        CliValidation::None => {}
        CliValidation::Garde => features.push("garde"),
        CliValidation::Newtype => features.push("newtype-validation"),
    }
    let add_cmd = if features.is_empty() {
        String::from("cargo add --manifest-path codegen/Cargo.toml kyu")
    } else {
        format!(
            "cargo add --manifest-path codegen/Cargo.toml kyu --features {}",
            features.join(",")
        )
    };
    formatdoc! {r#"
        # Add `kyu` to this excluded crate with:
        #   {add_cmd}
        # Add `exclude = ["codegen"]` to the root workspace `Cargo.toml`.

        [package]
        name = "repo-codegen"
        version = "0.0.0"
        edition = "2024"
        publish = false

        [workspace]
    "#}
}

fn render_codegen_main(preset: CliPreset, validation: CliValidation) -> String {
    let preset_variant = match preset {
        CliPreset::Serde => "Preset::Serde",
        CliPreset::Bok => "Preset::Bok",
    };
    let validation_variant = match validation {
        CliValidation::None => "Validation::None",
        CliValidation::Garde => "Validation::Garde",
        CliValidation::Newtype => "Validation::Newtype",
    };
    CODEGEN_MAIN_TEMPLATE
        .replace("__PRESET__", preset_variant)
        .replace("__VALIDATION__", validation_variant)
}

fn render_mise_task() -> String {
    String::from(indoc! {r#"
        [codegen]
        description = "Regenerate Rust modules from schemas/"
        sources = [
          "codegen/Cargo.*",
          "codegen/src/**",
          "schemas/**/*.cue",
          ".config/kyu.*",
          ".kyu.*",
          "kyu.*",
        ]
        outputs = { auto = true }
        run = "cargo run --locked --manifest-path codegen/Cargo.toml"
        env = { CARGO_TARGET_DIR = "codegen/target" }

        ["codegen:check"]
        description = "Fail when generated Rust modules differ from schemas/"
        run = "cargo run --locked --manifest-path codegen/Cargo.toml -- --check"
        env = { CARGO_TARGET_DIR = "codegen/target" }
    "#})
}

fn render_cue_tool() -> String {
    String::from(indoc! {r#"
        package service

        import "tool/exec"

        command: generate: {
        	run: exec.Run & {
        		cmd: ["kyu", "generate"]
        	}
        }
    "#})
}
