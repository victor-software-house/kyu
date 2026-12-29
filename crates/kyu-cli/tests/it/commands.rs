//! Tests for `kyu` verbs (`vet`, `schema export`, `init`, `--input`, and
//! errors).

use std::{fs, process::ExitCode};

use clap::Parser as _;
#[cfg(feature = "diagnostics")]
use ctl_core::{
    ColorMode,
    diagnostic::{Diagnostic, DiagnosticError, DiagnosticRenderConfig, render_diagnostic},
};
use ctl_fixture::{fixtures, suite};
use insta::assert_snapshot;
use kyu_cli::{Report, app, cli::Cli, execute_in};
use rstest::rstest;
use serde_json::Value as JsonValue;

use crate::root_mask_settings;

#[rstest]
#[cfg(all(feature = "bok", feature = "newtype-validation", feature = "schemars"))]
fn generate_applies_preset_overrides_and_multi_file_directory_layout() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_preset_multi").seed(&tree);

    let cli = Cli::try_parse_from([
        "kyu",
        "generate",
        "--schema",
        "split.cue",
        "--out",
        "generated",
        "--preset",
        "bok",
        "--validation",
        "newtype",
        "--schemars",
        "--layout",
        "module-per-def",
        "--bool-mode",
        "flag",
        "--unsupported-rule",
        "comment",
    ])
    .expect("generate override flags should parse");
    let report = execute_in(cli, root.path()).expect("multi-file preset generate should succeed");
    let Report::Summary(summary) = report else {
        panic!("expected summary report");
    };
    assert_eq!(summary.command, "generate");
    assert!(summary.outputs.len() >= 2);
    assert!(root.path().join("generated/mod.rs").is_file());
    assert!(root.path().join("generated/config.rs").is_file());

    let check_cli = Cli::try_parse_from([
        "kyu",
        "check",
        "--schema",
        "split.cue",
        "--out",
        "generated",
        "--preset",
        "bok",
        "--validation",
        "newtype",
        "--schemars",
        "--layout",
        "module-per-def",
        "--bool-mode",
        "flag",
        "--unsupported-rule",
        "comment",
    ])
    .expect("check override flags should parse");
    let _ = execute_in(check_cli, root.path()).expect("matching check should pass");
}

#[rstest]
#[cfg(feature = "vet")]
fn vet_accepts_valid_payload_and_rejects_invalid_payload() {
    let tree = fixtures!("vet");
    let suite = suite!();
    let root = suite.scenario("cli_vet").seed(&tree);

    let ok_cli = Cli::try_parse_from([
        "kyu",
        "vet",
        "--schema",
        "service.cue",
        "--def",
        "#Config",
        "valid.json",
    ])
    .expect("vet args should parse");
    let report = execute_in(ok_cli, root.path()).expect("valid JSON should pass cue vet");
    let Report::Vet(vet) = report else {
        panic!("expected vet report");
    };
    assert_eq!(vet.verified.len(), 1);
    assert_eq!(vet.definition.as_deref(), Some("#Config"));

    let bad_cli = Cli::try_parse_from([
        "kyu",
        "vet",
        "--schema",
        "service.cue",
        "--def",
        "#Config",
        "invalid.json",
    ])
    .expect("vet bad args should parse");
    let err = execute_in(bad_cli, root.path()).expect_err("invalid JSON must fail cue vet");
    #[cfg(feature = "diagnostics")]
    {
        let diag_err = err
            .downcast_ref::<DiagnosticError>()
            .expect("diagnostics feature wraps errors as DiagnosticError");
        assert_eq!(diag_err.code(), "kyu.vet.failed");
    }
    #[cfg(not(feature = "diagnostics"))]
    {
        let cli_err = err
            .downcast_ref::<kyu_cli::CliError>()
            .expect("cli error expected");
        assert_eq!(cli_err.code(), "kyu.vet.failed");
    }
}

#[rstest]
#[case::config("config", "kyu.schema.json")]
#[case::ir("ir", "kyu-ir.schema.json")]
fn schema_export_writes_valid_json_schema_and_supports_stdout(
    #[case] kind: &str,
    #[case] out_name: &str,
) {
    let suite = suite!();
    let scenario = format!("cli_schema_export_{kind}");
    let root = suite.scenario(&scenario);

    let stdout_cli = Cli::try_parse_from(["kyu", "schema", "export", "--kind", kind])
        .expect("schema export stdout args should parse");
    let Report::SchemaJson(json_val) =
        execute_in(stdout_cli, root.path()).expect("stdout schema export should succeed")
    else {
        panic!("expected SchemaJson report");
    };
    assert!(json_val.get("$schema").is_some());
    assert!(json_val.get("title").is_some());

    let file_cli =
        Cli::try_parse_from(["kyu", "schema", "export", "--kind", kind, "--out", out_name])
            .expect("schema export file args should parse");
    let Report::SchemaFile(file_report) =
        execute_in(file_cli, root.path()).expect("file schema export should succeed")
    else {
        panic!("expected SchemaFile report");
    };
    assert_eq!(file_report.target, kind);
    assert!(file_report.bytes > 0);
    let raw = fs::read_to_string(root.path().join(out_name)).expect("exported schema file");
    let parsed: JsonValue = serde_json::from_str(&raw).expect("valid JSON schema");
    assert!(parsed.get("properties").is_some());
}

