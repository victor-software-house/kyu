//! Integration tests for the `kyu` CLI binary.

use std::process::ExitCode;

use ctl_fixture::{fixtures, suite};
use insta::assert_snapshot;
use kyu_cli::{SummaryReport, app, execute};
use rstest::rstest;

#[rstest]
fn generate_check_and_ir_run_cleanly_on_fixture() {
    let tree = fixtures!("basic");
    let suite = suite!();
    let root = suite.scenario("cli_verbs").seed(&tree);
    let schema = root.path().join("service.cue");
    let schema_arg = schema.to_str().expect("utf-8 fixture path");

    let gen_code = app().run_from(
        [
            "kyu", "generate", "--schema", schema_arg, "--format", "json",
        ],
        execute,
    );
    let check_code = app().run_from(
        ["kyu", "check", "--schema", schema_arg, "--format", "json"],
        execute,
    );
    let ir_code = app().run_from(["kyu", "ir", schema_arg, "--format", "json"], execute);

    assert_eq!(gen_code, ExitCode::SUCCESS);
    assert_eq!(check_code, ExitCode::SUCCESS);
    assert_eq!(ir_code, ExitCode::SUCCESS);
}

#[rstest]
fn skill_describe_and_completion_exit_cleanly() {
    let skill_code = app().run_from(["kyu", "skill", "--stub"], execute);
    let describe_code = app().run_from(["kyu", "describe"], execute);
    let comp_code = app().run_from(["kyu", "completion", "zsh"], execute);
    assert_eq!(skill_code, ExitCode::SUCCESS);
    assert_eq!(describe_code, ExitCode::SUCCESS);
    assert_eq!(comp_code, ExitCode::SUCCESS);
}

#[rstest]
fn summary_report_serializes_cleanly() {
    let report = SummaryReport {
        command: "generate",
        ir_version: 1,
        bytes: 42,
    };
    let json = serde_json::to_string_pretty(&report).expect("report should serialize");
    assert_snapshot!(
        json,
        @r#"
    {
      "command": "generate",
      "ir_version": 1,
      "bytes": 42
    }
    "#
    );
}
