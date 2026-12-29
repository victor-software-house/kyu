//! Integration tests for the `kyu` CLI binary.

mod commands;

use std::{fs, path::Path, process::ExitCode};

use clap::Parser as _;
use ctl_fixture::{fixtures, suite};
use insta::{Settings, assert_snapshot};
use kyu_cli::{Report, SummaryReport, app, cli::Cli, execute, execute_in};
#[cfg(feature = "go")]
use kyu_ir::{IR_VERSION, SchemaId};
use rstest::{Context, rstest};

fn root_mask_settings(root: &Path) -> Settings {
    let mut settings = Settings::clone_current();
    settings.add_filter(&regex_escape(&root.display().to_string()), "<ROOT>");
    settings
}

fn case_root_mask_settings(ctx: &Context, root: &Path) -> Settings {
    let mut settings = root_mask_settings(root);
    if let Some(desc) = ctx.description {
        settings.set_snapshot_suffix(desc);
    }
    settings.set_prepend_module_to_snapshot(false);
    settings
}

fn regex_escape(raw: &str) -> String {
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

#[rstest]
fn generate_writes_output_and_check_accepts_fresh_output() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_generate_fresh").seed(&tree);
    let schema = root.path().join("service.cue");
    let out = root.path().join("out/service.rs");
    let schema_arg = schema.to_str().expect("utf-8 schema path");
    let out_arg = out.to_str().expect("utf-8 output path");

    let gen_code = app().run_from(
        [
            "kyu", "generate", "--schema", schema_arg, "--out", out_arg, "--format", "json",
        ],
        execute,
    );
    assert_eq!(gen_code, ExitCode::SUCCESS);
    let written = fs::read_to_string(&out).expect("generate must write output file");
    assert_snapshot!("cli_generate_service_rs", written);

    let clean_check = app().run_from(
        [
            "kyu", "check", "--schema", schema_arg, "--out", out_arg, "--format", "json",
        ],
        execute,
    );
    assert_eq!(clean_check, ExitCode::SUCCESS);
}

#[rstest]
#[case::missing_output("out/service.rs")]
#[case::stale_output("stale.rs")]
fn check_fails_when_output_is_missing_or_stale(#[case] out_rel: &str) {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_check_drift").seed(&tree);
    let schema = root.path().join("service.cue");
    let out = root.path().join(out_rel);
    let schema_arg = schema.to_str().expect("utf-8 schema path");
    let out_arg = out.to_str().expect("utf-8 output path");

    let code = app().run_from(
        [
            "kyu", "check", "--schema", schema_arg, "--out", out_arg, "--format", "json",
        ],
        execute,
    );
    assert_ne!(code, ExitCode::SUCCESS);
}

#[rstest]
fn config_flag_applies_settings() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_config_apply").seed(&tree);
    let schema = root.path().join("service.cue");
    let out = root.path().join("service.rs");
    let cfg = root.path().join("configs/kyu.toml");

    let schema_arg = schema.to_str().expect("utf-8 schema path");
    let out_arg = out.to_str().expect("utf-8 output path");
    let cfg_arg = cfg.to_str().expect("utf-8 config path");

    let ok_code = app().run_from(
        [
            "kyu", "--config", cfg_arg, "generate", "--schema", schema_arg, "--out", out_arg,
            "--format", "json",
        ],
        execute,
    );
    assert_eq!(ok_code, ExitCode::SUCCESS);
    let written = fs::read_to_string(&out).expect("generated file should exist");
    assert_snapshot!("cli_generate_config_no_docs_rs", written);
}

