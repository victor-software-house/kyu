//! Integration tests for `kyu::codegen`, `kyu::build_rs`, and `cue vet`
//! round-trips.

#[cfg(feature = "build-rs")]
mod build_rs;
#[cfg(all(
    feature = "macros",
    feature = "vet",
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
mod vet_roundtrip;

use std::fs;

use ctl_fixture::{fixtures, suite};
use insta::assert_snapshot;
use kyu::{
    Backend, Config, Preset, Validation,
    codegen::{Generator, Mode, sync_from_root, sync_from_root_report},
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
        .build();
    generator
        .sync(Mode::Write)
        .expect("configured builder sync should succeed");
    generator
        .sync(Mode::Check)
        .expect("configured builder check should pass");

    let schemars_res = Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/schemars")
        .schemars()
        .sync(Mode::Write);
    if cfg!(feature = "schemars") {
        schemars_res.expect("schemars feature enabled should emit cleanly");
    } else if let Err(err) = schemars_res {
        // Standalone `cargo test -p kyu` compiles `kyu-emit` without
        // `schemars`, while unified workspace test runs activate
        // `kyu-emit/schemars` via `kyu-cli`.
        assert_eq!(err.code(), "kyu.emit.feature_disabled");
    }

    let dir_err = Generator::builder()
        .root(root.path())
        .schema("schemas")
        .out_dir("out/custom")
        .backend(Backend::Pure)
        .sync(Mode::Write)
        .expect_err("directory target under pure backend must fail");
    let expected_dir_code = if cfg!(feature = "go") {
        "kyu.codegen.invalid_target"
    } else {
        "kyu.feature_disabled"
    };
    assert_eq!(dir_err.code(), expected_dir_code);

    let empty_root = suite.scenario("codegen_empty");
    let missing_targets =
        sync_from_root(empty_root.path(), Mode::Check).expect_err("empty root has no targets");
    assert_eq!(missing_targets.code(), "kyu.codegen.missing_target");
}

#[rstest]
fn sync_from_root_rejects_colliding_target_outputs() {
    let tree = fixtures!("codegen_collision");
    let suite = suite!();
    let root = suite.scenario("codegen_collision").seed(&tree);

    let err = sync_from_root(root.path(), Mode::Write)
        .expect_err("targets emitting to the same path must fail");
    assert_eq!(err.code(), "kyu.codegen.invalid_target");
}

#[rstest]
fn sync_reconciles_stale_generated_files_without_touching_handwritten_files() {
    let tree = fixtures!("codegen_stale_extra");
    let suite = suite!();
    let root = suite.scenario("codegen_stale_extra").seed(&tree);

    let report = sync_from_root_report(root.path(), Mode::Write)
        .expect("write should prune stale generated files");
    assert_eq!(report.files.len(), 1);
    assert!(!root.path().join("out/generated/stale_old.rs").exists());
    assert!(root.path().join("out/generated/hand_written.rs").exists());

    sync_from_root(root.path(), Mode::Check).expect("fresh check after pruning should pass");

    let check_root = suite.scenario("codegen_stale_extra_check").seed(&tree);
    let drift = sync_from_root(check_root.path(), Mode::Check)
        .expect_err("stale generated file must trigger drift");
    assert_eq!(drift.code(), "kyu.codegen.drift");
}

#[rstest]
#[case::empty("")]
#[case::rooted("/out")]
fn generator_rejects_empty_or_rooted_paths(#[case] bad_out: &str) {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let root = suite.scenario("codegen_bad_paths").seed(&tree);

    let err = Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir(bad_out)
        .sync(Mode::Write)
        .expect_err("empty or rooted path must be rejected");
    assert_eq!(err.code(), "kyu.codegen.invalid_path");
}

#[rstest]
fn custom_header_without_generated_marker_never_prunes_handwritten_files() {
    let tree = fixtures!("codegen_custom_header");
    let suite = suite!();
    let root = suite.scenario("codegen_custom_header").seed(&tree);

    sync_from_root(root.path(), Mode::Write).expect("write with custom header should succeed");
    assert!(root.path().join("out/generated/service.rs").exists());
    assert!(root.path().join("out/generated/hand_written.rs").exists());
    sync_from_root(root.path(), Mode::Check)
        .expect("check must not flag handwritten file sharing a custom header");
}

