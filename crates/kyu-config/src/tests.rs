use indoc::indoc;
use rstest::rstest;

use super::*;

#[rstest]
fn defaults_match_generated_constants() {
    let cfg = Config::default();
    assert_eq!(cfg.backend, Backend::Pure);
    assert_eq!(cfg.preset, Preset::Serde);
    assert!(cfg.emit_docs);
    assert_eq!(generated::DEFAULT_BACKEND, "pure");
}

#[cfg(feature = "toml")]
#[rstest]
fn parses_valid_toml_config() {
    let raw = indoc! {r#"
        preset = "bok"
        bool_mode = "param"
    "#};
    let cfg = from_toml_str(raw).expect("valid TOML should parse");
    assert_eq!(cfg.preset, Preset::Bok);
    assert_eq!(cfg.bool_mode, BoolMode::Param);
}

#[cfg(feature = "yaml")]
#[rstest]
fn parses_valid_yaml_config() {
    let raw = indoc! {"
        preset: bok
        validation: newtype
    "};
    let cfg = from_yaml_str(raw).expect("valid YAML should parse");
    assert_eq!(cfg.preset, Preset::Bok);
    assert_eq!(cfg.validation, ValidationMode::Newtype);
}

#[cfg(feature = "json")]
#[rstest]
fn parses_valid_json_config() {
    let cfg =
        from_json_str(r#"{"preset":"bok","schemars":true}"#).expect("valid JSON should parse");
    assert_eq!(cfg.preset, Preset::Bok);
    assert!(cfg.schemars);
}
