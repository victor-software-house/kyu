use std::path::Path;

use ctl_fixture::{fixtures, suite};
#[cfg(feature = "cargo-metadata")]
use indoc::indoc;
#[cfg(feature = "toml")]
use insta::{Settings, assert_snapshot};
use rstest::rstest;

use super::*;

#[cfg(feature = "toml")]
#[rstest]
#[case::unknown_ini("bad.ini", "kyu.config.unknown_format")]
#[case::missing("none.toml", "kyu.config.read_file")]
fn load_layer_file_rejects_invalid_or_missing_files(
    #[case] rel_path: &str,
    #[case] expected_code: &str,
) {
    let tree = fixtures!("cli_only");
    let suite = suite!();
    let root = suite.scenario("cli_file_err").seed(&tree);
    let err = load_layer_file(&root.path().join(rel_path)).expect_err("file load must fail");
    assert_eq!(err.code(), expected_code);
    assert_eq!(err.span(), None);
}

#[cfg(feature = "cue")]
#[rstest]
fn cue_config_requires_evaluator_when_cue_feature_enabled() {
    let tree = fixtures!("cli_cue");
    let suite = suite!();
    let root = suite.scenario("cli_cue_enabled").seed(&tree);
    let err = discover(CallerScope::Cli, root.path(), None, EnvPolicy::Ignore)
        .expect_err("CUE config must require evaluator");
    assert_eq!(err.code(), "kyu.config.cue_evaluator_required");
    assert_eq!(err.span(), None);
}

