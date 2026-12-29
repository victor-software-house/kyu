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
#[case::bok_newtype(
    "bok",
    "newtype",
    "#   cargo add --manifest-path codegen/Cargo.toml kyu --features bok,newtype-validation"
)]
#[case::bok_garde(
    "bok",
    "garde",
    "#   cargo add --manifest-path codegen/Cargo.toml kyu --features bok,garde"
)]
#[case::serde_garde(
    "serde",
    "garde",
    "#   cargo add --manifest-path codegen/Cargo.toml kyu --features garde"
)]
#[case::serde_none(
    "serde",
    "none",
    "#   cargo add --manifest-path codegen/Cargo.toml kyu"
)]
fn init_codegen_renders_dynamic_feature_instructions(
    #[case] preset: &str,
    #[case] validation: &str,
    #[case] expected_line: &str,
) {
    let suite = suite!();
    let root = suite.scenario(&format!("cli_init_{preset}_{validation}"));
    let cli = Cli::try_parse_from([
        "kyu",
        "init",
        "--codegen",
        "--preset",
        preset,
        "--validation",
        validation,
    ])
    .expect("init args should parse");
    let _ = execute_in(cli, root.path()).expect("init should succeed");
    let cargo_toml =
        fs::read_to_string(root.path().join("codegen/Cargo.toml")).expect("codegen Cargo.toml");
    let cmd_line = cargo_toml
        .lines()
        .nth(1)
        .expect("codegen Cargo.toml has cargo add hint on line 2");
    assert_eq!(cmd_line, expected_line);
}

#[rstest]
fn pr9_cli_review_regressions() {
    // Check `--package` on configured targets.
    let targets_tree = fixtures!("targets");
    let suite = suite!();
    let pkg_root = suite.scenario("cli_pkg_override").seed(&targets_tree);
    let pkg_cli = Cli::try_parse_from(["kyu", "generate", "--package", "other"])
        .expect("package override should parse");
    let pkg_err = execute_in(pkg_cli, pkg_root.path())
        .expect_err("--package override under pure backend must fail");
    assert_snapshot!(
        pkg_err.to_string(),
        @"target `package` filter `other` for `service.cue` requires `--backend go` on a directory schema"
    );

    // Keep `--out path.rs` as one file even under `module-per-def`.
    let basic_tree = fixtures!("basic");
    let single_root = suite.scenario("cli_single_rs_override").seed(&basic_tree);
    let single_cli = Cli::try_parse_from([
        "kyu",
        "generate",
        "--schema",
        "split.cue",
        "--out",
        "single.rs",
        "--layout",
        "module-per-def",
    ])
    .expect("single-file override args should parse");
    let _ = execute_in(single_cli, single_root.path())
        .expect("explicit .rs output must stay single-file");
    assert!(single_root.path().join("single.rs").is_file());

    // Keep emitter warnings on single-file output.
    #[cfg(feature = "newtype-validation")]
    {
        let warn_cli = Cli::try_parse_from([
            "kyu",
            "generate",
            "--schema",
            "regex_rule.cue",
            "--out",
            "regex_rule.rs",
            "--validation",
            "newtype",
            "--unsupported-rule",
            "warn",
        ])
        .expect("single-file warn args should parse");
        let Report::Summary(summary) = execute_in(warn_cli, single_root.path())
            .expect("single-file warn generate should succeed")
        else {
            panic!("expected summary report");
        };
        assert_eq!(summary.diagnostics.len(), 1);
        assert_eq!(summary.diagnostics[0].code, "kyu.emit.unsupported_rule");
    }

    // Fail on duplicate outputs before writing earlier targets.
    let err_tree = fixtures!("target_errors");
    let atomic_root = suite.scenario("cli_dup_atomic").seed(&err_tree);
    let dup_cli = Cli::try_parse_from(["kyu", "--config", "dup_atomic.toml", "generate"])
        .expect("dup_atomic args should parse");
    let dup_err = execute_in(dup_cli, atomic_root.path()).expect_err("duplicate outputs must fail");
    root_mask_settings(atomic_root.path()).bind(|| {
        assert_snapshot!(
            dup_err.to_string(),
            @"duplicate target output path `<ROOT>/dup_out/service.rs`"
        );
    });
    assert!(
        !atomic_root.path().join("first_out").exists(),
        "earlier non-colliding target must not be written before collision detection"
    );

    // Flag stale files on `check` and prune them on `generate`.
    let stale_tree = fixtures!("targets_stale");
    let stale_root = suite.scenario("cli_stale_reconcile").seed(&stale_tree);
    let check_cli = Cli::try_parse_from(["kyu", "check"]).expect("check args");
    let check_err =
        execute_in(check_cli, stale_root.path()).expect_err("stale file must fail check");
    root_mask_settings(stale_root.path()).bind(|| {
        assert_snapshot!(
            check_err.to_string(),
            @"generated module(s) out of date: `<ROOT>/generated/service.rs`, `<ROOT>/generated/stale.rs` (stale); run `kyu generate`"
        );
    });

    let gen_cli = Cli::try_parse_from(["kyu", "generate"]).expect("generate args");
    let _ = execute_in(gen_cli, stale_root.path()).expect("generate should prune stale file");
    assert!(!stale_root.path().join("generated/stale.rs").exists());
    assert!(
        stale_root
            .path()
            .join("generated/hand_written.rs")
            .is_file()
    );
    assert!(stale_root.path().join("generated/service.rs").is_file());

    let clean_check = Cli::try_parse_from(["kyu", "check"]).expect("clean check args");
    let _ = execute_in(clean_check, stale_root.path()).expect("check after prune should pass");

    // Preserve sibling generated files across separate ad-hoc `--schema` /
    // `--out` runs.
    let adhoc_root = suite.scenario("cli_adhoc_shared_dir").seed(&basic_tree);
    let first_cli = Cli::try_parse_from([
        "kyu",
        "generate",
        "--schema",
        "service.cue",
        "--out",
        "shared_gen",
    ])
    .expect("first adhoc args");
    let _ = execute_in(first_cli, adhoc_root.path()).expect("first adhoc generate should succeed");
    let second_cli = Cli::try_parse_from([
        "kyu",
        "generate",
        "--schema",
        "regex_rule.cue",
        "--out",
        "shared_gen",
    ])
    .expect("second adhoc args");
    let _ =
        execute_in(second_cli, adhoc_root.path()).expect("second adhoc generate should succeed");
    assert!(adhoc_root.path().join("shared_gen/service.rs").is_file());
    assert!(adhoc_root.path().join("shared_gen/rules.rs").is_file());
    let adhoc_check = Cli::try_parse_from([
        "kyu",
        "check",
        "--schema",
        "regex_rule.cue",
        "--out",
        "shared_gen",
    ])
    .expect("adhoc check args");
    let _ = execute_in(adhoc_check, adhoc_root.path())
        .expect("adhoc check must not report sibling files as stale");

    // Propagate schema eval errors from `kyu vet` as extract errors.
    #[cfg(feature = "vet")]
    {
        let vet_tree = fixtures!("vet");
        let vet_root = suite.scenario("cli_vet_schema_err").seed(&vet_tree);
        let broken_cli =
            Cli::try_parse_from(["kyu", "vet", "--schema", "broken.cue", "valid.json"])
                .expect("broken vet args should parse");
        let err = execute_in(broken_cli, vet_root.path())
            .expect_err("broken schema in vet must fail with eval error");
        #[cfg(feature = "diagnostics")]
        {
            let diag_err = err
                .downcast_ref::<DiagnosticError>()
                .expect("diagnostics wraps error");
            assert_ne!(diag_err.code(), "kyu.vet.failed");
        }
    }
}

