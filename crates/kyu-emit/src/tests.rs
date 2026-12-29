use std::fs;

use ctl_fixture::{fixtures, suite};
use indoc::indoc;
use insta::{Settings, assert_snapshot};
use kyu_config::{
    BytesRepr, ClosedStructs, IntDefault, ListRepr, NullableOptional, OpenStructs, RecursiveMode,
    StringRepr, UnsupportedRule, Visibility,
};
use kyu_ir::{ConstraintRule, Definition, RawAttribute, SchemaId, Shape};
use kyu_pure::PureExtractor;
use rstest::{Context, rstest};

use super::*;

mod presets;
mod presets_edges;

fn read_fixture(scenario: &str, name: &str) -> String {
    let tree = fixtures!("schemas");
    let suite = suite!();
    let root = suite.scenario(scenario).seed(&tree);
    fs::read_to_string(root.path().join(name)).expect("fixture should read")
}

fn case_settings(ctx: &Context) -> Settings {
    let mut settings = Settings::clone_current();
    if let Some(desc) = ctx.description {
        settings.set_snapshot_suffix(desc);
    }
    settings.set_prepend_module_to_snapshot(false);
    settings
}

fn extract_pure(src: &str) -> Schema {
    PureExtractor::new()
        .extract_source("service.cue", src)
        .expect("declarative CUE should extract cleanly")
}

#[rstest]
fn emits_full_service_schema_with_serde_preset() {
    let src = read_fixture("service_serde", "service.cue");
    let schema = extract_pure(&src);
    let emitted = emit_schema(&schema, &Config::default()).expect("emission should succeed");
    assert_eq!(emitted.path, "service.rs");
    assert_snapshot!("service_serde_preset", emitted.source);
}

#[rstest]
#[case::literal_int_enum("#Code: *200 | 404 | 500", Config::default())]
#[case::literal_mixed_enum(r#"#Switch: *true | 1 | "auto" | null"#, Config::default())]
#[case::untagged_union(
    "#Shape: { radius: number } | { width: number, height: number }",
    Config::default()
)]
#[case::standalone_nullable("#MaybeHost: null | string", Config::default())]
#[case::recursive_box(
    indoc! {"
        #Node: {
            value: string
            next?: #Node
        }
    "},
    Config::default()
)]
#[case::recursive_arc(
    indoc! {"
        #Node: {
            value: string
            next?: #Node
        }
    "},
    Config::default().with_recursive(RecursiveMode::Arc)
)]
#[case::double_option_and_reprs(
    indoc! {"
        #Payload: {
            type: string
            note?: null | string
            raw: bytes
            tags: [...string]
            scores: {[string]: int & >=-100 & <=100}
            pair: [string, int]
            open_tuple: [string, ...int]
            big: int
        }
    "},
    Config::default()
        .with_nullable_optional(NullableOptional::DoubleOption)
        .with_string_repr(StringRepr::ArcStr)
        .with_bytes_repr(BytesRepr::BoxSlice)
        .with_list_repr(ListRepr::BoxSlice)
        .with_int_default(IntDefault::I128)
)]
#[case::rust_attr_overrides(
    &read_fixture("overrides", "overrides.cue"),
    Config::default()
        .with_closed_structs(ClosedStructs::Allow)
        .with_open_structs(OpenStructs::Ignore)
)]
fn emits_schema_variants_cleanly(
    #[context] ctx: Context,
    #[case] src: &str,
    #[case] config: Config,
) {
    let schema = extract_pure(src);
    let emitted = emit_schema(&schema, &config).expect("emission should succeed");
    case_settings(&ctx).bind(|| assert_snapshot!(emitted.source));
}

