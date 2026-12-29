//! Built-in progressive `SKILL.md` guide and command metadata for `kyu`.

use ctl_core::{
    catalog::{CommandExample, CommandHints, CommandMeta},
    prelude::*,
};

use crate::skill_topics;

/// Builds the progressive skill guide served by `kyu skill`.
pub fn doc() -> SkillDoc {
    skill! {
        name: "kyu",
        description: "Generate lint-clean Rust 2024 code from CUE schemas without JSON Schema \
                      bridges. Use when generating, drift-checking, inspecting IR, exporting \
                      schemas, scaffolding codegen/, or vetting JSON payloads with the kyu CLI.",
        license: "MIT",
        compatibility: "Requires `kyu` on PATH (installed via mise packslip or `cargo install kyu-cli`).",
        allowed_tools: ["Bash(kyu:*)"],
        align_tables;

        section("Overview") {
            p {
                code("kyu") " extracts " code("CUE")
                " schemas into a lossless versioned intermediate representation ("
                code("IR") ") and emits Rust 2024 modules with composable presets."
            }
            ul {
                li {
                    "Every long option binds " code("KYU_<LONG>")
                    "; CLI flags win over environment variables and empty variables count as unset."
                }
                li {
                    "Standalone CLI config reads " code([".config/kyu.*", ".kyu.*", "kyu.*"])
                    " only and ignores " code("Cargo.toml") "."
                }
                li {
                    "Structured output supports " code(["pretty", "tsv", "csv", "markdown", "json"])
                    " with zero ANSI escapes in JSON output."
                }
            }
        }

        commands_slot;

        examples {
            "Scaffold an excluded codegen/ crate" => "kyu init --codegen",
            "Generate Rust modules from configured targets" => "kyu generate",
            "Fail when generated Rust modules differ from schemas" => "kyu check",
            "Validate serialized JSON against a CUE schema" => "kyu vet --schema schemas/service.cue payload.json",
            "Inspect extracted schema IR as JSON" => "kyu ir dump schemas/service.cue --format json",
            "Export Draft 2020-12 JSON Schema for editor autocomplete" => "kyu schema export --out generated/schemas/kyu.schema.json",
        }

        topics [
            skill_topics::config_topic(),
            skill_topics::presets_topic(),
            skill_topics::workflows_topic(),
            skill_topics::diagnostics_topic(),
        ]
    }
}

/// Returns safety hints and command examples for `kyu describe` and `--help`.
#[must_use]
pub fn command_meta() -> Vec<CommandMeta> {
    let read_only = CommandHints::new().read_only().idempotent();
    let local_write = CommandHints::new().idempotent();
    vec![
        CommandMeta::new(["generate"])
            .hints(local_write)
            .example(CommandExample::new(
                "Generate from a single schema with bok preset",
                "kyu generate --schema schemas/service.cue --out src/generated.rs --preset bok",
            )),
        CommandMeta::new(["check"])
            .hints(read_only)
            .example(CommandExample::new(
                "Verify configured targets have zero drift",
                "kyu check",
            )),
        CommandMeta::new(["vet"])
            .hints(read_only)
            .example(CommandExample::new(
                "Validate a JSON payload against #ServiceConfig",
                "kyu vet --schema schemas/service.cue --def '#ServiceConfig' payload.json",
            )),
        CommandMeta::new(["ir", "dump"])
            .hints(read_only)
            .example(CommandExample::new(
                "Dump extracted Schema IR JSON using pure backend",
                "kyu ir dump schemas/service.cue --backend pure --format json",
            )),
        CommandMeta::new(["schema", "export"])
            .hints(local_write)
            .example(CommandExample::new(
                "Write Draft 2020-12 config JSON Schema to disk",
                "kyu schema export --out generated/schemas/kyu.schema.json",
            )),
        CommandMeta::new(["init"])
            .hints(local_write)
            .example(CommandExample::new(
                "Scaffold codegen/ crate and mise-tasks/codegen.toml",
                "kyu init --codegen --preset bok --validation newtype",
            )),
    ]
}
