#[cfg(feature = "toml")]
use std::fs;

#[cfg(feature = "toml")]
use ctl_fixture::{fixtures, suite};
#[cfg(feature = "yaml")]
use indoc::indoc;
#[cfg(feature = "schema")]
use insta::assert_snapshot;
use rstest::rstest;

use super::*;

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

#[cfg(feature = "json")]
#[rstest]
fn parses_valid_json_config() {
    let cfg = from_json_str(r#"{"preset":"bok","schemars":true,"vis":"private"}"#)
        .expect("valid JSON should parse");
    assert_eq!(cfg.preset, Preset::Bok);
    assert!(cfg.schemars);
    assert_eq!(cfg.vis, Visibility::Private);
}

#[cfg(feature = "schema")]
#[rstest]
fn json_schema_uses_wire_casing_even_with_bok_enabled() {
    let backend = serde_json::to_string_pretty(&schemars::schema_for!(Backend))
        .expect("backend schema should serialize");
    let vis = serde_json::to_string_pretty(&schemars::schema_for!(Visibility))
        .expect("visibility schema should serialize");
    assert_snapshot!("backend_schema", backend);
    assert_snapshot!("visibility_schema", vis);
}
