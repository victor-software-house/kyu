//! Integration and `trybuild` compile-pass/compile-fail tests for `kyu-emit`
//! presets.

use std::{error::Error, fs, path::Path};

use ctl_fixture::{fixtures, suite};
use kyu_config::{Config, Preset, UnsupportedRule, ValidationMode};
use kyu_emit::emit_schema;
use kyu_ir::{Schema, SchemaId, Shape};
use kyu_pure::PureExtractor;
use rstest::rstest;
use trybuild::TestCases;

fn load_schema(scenario: &str, file: &str) -> Result<Schema, Box<dyn Error>> {
    let tree = fixtures!("schemas");
    let suite = suite!();
    let root = suite.scenario(scenario).seed(&tree);
    let src = fs::read_to_string(root.path().join(file))?;
    Ok(PureExtractor::new().extract_source(file, &src)?)
}

fn load_validation_suite(scenario: &str) -> Result<Schema, Box<dyn Error>> {
    let mut schema = load_schema(scenario, "validation_suite.cue")?;
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("validate.#Listener.name"))
        && let Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: Some(rules),
        } = &mut def.shape
    {
        rules.min_chars = Some(2);
        rules.max_chars = Some(32);
    }
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("validate.#Listener.tags"))
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.min_len = Some(1);
        list.rules.max_len = Some(8);
        list.rules.unique = true;
    }
    Ok(schema)
}

fn emit_ui_target(
    out_dir: &Path,
    name: &str,
    schema: &Schema,
    config: &Config,
) -> Result<(), Box<dyn Error>> {
    let emitted = emit_schema(schema, config)?;
    fs::write(out_dir.join(format!("{name}.rs")), emitted.source)?;
    Ok(())
}

fn prepare_generated_ui_modules() -> Result<(), Box<dyn Error>> {
    let out_dir = Path::new("tests/ui/generated");
    fs::create_dir_all(out_dir)?;

    let service = load_schema("ui_bok_service", "service.cue")?;
    emit_ui_target(
        out_dir,
        "bok_service",
        &service,
        &Config::default().with_preset(Preset::Bok),
    )?;

    let hoist = load_schema("ui_bok_hoist", "bok_hoist_and_nested.cue")?;
    emit_ui_target(
        out_dir,
        "bok_hoist",
        &hoist,
        &Config::default().with_preset(Preset::Bok),
    )?;

    let combined = load_validation_suite("ui_combined")?;
    emit_ui_target(
        out_dir,
        "combined",
        &combined,
        &Config::default()
            .with_preset(Preset::Bok)
            .with_validation(ValidationMode::Newtype)
            .with_schemars()
            .with_unsupported_rule(UnsupportedRule::Comment),
    )?;

    Ok(())
}

#[rstest]
fn trybuild_preset_suite() {
    prepare_generated_ui_modules().expect("live preset emission for trybuild should succeed");
    let cases = TestCases::new();
    cases.pass("tests/ui/pass/*.rs");
    cases.compile_fail("tests/ui/fail/*.rs");
}
