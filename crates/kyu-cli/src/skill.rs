//! Built-in `SKILL.md` guide and command hints for `kyu`.

use ctl_core::{
    catalog::{CommandHints, CommandMeta},
    prelude::*,
};

/// Builds the skill guide served by `kyu skill`.
pub fn doc() -> SkillDoc {
    skill! {
        name: "kyu",
        description: "Generate lint-clean Rust 2024 code from CUE schemas without JSON Schema bridges. Use when generating, drift-checking, inspecting IR, or validating CUE schemas with the kyu CLI.",
        license: "MIT",
        compatibility: "Requires `kyu` on PATH (installed via mise packslip or `cargo install kyu-cli`).",
        allowed_tools: ["Bash(kyu:*)"],
        align_tables;

        section("Overview") {
            p {
                code("kyu") " extracts " code("CUE")
                " schemas into a versioned intermediate representation and emits Rust 2024 modules."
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
                    " with zero ANSI escape sequences in JSON output."
                }
            }
        }

        commands_slot;

        examples {
            "Generate a Rust module from a schema" => "kyu generate --schema schemas/service.cue --out src/generated.rs",
            "Fail when a generated Rust module differs from its schema" => "kyu check --schema schemas/service.cue --out src/generated.rs",
            "Inspect extracted schema IR as JSON" => "kyu ir schemas/service.cue --format json",
            "Generate zsh shell completions" => "kyu completion zsh",
        }
    }
}

/// Returns safety hints for `kyu describe`.
#[must_use]
pub fn command_meta() -> Vec<CommandMeta> {
    let read_only = CommandHints::new().read_only().idempotent();
    let local_write = CommandHints::new().idempotent();
    vec![
        CommandMeta::new(["generate"]).hints(local_write),
        CommandMeta::new(["check"]).hints(read_only),
        CommandMeta::new(["ir"]).hints(read_only),
    ]
}
