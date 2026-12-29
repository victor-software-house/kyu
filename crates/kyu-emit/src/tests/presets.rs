use indoc::indoc;
use insta::assert_snapshot;
use kyu_config::{Config, Layout, Preset, UnsupportedRule, ValidationMode};
use kyu_ir::{ConstraintRule, Literal, Schema, SchemaId, Shape};
use rstest::rstest;

use super::{extract_pure, read_fixture};
use crate::{emit, emit_files, emit_schema};

#[cfg(any(feature = "garde", feature = "newtype-validation"))]
fn validation_suite_schema(scenario: &str) -> Schema {
    let src = read_fixture(scenario, "validation_suite.cue");
    let mut schema = extract_pure(&src);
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
    schema
}

#[rstest]
#[cfg(feature = "bok")]
fn emits_service_schema_with_bok_preset() {
    let src = read_fixture("bok_service", "service.cue");
    let schema = extract_pure(&src);
    let emitted = emit_schema(&schema, &Config::default().with_preset(Preset::Bok))
        .expect("bok preset should emit service.cue cleanly");
    assert_snapshot!("bok_service_rs", emitted.source);
}

#[rstest]
#[cfg(feature = "bok")]
fn emits_bok_hoist_nested_and_cross_module_partial_imports() {
    let src = read_fixture("bok_hoist", "bok_hoist_and_nested.cue");
    let schema = extract_pure(&src);
    let emitted = emit_schema(&schema, &Config::default().with_preset(Preset::Bok))
        .expect("bok hoist and nested schema should emit");
    assert_snapshot!("bok_hoist_and_nested", emitted.source);

    let split_src = indoc! {"
        package splitbok
        #Child: {
            port: *8080 | int & >=1 & <=65535
        }
        #Parent: {
            child: #Child
        }
    "};
    let split_schema = extract_pure(split_src);
    let files = emit_files(
        &split_schema,
        &Config::default()
            .with_preset(Preset::Bok)
            .with_layout(Layout::ModulePerDef),
    )
    .expect("module-per-def bok preset should succeed");
    assert_snapshot!(
        "bok_split_parent_rs",
        files.get("parent.rs").expect("parent.rs")
    );
}

#[rstest]
#[cfg(feature = "garde")]
fn emits_garde_validation_rules_and_unmapped_policy() {
    let schema = validation_suite_schema("garde_suite");
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("garde preset should emit cleanly");
    assert_snapshot!("garde_validation_suite", emitted.source);

    let excl_float = extract_pure(indoc! {r#"
        #Rate: {
            val: float & >0.0 & <1.0
            tag: string & !~"^bad"
        }
    "#});
    let err = emit(
        &excl_float,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Error),
    )
    .expect_err("exclusive float and negated regex must fail under error mode");
    assert_eq!(err.code(), "kyu.emit.unsupported_rule");
}

#[rstest]
#[cfg(feature = "newtype-validation")]
fn emits_zero_dep_newtype_validation_and_rejects_invalid_default() {
    let schema = validation_suite_schema("newtype_suite");
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("newtype validation should emit cleanly");
    assert_snapshot!("newtype_validation_suite", emitted.source);

    let mut bad_default = extract_pure("#Bad: { port: *8080 | int & >=1 & <=65535 }");
    if let Some(def) = bad_default.definitions.get_mut(&SchemaId::new("#Bad"))
        && let Shape::Struct(st) = &mut def.shape
        && let Some(field) = st.fields.first_mut()
    {
        field.default_literal = Some(Literal::Int { number: 0 });
    }
    let err = emit(
        &bad_default,
        &Config::default().with_validation(ValidationMode::Newtype),
    )
    .expect_err("out-of-bounds default literal must be rejected");
    assert_eq!(err.code(), "kyu.emit.unsupported_literal");
}

#[rstest]
#[cfg(all(feature = "bok", feature = "newtype-validation", feature = "schemars"))]
fn emits_combined_bok_newtype_and_schemars_presets() {
    let schema = validation_suite_schema("combined_suite");
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_preset(Preset::Bok)
            .with_validation(ValidationMode::Newtype)
            .with_schemars()
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("combined bok + newtype + schemars should emit cleanly");
    assert_snapshot!("combined_bok_newtype_schemars", emitted.source);

    let split_files = emit_files(
        &schema,
        &Config::default()
            .with_preset(Preset::Bok)
            .with_validation(ValidationMode::Newtype)
            .with_schemars()
            .with_layout(Layout::ModulePerDef)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("module-per-def combined bok + newtype should succeed");
    assert_snapshot!(
        "combined_split_port_rs",
        split_files.get("port.rs").expect("port.rs")
    );
    assert_snapshot!(
        "combined_split_target_rs",
        split_files.get("target.rs").expect("target.rs")
    );
}

#[rstest]
#[cfg(feature = "schemars")]
fn emits_schemars_preset_for_serde_and_literal_enums() {
    let src = read_fixture("schemars_service", "service.cue");
    let schema = extract_pure(&src);
    let emitted = emit_schema(&schema, &Config::default().with_schemars())
        .expect("schemars with serde preset should emit");
    assert_snapshot!("schemars_service_rs", emitted.source);
}

#[rstest]
#[case::nullable_alias_over_enum(
    indoc! {"
        #Level: 1 | 2
        #Maybe: null | #Level
        #Cfg: { level: *1 | #Maybe }
    "},
    "kyu.emit.unsupported_literal"
)]
#[case::newtype_over_enum(
    indoc! {r#"
        #Level: "a" | "b"
        #Wrapped: #Level @rust(newtype)
        #Cfg: { level: *"a" | #Wrapped }
    "#},
    "kyu.emit.unsupported_literal"
)]
fn rejects_unsupported_enum_defaults_on_nullable_aliases_and_newtypes(
    #[case] src: &str,
    #[case] expected_code: &str,
) {
    let schema = extract_pure(src);
    let err = emit(&schema, &Config::default()).expect_err("unsupported enum default must fail");
    assert_eq!(err.code(), expected_code);
}

#[rstest]
#[case::bok(!cfg!(feature = "bok"), Config::default().with_preset(Preset::Bok))]
#[case::garde(
    !cfg!(feature = "garde"),
    Config::default().with_validation(ValidationMode::Garde)
)]
#[case::newtype(
    !cfg!(feature = "newtype-validation"),
    Config::default().with_validation(ValidationMode::Newtype)
)]
#[case::schemars(!cfg!(feature = "schemars"), Config::default().with_schemars())]
fn disabled_preset_features_return_feature_disabled_error(
    #[case] expect_err: bool,
    #[case] cfg: Config,
) {
    let schema = extract_pure("#A: { x: int }");
    let res = emit(&schema, &cfg);
    if expect_err {
        let err = res.expect_err("disabled feature must fail");
        assert_eq!(err.code(), "kyu.emit.feature_disabled");
        assert!(err.span().is_none());
    } else {
        let _ = res.expect("enabled feature should emit cleanly");
    }
}

#[rstest]
#[cfg(feature = "garde")]
fn garde_emits_attrs_on_untagged_and_newtype_definitions() {
    let mut schema = extract_pure(indoc! {r#"
        #Child: { name: string & !="" }
        #Wrap: #Child @rust(newtype)
        #Union: #Child | string
    "#});
    if let Some(def) = schema.definitions.get_mut(&SchemaId::new("#Child")) {
        def.rules.push(ConstraintRule::MinFields { count: 1 });
    }
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("garde on newtype and untagged union should emit");
    assert_snapshot!("garde_newtype_and_untagged", emitted.source);
}
