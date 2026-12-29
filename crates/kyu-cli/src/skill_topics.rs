//! Progressive `kyu skill <topic>` reference topics.

use ctl_core::prelude::*;

/// Builds the `config` topic covering standalone discovery, formats, and
/// `KYU_*` precedence.
pub(crate) fn config_topic() -> SkillTopic {
    topic! {
        slug: "config",
        summary: "Standalone config discovery, supported formats, and KYU_* env precedence",
        section("Discovery and precedence") {
            p {
                "The standalone " code("kyu") " CLI reads "
                code([".config/kyu.*", ".kyu.*", "kyu.*"])
                " in enabled " code(["TOML", "YAML", "JSON", "CUE"])
                " formats and ignores " code("Cargo.toml") "."
            }
            ul {
                li {
                    "Every long CLI flag binds " code("KYU_<LONG>")
                    " (for example " code("--preset") " binds " code("KYU_PRESET")
                    " and " code("--bool-mode") " binds " code("KYU_BOOL_MODE") ")."
                }
                li {
                    "CLI flags win over environment variables, and empty environment variables count as unset."
                }
                li {
                    "Two standalone config files at the same directory scope fail with "
                    code("kyu.config.ambiguous_file") " unless " code("--config <PATH>") " is passed."
                }
            }
        }
        section("Example .config/kyu.toml") {
            code_block("toml") { r#"
                backend = "pure"
                preset = "bok"
                layout = "module-per-pkg"
                validation = "newtype"

                [[targets]]
                schema = "schemas/service.cue"
                out_dir = "crates/my-app/src/generated"
            "# }
        }
    }
}

/// Builds the `presets` topic covering `serde`, `bok`, `garde`, `newtype`, and
/// `schemars`.
pub(crate) fn presets_topic() -> SkillTopic {
    topic! {
        slug: "presets",
        summary: "Composable derive, validation, and JSON Schema presets",
        section("Preset matrix") {
            table {
                head { "Flag", "Values", "Effect" }
                row {
                    { code("--preset") },
                    { code(["serde", "bok"]) },
                    "Plain serde derives or first-class bok EnumStr/Builder/With/Getter/Partial",
                }
                row {
                    { code("--validation") },
                    { code(["none", "garde", "newtype"]) },
                    "No checks, garde::Validate rules, or zero-dep TryFrom wrappers",
                }
                row {
                    { code("--schemars") },
                    { code("flag") },
                    "Emit schemars::JsonSchema derives and constrained schema impls",
                }
                row {
                    { code("--bool-mode") },
                    { code(["flag", "param"]) },
                    "Zero-arg bok flag toggles vs explicit bool parameters",
                }
                row {
                    { code("--unsupported-rule") },
                    { code(["warn", "error", "comment"]) },
                    "Policy for CUE rules that cannot map directly to Rust",
                }
            }
        }
    }
}

/// Builds the `workflows` topic covering `kyu init --codegen`, CLI, and
/// `kyu vet`.
pub(crate) fn workflows_topic() -> SkillTopic {
    topic! {
        slug: "workflows",
        summary: "Recommended excluded codegen/, standalone CLI, and cue vet workflows",
        section("Workflow selection") {
            ul {
                li {
                    strong("Excluded codegen/ crate") ": run " code("kyu init --codegen")
                    " to scaffold " code(["codegen/Cargo.toml", "codegen/src/main.rs", "mise-tasks/codegen.toml"])
                    " so published crates carry zero kyu or Go dependencies."
                }
                li {
                    strong("Standalone CLI") ": configure " code("[[targets]]")
                    " in " code(".config/kyu.toml") ", run " code("kyu generate")
                    ", and enforce zero drift in CI with " code("kyu check") "."
                }
                li {
                    strong("Round-trip validation") ": run " code("kyu vet --schema schemas/service.cue payload.json")
                    " to validate serialized JSON directly against source CUE."
                }
            }
        }
    }
}

/// Builds the `diagnostics` topic covering stable machine codes and JSON
/// envelopes.
pub(crate) fn diagnostics_topic() -> SkillTopic {
    topic! {
        slug: "diagnostics",
        summary: "Stable dot-namespaced diagnostic codes, spans, and JSON envelopes",
        section("Common diagnostic codes") {
            table {
                head { "Code", "Meaning" }
                row {
                    { code("kyu.config.ambiguous_file") },
                    { "Two standalone config files exist at the same scope; pass " code("--config") },
                }
                row {
                    { code("kyu.pure.unsupported_dynamic") },
                    { "Dynamic CUE construct hit in pure mode; pass " code("--backend go") },
                }
                row {
                    { code("kyu.codegen.drift") },
                    { "Generated Rust modules differ from schemas during " code("kyu check") },
                }
                row {
                    { code("kyu.emit.unsupported_rule") },
                    { "Unmapped CUE rule under " code("--unsupported-rule error") },
                }
                row {
                    { code("kyu.vet.failed") },
                    { "Payload violated CUE schema constraints during " code("kyu vet") },
                }
            }
            p {
                "Under " code("--format json") " (or " code("--json")
                "), errors write ANSI-free JSON envelopes to stderr and leave stdout empty."
            }
        }
    }
}
