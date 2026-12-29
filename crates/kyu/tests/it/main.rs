//! Integration tests for `kyu::codegen`.

use std::fs;

use ctl_fixture::{fixtures, suite};
use insta::assert_snapshot;
use kyu::{
    Backend, Config, Preset, Validation,
    codegen::{Generator, Mode, sync_from_root},
    config::Layout,
};
use rstest::rstest;

#[rstest]
#[case::empty(&[], Some(Mode::Write))]
#[case::check(&["--check"], Some(Mode::Check))]
#[case::invalid(&["--bogus"], None)]
fn mode_from_args_parses_flags(#[case] args: &[&str], #[case] expected: Option<Mode>) {
    let parsed = Mode::from_args(args.iter().copied());
    if let Some(mode) = expected {
        assert_eq!(parsed.expect("args should parse"), mode);
    } else {
        let err = parsed.expect_err("unknown arg must fail");
        assert_eq!(err.code(), "kyu.codegen.invalid_args");
    }
}

#[rstest]
fn generator_builder_writes_and_checks_generated_modules() {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let root = suite.scenario("codegen_builder").seed(&tree);

    let missing_err = Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/generated")
        .preset(Preset::Serde)
        .validation(Validation::None)
        .sync(Mode::Check)
        .expect_err("missing output must report drift");
    assert_eq!(missing_err.code(), "kyu.codegen.drift");

    Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/generated")
        .preset(Preset::Serde)
        .validation(Validation::None)
        .sync(Mode::Write)
        .expect("write mode should succeed");

    let generated = fs::read_to_string(root.path().join("out/generated/service.rs"))
        .expect("service.rs should exist");
    assert_snapshot!("codegen_service_rs", generated);

    Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/generated")
        .sync(Mode::Check)
        .expect("fresh check should pass");
}

#[rstest]
fn generator_rejects_parent_traversal_paths() {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let root = suite.scenario("codegen_no_parent").seed(&tree);

    let err = Generator::builder()
        .root(root.path().to_path_buf())
        .schema("../escape.cue")
        .out_dir("out/generated")
        .sync(Mode::Write)
        .expect_err("`..` traversal must be rejected");
    assert_eq!(err.code(), "kyu.codegen.invalid_path");

    let pkg_err = Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/generated")
        .package("service")
        .sync(Mode::Write)
        .expect_err("package filter on single file must be rejected");
    assert_eq!(pkg_err.code(), "kyu.codegen.invalid_target");
}

#[rstest]
fn sync_from_root_discovers_config_targets_and_checks_drift() {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let root = suite.scenario("codegen_sync_root").seed(&tree);

    sync_from_root(root.path(), Mode::Write).expect("sync_from_root write should succeed");
    sync_from_root(root.path(), Mode::Check).expect("sync_from_root check should pass");

    let stale_tree = fixtures!("codegen_stale");
    let stale_root = suite.scenario("codegen_sync_stale").seed(&stale_tree);
    let drift =
        sync_from_root(stale_root.path(), Mode::Check).expect_err("stale fixture must drift");
    assert_eq!(drift.code(), "kyu.codegen.drift");
}

#[rstest]
fn generator_builder_options_and_error_paths() {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let root = suite.scenario("codegen_opts").seed(&tree);

    let generator = Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/custom")
        .config(Config::default())
        .backend(Backend::Pure)
        .layout(Layout::SingleFile)
        .schemars()
        .build();
    generator
        .sync(Mode::Write)
        .expect("configured builder sync should succeed");
    generator
        .sync(Mode::Check)
        .expect("configured builder check should pass");

    let dir_err = Generator::builder()
        .root(root.path())
        .schema("schemas")
        .out_dir("out/custom")
        .backend(Backend::Pure)
        .sync(Mode::Write)
        .expect_err("directory target under pure backend must fail");
    assert_eq!(dir_err.code(), "kyu.feature_disabled");

    let empty_root = suite.scenario("codegen_empty");
    let missing_targets =
        sync_from_root(empty_root.path(), Mode::Check).expect_err("empty root has no targets");
    assert_eq!(missing_targets.code(), "kyu.codegen.missing_target");
}