#[rstest]
fn emits_multi_file_module_per_def_layout_with_mod_index() {
    let src = indoc! {"
        package app
        #Alpha: { a: string }
        #Beta: { b: int }
    "};
    let schema = extract_pure(src);
    let config = Config::default()
        .with_layout(Layout::ModulePerDef)
        .with_vis(Visibility::PubCrate)
        .with_header(vec![String::from("// Custom header.")]);
    let files = emit_files(&schema, &config).expect("multi-file emit should succeed");
    let keys: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(keys, ["alpha.rs", "beta.rs", "mod.rs"]);
    assert_snapshot!("layout_mod_rs", files["mod.rs"]);
}

#[rstest]
fn rejects_cycles_and_open_structs_when_configured_as_error() {
    let cyclic = extract_pure("#Node: { next?: #Node }");
    let cyc_err = emit(
        &cyclic,
        &Config::default().with_recursive(RecursiveMode::Error),
    )
    .expect_err("recursive = error must reject cycle");
    assert_eq!(cyc_err.code(), "kyu.emit.cycle_rejected");

    let open = extract_pure("#Open: { a: string, ... }");
    let open_err = emit(
        &open,
        &Config::default().with_open_structs(OpenStructs::Error),
    )
    .expect_err("open_structs = error must reject open struct");
    assert_eq!(open_err.code(), "kyu.emit.open_struct_rejected");
}

#[derive(Clone, Copy, Debug)]
enum RuleOutcome {
    OkWithDiags(usize),
    Err(&'static str),
}

#[rstest]
#[case::warn(UnsupportedRule::Warn, RuleOutcome::OkWithDiags(1))]
#[case::comment(UnsupportedRule::Comment, RuleOutcome::OkWithDiags(0))]
#[case::error(UnsupportedRule::Error, RuleOutcome::Err("kyu.emit.unsupported_rule"))]
fn handles_unmapped_rules_per_policy(
    #[case] policy: UnsupportedRule,
    #[case] expected: RuleOutcome,
) {
    let mut schema = Schema::empty("pure");
    let id = SchemaId::new("#Item");
    schema.insert_definition(Definition {
        id: id.clone(),
        cue_path: String::from("#Item"),
        rust_stem: String::from("Item"),
        docs: Vec::new(),
        span: None,
        attributes: Vec::new(),
        deprecated: None,
        rules: vec![ConstraintRule::RawExpr {
            expr: String::from("!=5"),
        }],
        shape: Shape::Any,
    });
    schema.roots.push(id);

    let result = emit(&schema, &Config::default().with_unsupported_rule(policy));
    match expected {
        RuleOutcome::OkWithDiags(expected_diags) => {
            let output = result.expect("policy should succeed");
            assert_eq!(output.diagnostics.len(), expected_diags);
            if matches!(policy, UnsupportedRule::Comment) {
                assert!(output.modules[0].source.contains("Unmapped `CUE` rule"));
            }
        }
        RuleOutcome::Err(code) => {
            let err = result.expect_err("error policy should fail");
            assert_eq!(err.code(), code);
        }
    }
}

#[rstest]
fn empty_schema_emits_clean_module_deterministically() {
    let schema = Schema::empty("pure");
    let first = emit_schema(&schema, &Config::default()).expect("emission should succeed");
    let second = emit_schema(&schema, &Config::default()).expect("second emission should match");
    assert_eq!(first, second);
    assert_eq!(first.path, "generated.rs");
}

#[rstest]
#[case::owned("defaults_owned", Config::default())]
#[case::boxed(
    "defaults_boxed",
    Config::default()
        .with_string_repr(StringRepr::BoxStr)
        .with_bytes_repr(BytesRepr::BoxSlice)
        .with_int_default(IntDefault::I64)
        .with_vis(Visibility::Private)
)]
#[case::arced(
    "defaults_arced",
    Config::default().with_string_repr(StringRepr::ArcStr)
)]
fn emits_defaults_across_scalars_strings_bytes_and_nullable_fields(
    #[case] snap_name: &str,
    #[case] config: Config,
) {
    let src = indoc! {r#"
        package defaults
        #AllDefaults: {
            zero_int: *0 | int
            neg_int: *-7 | int
            pos_uint: *42 | uint
            zero_float: *0.0 | float
            pos_float: *1.5 | float
            empty_str: *"" | string
            filled_str: *"hello" | string
            empty_bytes: *'' | bytes
            filled_bytes: *'\x01\x02' | bytes
            null_def: *null | string
            some_null: *"fallback" | null | string
            untagged_def: *"auto" | int
        }
    "#};
    let schema = extract_pure(src);
    let emitted = emit_schema(&schema, &config).expect("defaults should emit");
    assert_snapshot!(snap_name, emitted.source);
}