#[rstest]
fn config_flag_rejects_missing_file() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_config_missing").seed(&tree);
    let schema = root.path().join("service.cue");
    let out = root.path().join("service.rs");
    let missing_cfg = root.path().join("configs/missing.toml");

    let code = app().run_from(
        [
            "kyu",
            "--config",
            missing_cfg.to_str().expect("utf-8 missing config path"),
            "generate",
            "--schema",
            schema.to_str().expect("utf-8 schema path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ],
        execute,
    );
    assert_ne!(code, ExitCode::SUCCESS);
}

#[rstest]
fn discovers_standalone_config_targets() {
    let tree = fixtures!("targets");
    let suite = suite!();
    let root = suite.scenario("cli_targets").seed(&tree);

    let gen_cli = Cli::try_parse_from(["kyu", "generate"]).expect("generate args should parse");
    let gen_report = execute_in(gen_cli, root.path()).expect("configured target should generate");
    assert!(matches!(gen_report, Report::Summary(_)));
    let written = fs::read_to_string(root.path().join("generated/service.rs"))
        .expect("target output file should be written");
    assert_snapshot!("cli_generate_targets_service_rs", written);

    let check_cli = Cli::try_parse_from(["kyu", "check"]).expect("check args should parse");
    let check_report = execute_in(check_cli, root.path()).expect("fresh target check should pass");
    assert!(matches!(check_report, Report::Summary(_)));
}

#[rstest]
fn rejects_ambiguous_standalone_config_siblings() {
    let tree = fixtures!("ambiguous");
    let suite = suite!();
    let root = suite.scenario("cli_ambiguous").seed(&tree);
    let cli = Cli::try_parse_from(["kyu", "generate"]).expect("generate args should parse");
    let err = execute_in(cli, root.path()).expect_err("ambiguous siblings must fail");
    root_mask_settings(root.path()).bind(|| {
        assert_snapshot!(
            err.to_string(),
            @"ambiguous config files at the same scope: `<ROOT>/.config/kyu.toml` and `<ROOT>/kyu.toml`; pass `--config` or set `config`"
        );
    });
}

#[rstest]
fn generate_and_check_surface_schema_diagnostics() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_empty_diag").seed(&tree);
    let schema = root.path().join("empty.cue");
    let out = root.path().join("empty.rs");
    let schema_arg = schema.to_str().expect("utf-8 schema path");
    let out_arg = out.to_str().expect("utf-8 output path");

    let gen_cli = Cli::try_parse_from([
        "kyu", "generate", "--schema", schema_arg, "--out", out_arg, "--format", "markdown",
    ])
    .expect("args should parse");
    let report = execute_in(gen_cli, root.path()).expect("empty schema warns without failing");
    let Report::Summary(summary) = report else {
        panic!("expected summary report");
    };
    assert_eq!(summary.diagnostics.len(), 1);
    assert_eq!(summary.diagnostics[0].code, "kyu.pure.empty_source");

    let md_code = app().run_from(
        [
            "kyu", "check", "--schema", schema_arg, "--out", out_arg, "--format", "markdown",
        ],
        execute,
    );
    assert_eq!(md_code, ExitCode::SUCCESS);
}

#[rstest]
#[case::generate_missing_schema(&["kyu", "generate"])]
#[case::check_missing_schema(&["kyu", "check"])]
#[case::generate_missing_out(&["kyu", "generate", "--schema", "service.cue"])]
#[case::check_missing_out(&["kyu", "check", "--schema", "service.cue"])]
fn missing_schema_or_output_fails_cleanly(#[case] args: &[&str]) {
    let code = app().run_from(args.iter().copied(), execute);
    assert_ne!(code, ExitCode::SUCCESS);
}

#[rstest]
fn ir_command_returns_schema_ir_document() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_ir").seed(&tree);
    let schema = root.path().join("service.cue");
    let schema_arg = schema.to_str().expect("utf-8 schema path");

    let parsed = Cli::try_parse_from(["kyu", "ir", "dump", schema_arg, "--format", "json"])
        .expect("ir dump args should parse");
    let report = execute(parsed).expect("ir dump command should succeed");
    assert!(matches!(report, Report::Ir(_)));
    let json = serde_json::to_string_pretty(&report).expect("ir report should serialize");
    root_mask_settings(root.path()).bind(|| {
        assert_snapshot!("ir_command_service_json", json);
    });

    let pretty_ir = app().run_from(
        ["kyu", "ir", "dump", schema_arg, "--format", "markdown"],
        execute,
    );
    assert_eq!(pretty_ir, ExitCode::SUCCESS);
}

#[rstest]
fn generate_renders_markdown_summary() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_md").seed(&tree);
    let schema = root.path().join("service.cue");
    let out = root.path().join("generated.rs");

    let code = app().run_from(
        [
            "kyu",
            "generate",
            "--schema",
            schema.to_str().expect("utf-8 schema path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
            "--format",
            "markdown",
        ],
        execute,
    );
    assert_eq!(code, ExitCode::SUCCESS);
}

#[rstest]
#[case::unknown_ini("configs/bad.ini", false)]
#[case::yaml("configs/kyu.yaml", cfg!(feature = "yaml-config"))]
#[case::json("configs/kyu.json", cfg!(feature = "json-config"))]
#[case::cue("configs/kyu.cue", cfg!(feature = "cue-config"))]
fn config_file_formats_respect_enabled_features(
    #[case] cfg_rel: &str,
    #[case] expect_success: bool,
) {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_cfg_fmt").seed(&tree);
    let schema = root.path().join("service.cue");
    let out = root.path().join("generated.rs");
    let cfg = root.path().join(cfg_rel);

    let code = app().run_from(
        [
            "kyu",
            "--config",
            cfg.to_str().expect("utf-8 config path"),
            "generate",
            "--schema",
            schema.to_str().expect("utf-8 schema path"),
            "--out",
            out.to_str().expect("utf-8 output path"),
        ],
        execute,
    );
    assert_eq!(code == ExitCode::SUCCESS, expect_success);
}

