#[cfg(feature = "toml")]
use std::fs;
use std::{collections::BTreeMap, path::Path};

#[cfg(feature = "toml")]
use ctl_fixture::{fixtures, suite};
#[cfg(feature = "yaml")]
use indoc::indoc;
use insta::{Settings, assert_snapshot};
use rstest::{Context, rstest};

use super::*;

fn case_settings(ctx: &Context) -> Settings {
    let mut settings = Settings::clone_current();
    if let Some(desc) = ctx.description {
        settings.set_snapshot_suffix(desc);
    }
    settings.set_prepend_module_to_snapshot(false);
    settings
}

#[rstest]
fn defaults_match_generated_constants() {
    let cfg = Config::default();
    assert_eq!(cfg.backend, Backend::Pure);
    assert_eq!(cfg.preset, Preset::Serde);
    assert_eq!(cfg.layout, Layout::ModulePerPkg);
    assert_eq!(cfg.vis, Visibility::Pub);
    assert!(cfg.emit_docs);
    assert_eq!(generated::DEFAULT_BACKEND, "pure");
}

#[cfg(feature = "toml")]
#[rstest]
fn parses_all_canonical_toml_keys() {
    let tree = fixtures!("full");
    let suite = suite!();
    let root = suite.scenario("full_toml").seed(&tree);
    let raw = fs::read_to_string(root.path().join("kyu.toml")).expect("fixture should read");
    let cfg = from_toml_str(&raw).expect("valid TOML exercising all 23 keys should parse");
    assert_eq!(cfg.base_file.as_deref(), Some(".config/kyu.toml"));
    assert_eq!(cfg.backend, Backend::Go);
    assert_eq!(cfg.preset, Preset::Bok);
    assert_eq!(cfg.layout, Layout::SingleFile);
    assert_eq!(cfg.vis, Visibility::PubCrate);
    assert_eq!(cfg.closed_structs, ClosedStructs::Allow);
    assert_eq!(cfg.open_structs, OpenStructs::Ignore);
    assert_eq!(cfg.int_default, IntDefault::I64);
    assert_eq!(cfg.string_repr, StringRepr::BoxStr);
    assert_eq!(cfg.bytes_repr, BytesRepr::BoxSlice);
    assert_eq!(cfg.list_repr, ListRepr::BoxSlice);
    assert_eq!(cfg.bool_mode, BoolMode::Param);
    assert_eq!(cfg.recursive, RecursiveMode::Arc);
    assert!(cfg.non_exhaustive);
    assert_eq!(cfg.nullable_optional, NullableOptional::DoubleOption);
    assert_eq!(cfg.validation, ValidationMode::Newtype);
    assert!(cfg.schemars);
    assert!(!cfg.emit_docs);
    assert!(!cfg.emit_defaults);
    assert_eq!(cfg.unsupported_rule, UnsupportedRule::Error);
    assert_eq!(cfg.extra_derives, ["PartialOrd", "Ord"]);
    assert_eq!(cfg.header, ["// custom header"]);
    assert_eq!(cfg.targets.len(), 1);
}