#[rstest]
fn emits_module_per_pkg_layout_mixed_bytes_literal_enum_and_keyword_escaping() {
    let src = indoc! {r#"
        package match
        #Mixed: *'\x01\x02' | 1.5 | -3 | "ok"
        #Keywords: {
            self: string
            type: int
            "123bad": bool
            extra: string
            ...
        } @deprecated()
    "#};
    let schema = extract_pure(src);
    let files = emit_files(
        &schema,
        &Config::default().with_layout(Layout::ModulePerPkg),
    )
    .expect("module-per-pkg should succeed");
    let module = files.get("match_mod.rs").expect("escaped module file");
    assert_snapshot!("module_per_pkg_keywords_and_bytes", module);
}

enum EmitErrorFixture {
    InvalidTypePath,
    InvalidDerive,
    MissingDefinition,
    InvalidSyntax,
}

#[rstest]
#[case::invalid_type(EmitErrorFixture::InvalidTypePath, "kyu.emit.invalid_override", true)]
#[case::invalid_derive(EmitErrorFixture::InvalidDerive, "kyu.emit.invalid_override", true)]
#[case::missing_def(
    EmitErrorFixture::MissingDefinition,
    "kyu.emit.missing_definition",
    false
)]
#[case::invalid_syntax(EmitErrorFixture::InvalidSyntax, "kyu.emit.invalid_syntax", false)]
fn emit_errors_expose_stable_codes_and_optional_spans(
    #[case] fixture: EmitErrorFixture,
    #[case] expected_code: &str,
    #[case] has_span: bool,
) {
    let err = match fixture {
        EmitErrorFixture::InvalidTypePath => {
            let schema = extract_pure(r#"#A: { x: string @rust(type = "123 not a type") }"#);
            emit(&schema, &Config::default()).expect_err("invalid type override must fail")
        }
        EmitErrorFixture::InvalidDerive => {
            let schema = extract_pure(r#"#A: { x: string } @rust(derive("123::bad"))"#);
            emit(&schema, &Config::default()).expect_err("invalid derive override must fail")
        }
        EmitErrorFixture::MissingDefinition => {
            let mut missing = Schema::empty("pure");
            missing.roots.push(SchemaId::new("#Ghost"));
            emit(&missing, &Config::default()).expect_err("missing def must fail")
        }
        EmitErrorFixture::InvalidSyntax => EmitError::InvalidSyntax {
            source: syn::parse_str::<syn::File>("struct {")
                .err()
                .expect("invalid syntax"),
        },
    };
    assert_eq!(err.code(), expected_code);
    assert_eq!(err.span().is_some(), has_span);
}

#[rstest]
fn emits_review_edge_cases_cleanly() {
    let src = read_fixture("edge_cases", "edge_cases.cue");
    let mut schema = extract_pure(&src);
    if let Some(def) = schema.definitions.get_mut(&SchemaId::new("edge.#Code"))
        && let Shape::Disjunction(disj) = &mut def.shape
        && let Some(branch) = disj.branches.get_mut(1)
    {
        branch.attributes.push(RawAttribute {
            name: String::from("rust"),
            body: String::from(r#"name = "NotFound""#),
            span: None,
        });
    }
    if let Some(def) = schema.definitions.get_mut(&SchemaId::new("edge.#Proto"))
        && let Shape::Disjunction(disj) = &mut def.shape
        && let Some(branch) = disj.branches.get_mut(1)
    {
        branch.attributes.push(RawAttribute {
            name: String::from("rust"),
            body: String::from(r#"name = "HTTP""#),
            span: None,
        });
    }
    let emitted = emit_schema(&schema, &Config::default()).expect("edge cases should emit");
    assert_snapshot!("review_edge_cases", emitted.source);
}

#[rstest]
fn emits_cross_module_imports_and_unique_def_files() {
    let src = indoc! {"
        package split
        #Alpha: { beta: #Beta }
        #Beta: { id: int }
        #FooBar: { a: int }
        #foo_bar: { b: int }
    "};
    let schema = extract_pure(src);
    let files = emit_files(
        &schema,
        &Config::default().with_layout(Layout::ModulePerDef),
    )
    .expect("module-per-def should succeed");
    assert_snapshot!("split_alpha_rs", files.get("alpha.rs").expect("alpha.rs"));
    assert_snapshot!("split_mod_rs", files.get("mod.rs").expect("mod.rs"));
    assert!(files.contains_key("foo_bar.rs"));
    assert!(files.contains_key("foo_bar2.rs"));
}

#[rstest]
#[case::non_finite_float("#A: { x: *1e400 | float }", "kyu.emit.unsupported_literal")]
#[case::overflow_int_literal_enum(
    r#"#Big: 170141183460469231731687303715884105727 | "ok""#,
    "kyu.emit.unsupported_literal"
)]
#[case::override_with_cue_default(
    r#"#A: { x: *"a" | string @rust(type = "Box<String>") }"#,
    "kyu.emit.invalid_override"
)]
#[case::untagged_disjunction_default(
    indoc! {r#"
        #Mixed: string | int
        #A: { x: *"a" | #Mixed }
    "#},
    "kyu.emit.unsupported_literal"
)]
fn rejects_unrepresentable_literals_and_conflicting_defaults(
    #[case] src: &str,
    #[case] expected_code: &str,
) {
    let schema = extract_pure(src);
    let err = emit(&schema, &Config::default()).expect_err("schema must fail emission");
    assert_eq!(err.code(), expected_code);
}

