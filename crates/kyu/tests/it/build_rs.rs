//! Integration tests for `kyu::build_rs`.

use std::fs;

use ctl_fixture::{fixtures, suite};
use insta::assert_snapshot;
use kyu::{Backend, Preset, Validation, build_rs::Generator, config::Layout};
use rstest::rstest;

#[rstest]
fn build_rs_generates_single_file_and_tracks_rerun_paths() {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let manifest_dir = suite.scenario("build_rs_single").seed(&tree);
    let out_dir = suite.scenario("build_rs_single_out");

    let report = Generator::builder()
        .schema("schemas/service.cue")
        .out_file("service.rs")
        .preset(Preset::Serde)
        .validation(Validation::None)
        .generate_in(manifest_dir.path(), out_dir.path())
        .expect("single-file build_rs generation should succeed");

    assert_eq!(report.written, vec![out_dir.path().join("service.rs")]);
    assert_eq!(
        report.rerun_files,
        vec![
            manifest_dir.path().join(".config/kyu.toml"),
            manifest_dir.path().join("schemas/service.cue"),
        ]
    );
    assert!(report.rerun_envs.contains(&"KYU_PRESET"));

    let written = fs::read_to_string(out_dir.path().join("service.rs")).expect("service.rs");
    assert_snapshot!("build_rs_service_rs", written);
}

#[rstest]
fn build_rs_cascades_cargo_metadata_and_emits_multi_file_directory() {
    let tree = fixtures!("build_rs_cargo_meta");
    let suite = suite!();
    let manifest_dir = suite.scenario("build_rs_cargo_meta").seed(&tree);
    let out_dir = suite.scenario("build_rs_cargo_meta_out");

    let report = Generator::builder()
        .schema("schemas/split.cue")
        .out_dir("generated")
        .backend(Backend::Pure)
        .layout(Layout::ModulePerDef)
        .generate_in(manifest_dir.path(), out_dir.path())
        .expect("multi-file build_rs generation should succeed");

    assert_eq!(report.written.len(), 3);
    assert!(out_dir.path().join("generated/mod.rs").is_file());
    assert!(out_dir.path().join("generated/alpha.rs").is_file());
    assert!(out_dir.path().join("generated/beta.rs").is_file());
    assert!(
        report
            .rerun_files
            .contains(&manifest_dir.path().join("Cargo.toml"))
    );

    let alpha = fs::read_to_string(out_dir.path().join("generated/alpha.rs")).expect("alpha.rs");
    assert_snapshot!("build_rs_split_alpha_no_docs_rs", alpha);
}

#[rstest]
#[case::escape_schema("../escape.cue", "out.rs")]
#[case::escape_out("schemas/service.cue", "../escape.rs")]
#[case::empty_schema("", "out.rs")]
#[case::absolute_out("schemas/service.cue", "/tmp/out.rs")]
fn build_rs_rejects_escaping_paths(#[case] schema: &str, #[case] out_file: &str) {
    let tree = fixtures!("codegen");
    let suite = suite!();
    let manifest_dir = suite.scenario("build_rs_escape").seed(&tree);
    let out_dir = suite.scenario("build_rs_escape_out");

    let err = Generator::builder()
        .schema(schema)
        .out_file(out_file)
        .generate_in(manifest_dir.path(), out_dir.path())
        .expect_err("escaping path must be rejected");
    assert_eq!(err.code(), "kyu.codegen.invalid_path");
}