#[cfg(feature = "cue")]
#[rstest]
fn cue_config_loads_through_evaluator_hook() {
    struct FakeCueEval;
    impl CueConfigEvaluator for FakeCueEval {
        fn eval_cue_to_json(&self, _path: &Path, _raw: &str) -> Result<String, String> {
            Ok(String::from(r#"{"preset":"bok","schemars":true}"#))
        }
    }

    let tree = fixtures!("cli_cue");
    let suite = suite!();
    let root = suite.scenario("cli_cue_with_eval").seed(&tree);
    let found = discover_with_cue(
        CallerScope::Cli,
        root.path(),
        None,
        EnvPolicy::Ignore,
        Some(&FakeCueEval),
    )
    .expect("CUE config with evaluator hook should load");
    assert_eq!(found.config.preset, Preset::Bok);
    assert!(found.config.schemars);
    assert_eq!(found.watched_paths, [root.path().join("kyu.cue")]);
}

#[cfg(feature = "cue")]
#[rstest]
fn cue_config_reports_parse_cue_error_when_evaluator_fails() {
    struct FailingCueEval;
    impl CueConfigEvaluator for FailingCueEval {
        fn eval_cue_to_json(&self, _path: &Path, _raw: &str) -> Result<String, String> {
            Err(String::from("dynamic import requires go backend"))
        }
    }

    let tree = fixtures!("cli_cue");
    let suite = suite!();
    let root = suite.scenario("cli_cue_fail").seed(&tree);
    let err = discover_with_cue(
        CallerScope::Cli,
        root.path(),
        None,
        EnvPolicy::Ignore,
        Some(&FailingCueEval),
    )
    .expect_err("evaluator failure must surface as ParseCue");
    assert_eq!(err.code(), "kyu.config.parse_cue");
    assert_eq!(err.span(), None);
}

#[cfg(not(feature = "cue"))]
#[rstest]
fn cue_config_reports_unsupported_format_when_cue_feature_disabled() {
    let tree = fixtures!("cli_cue");
    let suite = suite!();
    let root = suite.scenario("cli_cue_disabled").seed(&tree);
    let err = load_layer_file(&root.path().join("kyu.cue"))
        .expect_err("CUE config must fail without feature");
    assert_eq!(err.code(), "kyu.config.unsupported_format");
    assert_eq!(err.span(), None);
}

#[rstest]
#[case::empty("")]
#[case::absolute("/etc/kyu.toml")]
#[case::parent_escape("../escape.toml")]
fn resolve_relative_config_path_rejects_invalid_paths(#[case] raw: &str) {
    let err = resolve_relative_config_path(Path::new("/project"), raw)
        .expect_err("invalid relative path must fail");
    assert_eq!(err.code(), "kyu.config.invalid_path");
    assert_eq!(err.span(), None);
}

#[cfg(feature = "toml")]
#[rstest]
fn cli_scope_reads_standalone_and_ignores_cargo_toml() {
    let tree = fixtures!("cli_only");
    let suite = suite!();
    let root = suite.scenario("cli_only").seed(&tree);

    let found = discover(CallerScope::Cli, root.path(), None, EnvPolicy::Ignore)
        .expect("CLI discovery should succeed");
    assert_eq!(found.config.layout, Layout::SingleFile);
    assert_eq!(found.config.vis, Visibility::PubCrate);
    assert_eq!(found.config.preset, Preset::Serde);
    assert!(found.config.emit_docs);
    assert_eq!(found.explicit_backend, None);
    assert_eq!(found.watched_paths, [root.path().join(".config/kyu.toml")]);
}

#[cfg(feature = "toml")]
#[rstest]
fn cli_scope_loads_explicit_relative_config_file() {
    let tree = fixtures!("cli_only");
    let suite = suite!();
    let root = suite.scenario("cli_explicit").seed(&tree);

    let found = discover(
        CallerScope::Cli,
        root.path(),
        Some(Path::new(".config/kyu.toml")),
        EnvPolicy::Ignore,
    )
    .expect("explicit relative CLI config should load");
    assert_eq!(found.config.layout, Layout::SingleFile);
    assert_eq!(found.explicit_backend, None);
}

#[cfg(feature = "toml")]
#[rstest]
fn cli_scope_follows_relative_base_config_chain() {
    let tree = fixtures!("cli_chain");
    let suite = suite!();
    let root = suite.scenario("cli_chain").seed(&tree);

    let found = discover(CallerScope::Cli, root.path(), None, EnvPolicy::Ignore)
        .expect("CLI base config chain should resolve");
    assert_eq!(found.config.layout, Layout::SingleFile);
    assert_eq!(found.config.preset, Preset::Bok);
    assert_eq!(found.config.vis, Visibility::PubCrate);
    assert_eq!(
        found.watched_paths,
        [
            root.path().join(".config/base.toml"),
            root.path().join("kyu.toml"),
        ]
    );
}

#[cfg(feature = "toml")]
#[rstest]
fn cli_scope_rejects_cyclic_config_chain() {
    let tree = fixtures!("cli_cycle");
    let suite = suite!();
    let root = suite.scenario("cli_cycle").seed(&tree);

    let err = discover(
        CallerScope::Cli,
        root.path(),
        Some(Path::new("a.toml")),
        EnvPolicy::Ignore,
    )
    .expect_err("cyclic config chain must fail");
    assert_eq!(err.code(), "kyu.config.invalid_path");
    let mut settings = Settings::clone_current();
    settings.add_filter(&regex_escape(&root.path().display().to_string()), "<ROOT>");
    settings.bind(|| {
        assert_snapshot!(
            err.to_string(),
            @"invalid relative config path `<ROOT>/a.toml`: config file cycle detected"
        );
    });
}

#[cfg(feature = "toml")]
#[rstest]
fn cli_scope_rejects_ambiguous_sibling_config_files() {
    let tree = fixtures!("cli_ambiguous");
    let suite = suite!();
    let root = suite.scenario("cli_ambiguous").seed(&tree);

    let err = discover(CallerScope::Cli, root.path(), None, EnvPolicy::Ignore)
        .expect_err("sibling config files must fail");
    assert_eq!(err.code(), "kyu.config.ambiguous_file");
    let mut settings = Settings::clone_current();
    settings.add_filter(&regex_escape(&root.path().display().to_string()), "<ROOT>");
    settings.bind(|| {
        assert_snapshot!(
            err.to_string(),
            @"ambiguous config files at the same scope: `<ROOT>/.config/kyu.toml` and `<ROOT>/kyu.toml`; pass `--config` or set `config`"
        );
    });
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_cascades_workspace_and_package_metadata() {
    let tree = fixtures!("cargo_workspace");
    let suite = suite!();
    let root = suite.scenario("cargo_ws_member").seed(&tree);

    let app_dir = root.path().join("crates/app");
    let found = discover(CallerScope::InCode, &app_dir, None, EnvPolicy::Ignore)
        .expect("workspace member discovery should succeed");
    assert_eq!(found.config.layout, Layout::SingleFile);
    assert!(!found.config.emit_docs);
    assert_eq!(found.config.preset, Preset::Bok);
    assert_eq!(found.config.vis, Visibility::Private);
    assert_eq!(found.config.bool_mode, BoolMode::Param);
    assert_eq!(
        found.watched_paths,
        [
            root.path().join("Cargo.toml"),
            root.path().join(".config/base.toml"),
            app_dir.join("Cargo.toml"),
            app_dir.join("kyu.local.toml"),
        ]
    );
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_skips_workspace_metadata_for_excluded_crate() {
    let tree = fixtures!("cargo_workspace");
    let suite = suite!();
    let root = suite.scenario("cargo_ws_excluded").seed(&tree);

    let codegen_dir = root.path().join("codegen");
    let excluded = discover(CallerScope::InCode, &codegen_dir, None, EnvPolicy::Ignore)
        .expect("excluded crate discovery should succeed");
    assert_eq!(excluded.config, Config::default());
    assert_eq!(excluded.watched_paths, [codegen_dir.join("Cargo.toml")]);
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_reads_root_package_workspace_and_package_metadata() {
    let tree = fixtures!("cargo_root_pkg");
    let suite = suite!();
    let root = suite.scenario("cargo_root_pkg").seed(&tree);

    let found = discover(CallerScope::InCode, root.path(), None, EnvPolicy::Ignore)
        .expect("root package with workspace should resolve");
    assert_eq!(found.config.layout, Layout::SingleFile);
    assert!(!found.config.emit_docs);
    assert_eq!(found.config.vis, Visibility::Private);
    assert_eq!(found.config.preset, Preset::Bok);
    assert_eq!(found.watched_paths, [root.path().join("Cargo.toml")]);
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_discovers_standalone_files_alongside_cargo_metadata() {
    let tree = fixtures!("cargo_standalone_fallback");
    let suite = suite!();
    let root = suite.scenario("cargo_standalone_fallback").seed(&tree);

    let app_dir = root.path().join("crates/app");
    let found = discover(CallerScope::InCode, &app_dir, None, EnvPolicy::Ignore)
        .expect("standalone fallback with cargo metadata should resolve");
    assert_eq!(found.config.layout, Layout::SingleFile);
    assert!(!found.config.emit_docs);
    assert_eq!(found.config.vis, Visibility::Private);
    assert_eq!(found.config.preset, Preset::Bok);
    assert_eq!(
        found.watched_paths,
        [
            root.path().join("Cargo.toml"),
            root.path().join(".config/kyu.toml"),
            app_dir.join("Cargo.toml"),
            app_dir.join(".config/kyu.toml"),
        ]
    );
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
#[case::exact("crates/app", "crates/app", true)]
#[case::single_star_same_segment("crates/*", "crates/app", true)]
#[case::single_star_no_slash("crates/*", "crates/group/app", false)]
#[case::two_segment_stars("crates/*/*", "crates/group/app", true)]
#[case::multi_star_in_segment("a*b*c", "axxbzzc", true)]
#[case::question_mark("crates/a?p", "crates/app", true)]
#[case::globstar_nested("crates/**", "crates/group/app", true)]
#[case::globstar_zero_segments("crates/**/app", "crates/app", true)]
#[case::dot_prefix("./crates/*", "crates/app", true)]
fn cargo_workspace_path_glob_matches_expected(
    #[case] pattern: &str,
    #[case] candidate: &str,
    #[case] expected: bool,
) {
    assert_eq!(cargo::path_glob_matches(pattern, candidate), expected);
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_explicit_config_skips_ambiguous_standalone_discovery() {
    let tree = fixtures!("cli_ambiguous");
    let suite = suite!();
    let root = suite.scenario("in_code_explicit_bypass").seed(&tree);

    let found = discover(
        CallerScope::InCode,
        root.path(),
        Some(Path::new("kyu.toml")),
        EnvPolicy::Ignore,
    )
    .expect("explicit config should bypass sibling ambiguity");
    assert_eq!(found.watched_paths, [root.path().join("kyu.toml")]);
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_excludes_nested_crates_under_excluded_prefix() {
    let tree = fixtures!("cargo_workspace");
    let suite = suite!();
    let root = suite.scenario("cargo_ws_exclude_prefix").seed(&tree);
    let nested = root.path().join("codegen/nested");

    let excluded = discover(CallerScope::InCode, &nested, None, EnvPolicy::Ignore)
        .expect("nested crate under excluded dir should resolve without workspace metadata");
    assert_eq!(excluded.config, Config::default());
    assert_eq!(excluded.watched_paths, [nested.join("Cargo.toml")]);
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn literal_workspace_member_overrides_excluded_parent_prefix() {
    let raw = indoc! {r#"
        members = ["vendor/kept"]
        exclude = ["vendor"]
    "#};
    let ws: toml::Table = toml::from_str(raw).expect("workspace table should parse");
    assert!(cargo::workspace_owns_member(&ws, "vendor/kept"));
    assert!(!cargo::workspace_owns_member(&ws, "vendor/other"));
}

#[cfg(feature = "cargo-metadata")]
#[rstest]
fn in_code_scope_rejects_parent_escaping_config_path() {
    let tree = fixtures!("cargo_bad_path");
    let suite = suite!();
    let root = suite.scenario("cargo_bad_path").seed(&tree);

    let err = discover(CallerScope::InCode, root.path(), None, EnvPolicy::Ignore)
        .expect_err("parent-escaping config path must fail");
    assert_eq!(err.code(), "kyu.config.invalid_path");
    assert_snapshot!(
        err.to_string(),
        @"invalid relative config path `../escape.toml`: path must stay relative inside the enclosing directory"
    );
}

#[cfg(feature = "toml")]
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