#[rstest]
fn applies_unsupported_rule_policy_to_inlined_shapes_and_disjunctions() {
    let mut schema = extract_pure("#Host: { cfg: string }");
    if let Some(def) = schema.definitions.get_mut(&SchemaId::new("#Host.cfg")) {
        def.rules.push(ConstraintRule::MinFields { count: 1 });
    }
    let err = emit(
        &schema,
        &Config::default().with_unsupported_rule(UnsupportedRule::Error),
    )
    .expect_err("inlined unmapped rule must fail under error mode");
    assert_eq!(err.code(), "kyu.emit.unsupported_rule");

    let commented = emit(
        &schema,
        &Config::default().with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("comment mode must succeed");
    assert_snapshot!("inlined_rule_comment", commented.modules[0].source);
}

#[rstest]
fn emits_round2_edge_cases_and_private_split_modules() {
    let src = read_fixture("round2_edge_cases", "round2_edge_cases.cue");
    let mut schema = extract_pure(&src);
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("round2.#Tagged.0"))
    {
        def.rules.push(ConstraintRule::MinFields { count: 2 });
    }
    let err = emit(
        &schema,
        &Config::default().with_unsupported_rule(UnsupportedRule::Error),
    )
    .expect_err("tagged branch unmapped rule must fail under error mode");
    assert_eq!(err.code(), "kyu.emit.unsupported_rule");

    let commented = emit_schema(
        &schema,
        &Config::default().with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("round-2 edge cases should emit cleanly");
    assert_snapshot!("round2_edge_cases", commented.source);

    let private_src = indoc! {"
        package splitpriv
        #Alpha: { beta: #Beta }
        #Beta: { id: int }
    "};
    let priv_schema = extract_pure(private_src);
    let priv_files = emit_files(
        &priv_schema,
        &Config::default()
            .with_layout(Layout::ModulePerDef)
            .with_vis(Visibility::Private),
    )
    .expect("private multi-file layout should emit");
    assert_snapshot!(
        "split_private_beta_rs",
        priv_files.get("beta.rs").expect("beta.rs")
    );
}