#[rstest]
fn init_codegen_scaffolds_workspace_files_and_guards_overwrites() {
    let suite = suite!();
    let root = suite.scenario("cli_init_codegen");

    let cli = Cli::try_parse_from([
        "kyu",
        "init",
        "--codegen",
        "--preset",
        "bok",
        "--validation",
        "newtype",
        "--cue-tool",
    ])
    .expect("init args should parse");
    let Report::Init(report) = execute_in(cli, root.path()).expect("init should succeed") else {
        panic!("expected Init report");
    };
    assert_eq!(
        report.files,
        vec![
            "codegen/Cargo.toml",
            "codegen/src/main.rs",
            "mise-tasks/codegen.toml",
            "examples/generate_tool.cue",
        ]
    );
    let main_rs =
        fs::read_to_string(root.path().join("codegen/src/main.rs")).expect("codegen main.rs");
    assert_snapshot!("init_codegen_main_rs", main_rs);

    let repeat_cli = Cli::try_parse_from(["kyu", "init", "--codegen"]).expect("repeat args");
    let err =
        execute_in(repeat_cli, root.path()).expect_err("re-running init without --force must fail");
    root_mask_settings(root.path()).bind(|| {
        assert_snapshot!(
            err.to_string(),
            @"refusing to overwrite existing file `<ROOT>/codegen/Cargo.toml`; pass `--force` to replace"
        );
    });

    let force_cli =
        Cli::try_parse_from(["kyu", "init", "--codegen", "--force"]).expect("force args");
    let _ = execute_in(force_cli, root.path()).expect("init --force should overwrite cleanly");
}

#[rstest]
fn declared_yaml_input_document_drives_generate_command() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_input_doc").seed(&tree);
    let options_yaml = root.path().join("options.yaml");
    let base = root.path().to_path_buf();

    let code = app().run_from(
        [
            "kyu",
            "generate",
            "--input",
            options_yaml.to_str().expect("utf-8 options.yaml"),
            "--format",
            "json",
        ],
        |cli| execute_in(cli, &base),
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(root.path().join("generated/service.rs").is_file());
}

#[rstest]
#[cfg(feature = "diagnostics")]
fn structured_diagnostics_render_terminal_and_ansi_free_json_envelope() {
    let tree = fixtures!("ambiguous");
    let suite = suite!();
    let root = suite.scenario("cli_diag_render").seed(&tree);
    let cli = Cli::try_parse_from(["kyu", "generate"]).expect("args should parse");
    let err = execute_in(cli, root.path()).expect_err("ambiguous config must fail");

    let diag_err = err
        .downcast_ref::<DiagnosticError>()
        .expect("diagnostics feature must wrap errors as DiagnosticError");
    let diag: &Diagnostic = diag_err.diagnostic();
    assert_eq!(diag.code(), "kyu.config.ambiguous_file");
    assert_eq!(diag.exit_code().get(), 2);

    let terminal = render_diagnostic(
        diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(88),
    );
    root_mask_settings(root.path()).bind(|| {
        assert_snapshot!("diag_ambiguous_terminal", terminal);
    });

    let body = diag.to_error_body("kyu");
    let json = serde_json::to_string_pretty(&body).expect("error body json");
    assert!(!json.contains('\x1b'), "JSON error must never contain ANSI");
    root_mask_settings(root.path()).bind(|| {
        assert_snapshot!("diag_ambiguous_json", json);
    });

    // Check that bad `@rust` attrs render source spans.
    let bad_tree = fixtures!("bad_attr");
    let bad_root = suite.scenario("cli_diag_span").seed(&bad_tree);
    let span_cli = Cli::try_parse_from([
        "kyu",
        "generate",
        "--schema",
        "bad_attr.cue",
        "--out",
        "out.rs",
    ])
    .expect("args should parse");
    let span_err = execute_in(span_cli, bad_root.path()).expect_err("bad @rust attr must fail");
    let span_diag = span_err
        .downcast_ref::<DiagnosticError>()
        .expect("spanned diagnostic")
        .diagnostic();
    assert_eq!(span_diag.code(), "kyu.attr.unknown_key");
    let spanned_terminal = render_diagnostic(
        span_diag,
        DiagnosticRenderConfig::new()
            .with_color(ColorMode::Never)
            .with_width(88),
    );
    root_mask_settings(bad_root.path()).bind(|| {
        assert_snapshot!("diag_spanned_attr_terminal", spanned_terminal);
    });
}