#[cfg(feature = "toml")]
#[rstest]
fn unknown_toml_key_emits_typo_suggestion() {
    let err = from_toml_str(r#"presett = "bok""#).expect_err("unknown key must fail");
    assert_eq!(err.code(), "kyu.config.unknown_key");
    assert_snapshot!(
        err.to_string(),
        @"unknown config key `presett`; did you mean `preset`?"
    );
}

#[cfg(feature = "toml")]
#[rstest]
fn malformed_toml_reports_parse_error() {
    let err = from_toml_str("preset = [").expect_err("broken TOML must fail");
    assert_eq!(err.code(), "kyu.config.parse_toml");
    assert_eq!(err.span(), None);
}

#[cfg(feature = "yaml")]
#[rstest]
fn parses_valid_yaml_config() {
    let raw = indoc! {"
        preset: bok
        validation: newtype
        layout: module-per-def
    "};
    let cfg = from_yaml_str(raw).expect("valid YAML should parse");
    assert_eq!(cfg.preset, Preset::Bok);
    assert_eq!(cfg.validation, ValidationMode::Newtype);
    assert_eq!(cfg.layout, Layout::ModulePerDef);
}

#[cfg(feature = "yaml")]
#[rstest]
fn empty_yaml_resolves_to_default_layer() {
    assert_eq!(
        parse_yaml_layer("   ").expect("empty YAML is default layer"),
        ConfigLayer::default()
    );
}

#[cfg(feature = "yaml")]
#[rstest]
fn unknown_yaml_key_emits_typo_suggestion() {
    let err = from_yaml_str("layot: single-file").expect_err("typo key must fail");
    assert_eq!(err.code(), "kyu.config.unknown_key");
    assert_snapshot!(
        err.to_string(),
        @"unknown config key `layot`; did you mean `layout`?"
    );
}

#[cfg(feature = "yaml")]
#[rstest]
fn malformed_yaml_reports_parse_error() {
    let err = from_yaml_str("preset: [unterminated").expect_err("broken YAML must fail");
    assert_eq!(err.code(), "kyu.config.parse_yaml");
    assert_eq!(err.span(), None);
}

#[cfg(feature = "json")]
#[rstest]
fn parses_valid_json_config() {
    let cfg = from_json_str(r#"{"preset":"bok","schemars":true,"vis":"private"}"#)
        .expect("valid JSON should parse");
    assert_eq!(cfg.preset, Preset::Bok);
    assert!(cfg.schemars);
    assert_eq!(cfg.vis, Visibility::Private);
}

#[cfg(feature = "json")]
#[rstest]
fn unknown_json_key_emits_typo_suggestion() {
    let err = from_json_str(r#"{"bckend":"go"}"#).expect_err("typo key must fail");
    assert_eq!(err.code(), "kyu.config.unknown_key");
    assert_snapshot!(
        err.to_string(),
        @"unknown config key `bckend`; did you mean `backend`?"
    );
}

#[cfg(feature = "json")]
#[rstest]
fn malformed_json_reports_parse_error() {
    let err = from_json_str("{broken").expect_err("broken JSON must fail");
    assert_eq!(err.code(), "kyu.config.parse_json");
    assert_eq!(err.span(), None);
}

#[rstest]
fn env_layer_treats_empty_as_unset_and_overrides_non_empty() {
    let vars = BTreeMap::from([
        (String::from("KYU_BACKEND"), String::from("go")),
        (String::from("KYU_PRESET"), String::new()),
        (String::from("KYU_EMIT_DOCS"), String::from("false")),
        (String::from("KYU_VIS"), String::from("pub(crate)")),
    ]);
    let layer = env_layer(&vars).expect("valid env vars should parse");
    assert_eq!(layer.backend, Some(Backend::Go));
    assert_eq!(layer.preset, None);
    assert_eq!(layer.emit_docs, Some(false));
    assert_eq!(layer.vis, Some(Visibility::PubCrate));

    let resolved = Config::resolve([layer]);
    assert_eq!(resolved.backend, Backend::Go);
    assert_eq!(resolved.preset, Preset::Serde);
    assert!(!resolved.emit_docs);
    assert_eq!(resolved.vis, Visibility::PubCrate);
}

#[rstest]
#[case::one("1", true)]
#[case::zero("0", false)]
#[case::true_word("true", true)]
#[case::false_word("false", false)]
fn env_layer_parses_bool_literals(#[case] raw: &str, #[case] expected: bool) {
    let vars = BTreeMap::from([(String::from("KYU_SCHEMARS"), raw.to_owned())]);
    let layer = env_layer(&vars).expect("valid bool env var should parse");
    assert_eq!(layer.schemars, Some(expected));
}

#[rstest]
#[case::bad_preset("KYU_PRESET", "bogus")]
#[case::bad_bool("KYU_SCHEMARS", "maybe")]
#[case::bad_backend("KYU_BACKEND", "wat")]
fn env_layer_rejects_invalid_entries(
    #[context] ctx: Context,
    #[case] var: &str,
    #[case] raw: &str,
) {
    let vars = BTreeMap::from([(var.to_owned(), raw.to_owned())]);
    let err = env_layer(&vars).expect_err("invalid env var must fail");
    assert_eq!(err.code(), "kyu.config.invalid_env");
    assert_eq!(err.span(), None);
    case_settings(&ctx).bind(|| assert_snapshot!(err.to_string()));
}

#[rstest]
fn env_layer_from_process_succeeds() {
    let _layer =
        env_layer_from_process().expect("process env without invalid KYU_* should succeed");
}

#[cfg(feature = "toml")]
#[rstest]
#[case::cue("kyu.cue", "kyu.config.unsupported_format")]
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

#[cfg(feature = "schema")]
#[rstest]
fn json_schema_uses_wire_casing_for_enums() {
    let backend = serde_json::to_string_pretty(&schemars::schema_for!(Backend))
        .expect("backend schema should serialize");
    let vis = serde_json::to_string_pretty(&schemars::schema_for!(Visibility))
        .expect("visibility schema should serialize");
    assert_snapshot!("backend_schema", backend);
    assert_snapshot!("visibility_schema", vis);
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
