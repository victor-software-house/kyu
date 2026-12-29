//! Command output reports and `ctl_core::Present` renderers for `kyu`.

use ctl_core::{
    prelude::{Document, Present, doc},
    shell::Script,
};
use kyu_ir::{DiagnosticEntry, Schema};
use serde::Serialize;
use serde_json::Value as JsonValue;

use crate::InitReport;

/// Summary report emitted by `kyu generate` and `kyu check`.
#[derive(Clone, Debug, Serialize)]
pub struct SummaryReport {
    /// Executed command verb (`generate` or `check`).
    pub command: &'static str,
    /// Last output Rust file path written or verified.
    pub output: String,
    /// All output Rust file paths written or verified.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
    /// Schema wire version produced.
    pub ir_version: u32,
    /// Total emitted output bytes.
    pub bytes: usize,
    /// Non-fatal diagnostics recorded during schema extraction and emission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<DiagnosticEntry>,
}

impl Present for SummaryReport {
    fn present(&self) -> Document {
        let verb = self.command;
        let output = &self.output;
        let ir_version = self.ir_version;
        let bytes = self.bytes;
        let file_count = self.outputs.len();
        let diagnostics = &self.diagnostics;
        doc! {
            p {
                code("kyu") " " strong(verb) " " code(output)
                @match file_count > 1 {
                    true => {
                        " (" code { #(file_count) } " files, ir_version="
                        code { #(ir_version) } ", " code { #(bytes) } " bytes)"
                    }
                    false => {
                        " (ir_version=" code { #(ir_version) } ", " code { #(bytes) } " bytes)"
                    }
                }
            }
            @if !diagnostics.is_empty() {
                ul {
                    @for diag in diagnostics {
                        li {
                            code(&diag.code) ": " (diag.message.as_str())
                        }
                    }
                }
            }
        }
    }
}

/// Summary report emitted by `kyu vet`.
#[derive(Clone, Debug, Serialize)]
pub struct VetReport {
    /// Schema path validated against.
    pub schema: String,
    /// Optional definition selector passed via `--def`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    /// Payload files that passed validation.
    pub verified: Vec<String>,
}

impl Present for VetReport {
    fn present(&self) -> Document {
        let schema = &self.schema;
        let count = self.verified.len();
        let noun = if count == 1 { "payload" } else { "payloads" };
        doc! {
            p {
                code("kyu") " " strong("vet") " " code(schema)
                " (" code { #(count) } " " (noun) " valid)"
            }
        }
    }
}

/// Summary report emitted when `kyu schema export --out <PATH>` writes a file.
#[derive(Clone, Debug, Serialize)]
pub struct SchemaExportReport {
    /// Exported schema target (`config` or `ir`).
    #[serde(rename = "kind")]
    pub target: &'static str,
    /// Output JSON Schema file path written.
    pub output: String,
    /// Number of bytes written.
    pub bytes: usize,
}

impl Present for SchemaExportReport {
    fn present(&self) -> Document {
        let target = self.target;
        let output = &self.output;
        let bytes = self.bytes;
        doc! {
            p {
                code("kyu") " " strong("schema export") " " code(target)
                " -> " code(output) " (" code { #(bytes) } " bytes)"
            }
        }
    }
}

impl Present for InitReport {
    fn present(&self) -> Document {
        let root = &self.root;
        let files = &self.files;
        doc! {
            p {
                code("kyu") " " strong("init") " scaffolded " code { #(files.len()) }
                " files in " code(root)
            }
            ul {
                @for path in files {
                    li { code(path.as_str()) }
                }
            }
        }
    }
}

/// Unified command output rendered by [`ctl_core::App`].
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Report {
    /// Summary of schema code generation or drift check.
    Summary(SummaryReport),
    /// Summary of `kyu vet` payload validation.
    Vet(VetReport),
    /// Extracted versioned schema `IR`.
    Ir(Schema),
    /// Summary of `kyu schema export --out <PATH>`.
    SchemaFile(SchemaExportReport),
    /// Raw Draft 2020-12 JSON Schema emitted to stdout.
    SchemaJson(JsonValue),
    /// Summary of `kyu init --codegen`.
    Init(InitReport),
    /// Shell completion script output.
    Script(Script),
}

impl Present for Report {
    fn present(&self) -> Document {
        match self {
            Self::Summary(report) => report.present(),
            Self::Vet(report) => report.present(),
            Self::Ir(schema) => {
                let version = schema.ir_version;
                let cue_version = &schema.cue_version;
                let roots = schema.roots.len();
                let diagnostics = schema.diagnostics.len();
                doc! {
                    p {
                        code("kyu ir") " version=" code { #(version) }
                        " cue=" code(cue_version)
                        " roots=" code { #(roots) }
                        " diagnostics=" code { #(diagnostics) }
                    }
                }
            }
            Self::SchemaFile(report) => report.present(),
            Self::SchemaJson(value) => {
                let rendered = serde_json::to_string_pretty(value).unwrap_or_default();
                doc! {
                    code_block("json") { rendered }
                }
            }
            Self::Init(report) => report.present(),
            Self::Script(script) => script.present(),
        }
    }
}