#[rstest]
fn separate_generators_sharing_out_dir_preserve_each_other() {
    let tree = fixtures!("codegen_shared_dir");
    let suite = suite!();
    let root = suite.scenario("codegen_shared_dir").seed(&tree);

    Generator::builder()
        .root(root.path())
        .schema("schemas/alpha.cue")
        .out_dir("out/generated")
        .sync(Mode::Write)
        .expect("alpha write should succeed");
    Generator::builder()
        .root(root.path())
        .schema("schemas/beta.cue")
        .out_dir("out/generated")
        .sync(Mode::Write)
        .expect("beta write should succeed");

    assert!(root.path().join("out/generated/alpha.rs").exists());
    assert!(root.path().join("out/generated/beta.rs").exists());

    Generator::builder()
        .root(root.path())
        .schema("schemas/alpha.cue")
        .out_dir("out/generated")
        .sync(Mode::Check)
        .expect("alpha check must not treat beta.rs as stale");
    Generator::builder()
        .root(root.path())
        .schema("schemas/beta.cue")
        .out_dir("out/generated")
        .sync(Mode::Check)
        .expect("beta check must not treat alpha.rs as stale");
}

#[rstest]
fn provenance_prunes_own_orphans_without_touching_sibling_targets() {
    let tree = fixtures!("codegen_stale_extra");
    let suite = suite!();
    let root = suite.scenario("codegen_provenance").seed(&tree);

    Generator::builder()
        .root(root.path())
        .schema("schemas/service.cue")
        .out_dir("out/generated")
        .sync(Mode::Write)
        .expect("single generator must prune its own stale_old.rs");
    assert!(!root.path().join("out/generated/stale_old.rs").exists());
    assert!(root.path().join("out/generated/hand_written.rs").exists());

    let shared = fixtures!("codegen_shared_dir");
    let shared_root = suite.scenario("codegen_sync_and_gen").seed(&shared);
    Generator::builder()
        .root(shared_root.path())
        .schema("schemas/beta.cue")
        .out_dir("out/generated")
        .sync(Mode::Write)
        .expect("standalone beta generator should write beta.rs");
    Generator::builder()
        .root(shared_root.path())
        .schema("schemas/alpha.cue")
        .out_dir("out/generated")
        .sync(Mode::Write)
        .expect("alpha generator must preserve beta.rs from a different schema");
    assert!(shared_root.path().join("out/generated/alpha.rs").exists());
    assert!(shared_root.path().join("out/generated/beta.rs").exists());
}

#[rstest]
fn standalone_custom_header_and_config_legacy_orphan_reconciliation() {
    let shared = fixtures!("codegen_shared_dir");
    let suite = suite!();
    let custom_root = suite.scenario("codegen_custom_standalone").seed(&shared);
    let custom_cfg = Config::default().with_header(vec![String::from("// @generated custom")]);

    Generator::builder()
        .root(custom_root.path())
        .schema("schemas/alpha.cue")
        .out_dir("out/generated")
        .config(custom_cfg.clone())
        .sync(Mode::Write)
        .expect("alpha custom header write");
    Generator::builder()
        .root(custom_root.path())
        .schema("schemas/beta.cue")
        .out_dir("out/generated")
        .config(custom_cfg)
        .sync(Mode::Write)
        .expect("beta custom header write must preserve alpha.rs");
    assert!(custom_root.path().join("out/generated/alpha.rs").exists());
    assert!(custom_root.path().join("out/generated/beta.rs").exists());

    let cfg_tree = fixtures!("codegen_legacy_orphan");
    let legacy_root = suite.scenario("codegen_legacy_orphan").seed(&cfg_tree);
    let out_dir = legacy_root.path().join("src/generated");

    sync_from_root(legacy_root.path(), Mode::Write)
        .expect("config sync should prune legacy and removed-target orphans");
    assert!(!out_dir.join("legacy_orphan.rs").exists());
    assert!(!out_dir.join("removed_target.rs").exists());
    assert!(out_dir.join("hand_written.rs").exists());
    assert!(out_dir.join("service.rs").exists());
}