#[rstest]
fn cli_enums_convert_to_config_options() {
    use kyu_cli::cli::{
        CliBackend, CliBoolMode, CliLayout, CliPreset, CliUnsupportedRule, CliValidation,
    };
    use kyu_config::{Backend, BoolMode, Layout, Preset, UnsupportedRule, ValidationMode};

    assert_eq!(Backend::from(CliBackend::Pure), Backend::Pure);
    assert_eq!(Backend::from(CliBackend::Go), Backend::Go);
    assert_eq!(Preset::from(CliPreset::Serde), Preset::Serde);
    assert_eq!(Preset::from(CliPreset::Bok), Preset::Bok);
    assert_eq!(Layout::from(CliLayout::SingleFile), Layout::SingleFile);
    assert_eq!(Layout::from(CliLayout::ModulePerPkg), Layout::ModulePerPkg);
    assert_eq!(Layout::from(CliLayout::ModulePerDef), Layout::ModulePerDef);
    assert_eq!(
        ValidationMode::from(CliValidation::None),
        ValidationMode::None
    );
    assert_eq!(
        ValidationMode::from(CliValidation::Garde),
        ValidationMode::Garde
    );
    assert_eq!(
        ValidationMode::from(CliValidation::Newtype),
        ValidationMode::Newtype
    );
    assert_eq!(BoolMode::from(CliBoolMode::Flag), BoolMode::Flag);
    assert_eq!(BoolMode::from(CliBoolMode::Param), BoolMode::Param);
    assert_eq!(
        UnsupportedRule::from(CliUnsupportedRule::Warn),
        UnsupportedRule::Warn
    );
    assert_eq!(
        UnsupportedRule::from(CliUnsupportedRule::Error),
        UnsupportedRule::Error
    );
    assert_eq!(
        UnsupportedRule::from(CliUnsupportedRule::Comment),
        UnsupportedRule::Comment
    );
}

#[rstest]
#[case::schema_stdout(&["kyu", "schema", "export", "--format", "markdown"])]
#[case::schema_file(&["kyu", "schema", "export", "--kind", "ir", "--out", "ir.schema.json", "--format", "markdown"])]
#[case::init_codegen(&["kyu", "init", "--codegen", "--format", "markdown"])]
fn markdown_reports_render_cleanly(#[case] args: &[&str]) {
    let suite = suite!();
    let root = suite.scenario("cli_md_reports");
    let base = root.path().to_path_buf();
    let code = app().run_from(args.iter().copied(), |cli| execute_in(cli, &base));
    assert_eq!(code, ExitCode::SUCCESS);
}

#[rstest]
fn markdown_multi_file_and_vet_reports_render_cleanly() {
    let suite = suite!();
    let basic_tree = fixtures!("basic");
    let multi_root = suite.scenario("cli_md_multi").seed(&basic_tree);
    let multi_base = multi_root.path().to_path_buf();
    let multi_code = app().run_from(
        [
            "kyu",
            "generate",
            "--schema",
            "split.cue",
            "--out",
            "gen_md",
            "--layout",
            "module-per-def",
            "--format",
            "markdown",
        ],
        |cli| execute_in(cli, &multi_base),
    );
    assert_eq!(multi_code, ExitCode::SUCCESS);

    #[cfg(feature = "vet")]
    {
        let vet_tree = fixtures!("vet");
        let vet_root = suite.scenario("cli_md_vet").seed(&vet_tree);
        let vet_base = vet_root.path().to_path_buf();
        let vet_code = app().run_from(
            [
                "kyu",
                "vet",
                "--schema",
                "service.cue",
                "--def",
                "#Config",
                "valid.json",
                "--format",
                "markdown",
            ],
            |cli| execute_in(cli, &vet_base),
        );
        assert_eq!(vet_code, ExitCode::SUCCESS);
    }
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