#[cfg(feature = "go")]
#[rstest]
fn go_backend_config_extracts_real_go_cue_ir() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_go_cfg").seed(&tree);
    let schema = root.path().join("service.cue");
    let go_cfg = root.path().join("configs/go.toml");

    let parsed = Cli::try_parse_from([
        "kyu",
        "--config",
        go_cfg.to_str().expect("utf-8 go config path"),
        "ir",
        "dump",
        schema.to_str().expect("utf-8 schema path"),
        "--format",
        "json",
    ])
    .expect("go ir args should parse");
    let report = execute(parsed).expect("go backend should extract real CUE IR");
    let Report::Ir(ir) = report else {
        panic!("expected IR report");
    };
    assert_eq!(ir.ir_version, IR_VERSION);
    assert_eq!(ir.cue_version, "v0.18.1");
    assert_eq!(ir.roots, [SchemaId::new("service.#Config")]);
}

#[cfg(feature = "go")]
#[rstest]
fn go_backend_rejects_package_filter_on_single_file_target() {
    let tree = fixtures!("target_errors");
    let suite = suite!();
    let root = suite.scenario("cli_go_pkg_file").seed(&tree);
    let cli = Cli::try_parse_from(["kyu", "--config", "go_pkg_file.toml", "generate"])
        .expect("args should parse");
    let err = execute_in(cli, root.path())
        .expect_err("package filter on single file must fail even with go backend");
    root_mask_settings(root.path()).bind(|| {
        assert_snapshot!(
            err.to_string(),
            @"target `package` filter `wrong` for `<ROOT>/a/service.cue` requires `--backend go` on a directory schema"
        );
    });
}

#[rstest]
#[case::skill_full(&["kyu", "skill"])]
#[case::skill_stub(&["kyu", "skill", "--stub"])]
#[case::skill_topic_config(&["kyu", "skill", "config"])]
#[case::skill_topic_presets(&["kyu", "skill", "presets"])]
#[case::skill_topic_workflows(&["kyu", "skill", "workflows"])]
#[case::skill_topic_diagnostics(&["kyu", "skill", "diagnostics"])]
#[case::describe(&["kyu", "describe"])]
#[case::usage_spec(&["kyu", "--usage-spec"])]
#[case::completion_zsh(&["kyu", "completion", "zsh"])]
fn built_in_cli_surfaces_exit_cleanly(#[case] args: &[&str]) {
    let code = app().run_from(args.iter().copied(), execute);
    assert_eq!(code, ExitCode::SUCCESS);
}

#[rstest]
#[case::duplicate_output(&["kyu", "--config", "dup.toml", "generate"])]
#[case::package_filter(&["kyu", "--config", "pkg.toml", "generate"])]
#[case::directory_schema(&["kyu", "generate", "--schema", "a", "--out", "out.rs"])]
#[case::multi_target_drift(&["kyu", "--config", "multi.toml", "check"])]
fn target_error_cases_report_exact_diagnostics(#[context] ctx: Context, #[case] args: &[&str]) {
    let tree = fixtures!("target_errors");
    let suite = suite!();
    let root = suite.scenario("cli_target_err").seed(&tree);
    let cli = Cli::try_parse_from(args.iter().copied()).expect("args should parse");
    let err = execute_in(cli, root.path()).expect_err("invalid target setup must fail");
    case_root_mask_settings(&ctx, root.path()).bind(|| assert_snapshot!(err.to_string()));
}

#[rstest]
fn execute_in_resolves_relative_schema_and_out_against_base_dir() {
    let tree = fixtures!("target_errors");
    let suite = suite!();
    let root = suite.scenario("cli_rel_paths").seed(&tree);
    let cli = Cli::try_parse_from([
        "kyu",
        "generate",
        "--schema",
        "a/service.cue",
        "--out",
        "rel/service.rs",
    ])
    .expect("relative args should parse");
    execute_in(cli, root.path()).expect("relative schema/out should resolve against base_dir");
    assert!(root.path().join("rel/service.rs").is_file());
}

#[rstest]
fn summary_report_serializes_cleanly() {
    let report = SummaryReport {
        command: "generate",
        output: String::from("src/generated.rs"),
        outputs: Vec::new(),
        ir_version: 1,
        bytes: 42,
        diagnostics: Vec::new(),
    };
    let json = serde_json::to_string_pretty(&report).expect("report should serialize");
    assert_snapshot!(
        json,
        @r#"
    {
      "command": "generate",
      "output": "src/generated.rs",
      "ir_version": 1,
      "bytes": 42
    }
    "#
    );
}
