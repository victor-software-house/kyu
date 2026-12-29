#[cfg(any(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use indoc::indoc;
#[cfg(any(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use insta::assert_snapshot;
#[cfg(any(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use kyu_config::Config;
#[cfg(any(feature = "garde", feature = "newtype-validation"))]
use kyu_config::{UnsupportedRule, ValidationMode};
#[cfg(any(feature = "newtype-validation", feature = "schemars"))]
use kyu_ir::Literal;
#[cfg(any(
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use kyu_ir::{ConstraintRule, SchemaId, Shape};
#[cfg(any(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use rstest::rstest;

#[cfg(any(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use super::extract_pure;
#[cfg(any(feature = "garde", feature = "newtype-validation"))]
use super::read_fixture;
#[cfg(any(feature = "bok", feature = "newtype-validation", feature = "schemars"))]
use crate::emit;
#[cfg(any(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
use crate::emit_schema;

#[cfg(feature = "schemars")]
fn literal_enum_def(id: &str, stem: &str, literals: Vec<Literal>) -> kyu_ir::Definition {
    use kyu_ir::{Definition, DisjunctionBranch, DisjunctionForm, DisjunctionShape};

    let branches = literals
        .into_iter()
        .enumerate()
        .map(|(idx, lit)| DisjunctionBranch {
            schema_id: SchemaId::new(format!("{id}.{idx}")),
            literal: Some(lit),
            is_default: false,
            docs: Vec::new(),
            attributes: Vec::new(),
        })
        .collect();
    Definition {
        id: SchemaId::new(id),
        cue_path: String::from(id),
        rust_stem: String::from(stem),
        docs: Vec::new(),
        span: None,
        attributes: Vec::new(),
        deprecated: None,
        rules: Vec::new(),
        shape: Shape::Disjunction(DisjunctionShape {
            form: DisjunctionForm::LiteralEnum,
            tag_field: None,
            branches,
        }),
    }
}

#[rstest]
#[cfg(all(feature = "bok", feature = "schemars"))]
fn schemars_handles_mixed_case_bok_enum_and_all_literals() {
    use kyu_config::Preset;

    let mut schema = extract_pure(indoc! {r#"
        package edge
        #MixedFmt: *"JSON_V1" | "yaml-v2"
    "#});
    let lit_def = literal_enum_def(
        "edge.#AllLiterals",
        "AllLiterals",
        vec![
            Literal::Null,
            Literal::Bool { flag: true },
            Literal::Int { number: -7 },
            Literal::Int {
                number: i128::from(u64::MAX),
            },
            Literal::Uint { number: 42 },
            Literal::Float {
                decimal: String::from("1.5"),
            },
            Literal::String {
                text: String::from("ok"),
            },
            Literal::Bytes { bytes: vec![1, 2] },
        ],
    );
    schema.roots.push(lit_def.id.clone());
    let _ = schema.insert_definition(lit_def);

    let emitted = emit_schema(
        &schema,
        &Config::default().with_preset(Preset::Bok).with_schemars(),
    )
    .expect("mixed-case bok enum and all literal kinds should emit schemars cleanly");
    assert_snapshot!("schemars_mixed_and_all_literals", emitted.source);
}

#[rstest]
#[cfg(feature = "schemars")]
#[case::signed_overflow(Literal::Int { number: i128::MIN })]
#[case::unsigned_overflow(Literal::Uint { number: u128::MAX })]
#[case::non_finite_float(Literal::Float { decimal: String::from("NaN") })]
fn schemars_literal_enum_rejects_unrepresentable_literals(#[case] bad_lit: Literal) {
    use kyu_ir::Schema;

    let mut schema = Schema::empty("test");
    let lit_def = literal_enum_def("edge.#BadLit", "BadLit", vec![bad_lit]);
    schema.roots.push(lit_def.id.clone());
    let _ = schema.insert_definition(lit_def);

    let err = emit(&schema, &Config::default().with_schemars())
        .expect_err("unrepresentable JSON literal must fail");
    assert_eq!(err.code(), "kyu.emit.unsupported_literal");
}

#[rstest]
#[cfg(feature = "garde")]
fn garde_covers_floats_lists_maps_nested_and_overrides() {
    let src = read_fixture("garde_edge_cases", "garde_edges.cue");
    let mut schema = extract_pure(&src);
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("gedge.#Host.leaves"))
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.min_len = Some(1);
        list.rules.max_len = Some(4);
        list.rules.unique = true;
    }
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("gedge.#Leaf.code"))
        && let Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: Some(rules),
        } = &mut def.shape
    {
        rules.min_chars = Some(3);
        rules.max_chars = Some(16);
    }

    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("garde edge cases should emit cleanly");
    assert_snapshot!("garde_edge_cases", emitted.source);
}

#[rstest]
#[cfg(feature = "newtype-validation")]
fn newtype_covers_root_float_string_list_and_skip() {
    use kyu_config::{ListRepr, StringRepr};

    let src = read_fixture("newtype_root_edges", "newtype_root_edges.cue");
    let mut schema = extract_pure(&src);
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("ntedge.#MaxOnlyStr"))
        && let Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules,
        } = &mut def.shape
    {
        *string_rules = Some(kyu_ir::StringRules {
            min_chars: None,
            max_chars: Some(12),
            non_empty: false,
            patterns: Vec::new(),
            negated_patterns: Vec::new(),
        });
    }
    if let Some(def) = schema.definitions.get_mut(&SchemaId::new("ntedge.#Tags"))
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.min_len = Some(1);
        list.rules.max_len = Some(8);
        list.rules.unique = true;
    }
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("ntedge.#MinTwoTags"))
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.min_len = Some(2);
    }
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("ntedge.#MaxOnlyTags"))
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.max_len = Some(4);
    }
    if let Some(def) = schema
        .definitions
        .get_mut(&SchemaId::new("ntedge.#UniqueFloats"))
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.unique = true;
    }

    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_string_repr(StringRepr::BoxStr)
            .with_list_repr(ListRepr::BoxSlice)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("root newtype edge cases should emit cleanly");
    assert_snapshot!("newtype_root_edge_cases", emitted.source);
}

#[rstest]
#[cfg(feature = "newtype-validation")]
#[case::uint_out_of_bounds("#A: { x: *10 | int & >=1 & <=5 }", Literal::Uint { number: 99 })]
#[case::float_out_of_bounds(
    "#A: { x: *0.5 | float & >=0.0 & <=1.0 }",
    Literal::Float { decimal: String::from("1.5") }
)]
#[case::float_exclusive_edge(
    "#A: { x: *0.5 | float & >0.0 & <1.0 }",
    Literal::Float { decimal: String::from("1.0") }
)]
#[case::string_empty(
    r#"#A: { x: *"ok" | string & !="" }"#,
    Literal::String { text: String::new() }
)]
fn newtype_rejects_invalid_default_literals(#[case] src: &str, #[case] bad_default: Literal) {
    let mut schema = extract_pure(src);
    if let Some(def) = schema.definitions.get_mut(&SchemaId::new("#A"))
        && let Shape::Struct(st) = &mut def.shape
        && let Some(field) = st.fields.first_mut()
    {
        field.default_literal = Some(bad_default);
    }
    let err = emit(
        &schema,
        &Config::default().with_validation(ValidationMode::Newtype),
    )
    .expect_err("invalid newtype default must fail");
    assert_eq!(err.code(), "kyu.emit.unsupported_literal");
}

#[rstest]
#[cfg(feature = "bok")]
fn bok_covers_overrides_double_option_floats_and_no_defaults() {
    use kyu_config::{BoolMode, NullableOptional, Preset};

    let src = indoc! {r#"
        package bedge
        #Inner: {
            rate: *1.5 | float
            whole: *2.0 | float
            count: *4 | uint
        }
        #Outer: {
            opt_inner?: #Inner
            dbl_inner?: null | #Inner
            req_null_def: *null | null | string
            custom_def: string @rust(default="custom_str")
            trait_def: string @rust(default)
            flag_param: *false | bool
            ...
        }
    "#};
    let schema = extract_pure(src);
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_preset(Preset::Bok)
            .with_bool_mode(BoolMode::Param)
            .with_nullable_optional(NullableOptional::DoubleOption),
    )
    .expect("bok edge cases should emit cleanly");
    assert_snapshot!("bok_edge_cases", emitted.source);

    let no_defaults = emit_schema(
        &schema,
        &Config::default()
            .with_preset(Preset::Bok)
            .without_emit_defaults(),
    )
    .expect("bok with emit_defaults=false should emit cleanly");
    assert_snapshot!("bok_without_emit_defaults", no_defaults.source);

    let bad_fn = extract_pure(r#"#Bad: { x: string @rust(default="not::valid::") }"#);
    let err = emit(&bad_fn, &Config::default().with_preset(Preset::Bok))
        .expect_err("invalid default function path must fail");
    assert_eq!(err.code(), "kyu.emit.invalid_override");
}

#[rstest]
#[cfg(all(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
fn review_regressions_cover_newtypes_cycles_garde_inner_and_number_bounds() {
    use kyu_config::{Layout, Preset};

    // Null default on a nullable newtype enum emits None.
    let null_enum_nt = extract_pure(indoc! {r#"
        #Level: "a" | "b"
        #Wrapped: #Level @rust(newtype)
        #Cfg: { level: *null | null | #Wrapped }
    "#});
    let _ = emit(&null_enum_nt, &Config::default()).expect("null default on nullable newtype enum");

    // Raw literal defaults fail on a nullable alias over a newtype.
    let null_alias_nt = extract_pure(indoc! {"
        #Port: int & >=1 & <=65535
        #MaybePort: null | #Port
        #Cfg: { port: *8080 | #MaybePort }
    "});
    let err = emit(
        &null_alias_nt,
        &Config::default().with_validation(ValidationMode::Newtype),
    )
    .expect_err("nullable alias over validated newtype must reject raw default");
    assert_eq!(err.code(), "kyu.emit.unsupported_literal");

    // Regex-only definitions fail under error mode.
    let regex_only = extract_pure(r#"#Slug: string & =~"^[a-z]+$""#);
    let regex_err = emit(
        &regex_only,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_unsupported_rule(UnsupportedRule::Error),
    )
    .expect_err("regex-only named definition must report unmapped rule");
    assert_eq!(regex_err.code(), "kyu.emit.unsupported_rule");

    // Named newtypes keep docs, derives, number bounds, and fresh error names.
    let named_nt = extract_pure(indoc! {r#"
        package reg
        #Port: int & >=1 & <=65535 @deprecated("use #PortV2")
        #PortError: { msg: string }
        #ZeroPort: int & >=0 & <=1000 @rust(derive(Default))
        #MinInt: int & >=-5 & <=5
        #MinFloat: float & >=-1.5 & <2.5
        #Slug: string & !="" & =~"^[a-z]+$"
        #NumBound: number & >=0 & <=100
        #Nested: {
            inner: {
                port: *8080 | #Port
            }
        }
    "#});
    let split = crate::emit_files(
        &named_nt,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_schemars()
            .with_layout(Layout::ModulePerDef)
            .with_unsupported_rule(UnsupportedRule::Comment)
            .with_extra_derives(vec![
                String::from("Default"),
                String::from("schemars::JsonSchema"),
            ]),
    )
    .expect("named validated newtypes and cross-module nested defaults should emit");
    assert_snapshot!("reg_named_port_rs", split.get("port.rs").expect("port.rs"));
    assert_snapshot!("reg_named_slug_rs", split.get("slug.rs").expect("slug.rs"));
    assert_snapshot!(
        "reg_named_num_bound_rs",
        split.get("num_bound.rs").expect("num_bound.rs")
    );
    assert_snapshot!(
        "reg_named_min_int_rs",
        split.get("min_int.rs").expect("min_int.rs")
    );
    assert_snapshot!(
        "reg_named_min_float_rs",
        split.get("min_float.rs").expect("min_float.rs")
    );
    assert_snapshot!(
        "reg_named_zero_port_rs",
        split.get("zero_port.rs").expect("zero_port.rs")
    );

    // Test bok with an explicit newtype default and a cycle.
    let bok_reg = extract_pure(indoc! {"
        package bokreg
        #Port: int @rust(newtype)
        #B: { a?: #A }
        #A: {
            b: #B
            port: *8080 | #Port
        }
    "});
    let bok_out = emit_schema(&bok_reg, &Config::default().with_preset(Preset::Bok))
        .expect("bok cyclic and explicit newtype default should emit");
    assert_snapshot!("reg_bok_cycle_and_newtype", bok_out.source);

    // Test garde on newtypes, lists, maps, and number bounds.
    let garde_reg = extract_pure(indoc! {r#"
        package gardereg
        #Port: int & >=1 & <=100 @rust(newtype)
        #Cfg: {
            port: #Port
            nums: [...(int & >=1)]
            labels: {[string]: string & !=""}
            score: number & >=0 & <=100
        }
    "#});
    let garde_out = emit_schema(
        &garde_reg,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("garde newtype inner and list/map inner rules should emit");
    assert_snapshot!("reg_garde_newtype_and_inner", garde_out.source);

    let garde_map_err = emit(
        &garde_reg,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Error),
    )
    .expect_err("primitive map value rule must fail under unsupported_rule = error");
    assert_eq!(garde_map_err.code(), "kyu.emit.unsupported_rule");
}

#[rstest]
#[cfg(all(
    feature = "bok",
    feature = "garde",
    feature = "newtype-validation",
    feature = "schemars"
))]
fn pr7_delta_review_regressions() {
    use kyu_config::{Layout, Preset};

    // Referencing `@rust(skip)` fails unless the field sets `@rust(type =
    // ...)`.
    let skip_ref = extract_pure(indoc! {"
        #Hidden: { x: int } @rust(skip)
        #Visible: { hidden: #Hidden }
    "});
    let skip_err = emit(&skip_ref, &Config::default())
        .expect_err("reference to @rust(skip) definition must fail");
    assert_eq!(skip_err.code(), "kyu.emit.invalid_override");

    let skip_override = extract_pure(indoc! {r#"
        #Hidden: { x: int } @rust(skip)
        #Visible: { hidden: #Hidden @rust(type="String") }
    "#});
    let _ = emit(&skip_override, &Config::default())
        .expect("field @rust(type) override bypasses skipped target");

    // Alias defaults use struct syntax in single-file mode and super ctors
    // across modules.
    let alias_nt = extract_pure(indoc! {r#"
        package aliasnt
        #Port: int & >=1 & <=65535
        #AliasPort: #Port
        #OverriddenPort: int & >=1 & <=65535
        #Cfg: {
            port: *8080 | #AliasPort
            custom: *8080 | #OverriddenPort @rust(default="custom_port")
        }
    "#});
    let single_alias = emit_schema(
        &alias_nt,
        &Config::default().with_validation(ValidationMode::Newtype),
    )
    .expect("single-file alias to validated newtype should emit");
    assert_snapshot!("reg_alias_newtype_single", single_alias.source);

    let split_alias = crate::emit_files(
        &alias_nt,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_layout(Layout::ModulePerDef),
    )
    .expect("multi-file alias to validated newtype should emit");
    assert_snapshot!(
        "reg_alias_newtype_cfg_rs",
        split_alias.get("cfg.rs").expect("cfg.rs")
    );
    assert_snapshot!(
        "reg_alias_newtype_port_rs",
        split_alias.get("port.rs").expect("port.rs")
    );
    assert_snapshot!(
        "reg_alias_newtype_overridden_port_rs",
        split_alias
            .get("overridden_port.rs")
            .expect("overridden_port.rs")
    );

    // Inline struct with `struct.MinFields` emits one warning in newtype mode.
    let mut inline_struct_rules = extract_pure(indoc! {"
        #Cfg: {
            inner: {
                a: string
            }
        }
    "});
    if let Some(def) = inline_struct_rules
        .definitions
        .get_mut(&SchemaId::new("#Cfg.inner"))
    {
        def.rules.push(ConstraintRule::MinFields { count: 1 });
    }
    let warn_out = emit(
        &inline_struct_rules,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_unsupported_rule(UnsupportedRule::Warn),
    )
    .expect("warn mode should succeed");
    assert_eq!(warn_out.diagnostics.len(), 1);

    // Do not hoist `#[bok(default)]` onto a struct that wraps a newtype struct.
    let bok_nt = extract_pure(indoc! {"
        #Inner: { x: *1 | int } @rust(newtype)
        #Outer: { inner: #Inner }
    "});
    let bok_nt_out = emit_schema(&bok_nt, &Config::default().with_preset(Preset::Bok))
        .expect("bok newtype struct should emit");
    assert_snapshot!("reg_bok_newtype_no_hoist", bok_nt_out.source);

    // Reject explicit `@rust(derive(Default))` when bounds exclude zero.
    let bad_default_nt = extract_pure(indoc! {"
        #Port: int & >=1 & <=65535 @rust(derive(Default))
    "});
    let bad_default_err = emit(
        &bad_default_nt,
        &Config::default().with_validation(ValidationMode::Newtype),
    )
    .expect_err("explicit @rust(derive(Default)) excluding zero must fail");
    assert_eq!(bad_default_err.code(), "kyu.emit.invalid_override");

    // Test garde on newtype map values, nested lists, and tuples.
    let mut garde_nested = extract_pure(indoc! {r#"
        package gnested
        #Port: int & >=1 & <=65535 @rust(newtype)
        #Leaf: { name: string & !="" }
        #Cfg: {
            ports: {[string]: #Port}
            matrix: [...([...#Leaf])]
            pair: [int & >=1, #Leaf]
        }
    "#});
    let inner_matrix_id = match garde_nested
        .definitions
        .get(&SchemaId::new("gnested.#Cfg.matrix"))
        .map(|def| &def.shape)
    {
        Some(Shape::List(list)) => list.element.clone(),
        other => panic!("expected gnested.#Cfg.matrix to be Shape::List, got {other:?}"),
    };
    if let Some(def) = garde_nested.definitions.get_mut(&inner_matrix_id)
        && let Shape::List(list) = &mut def.shape
    {
        list.rules.min_len = Some(1);
    } else {
        panic!(
            "expected inner matrix definition `{}` to be Shape::List",
            inner_matrix_id.as_str()
        );
    }
    let garde_nested_out = emit_schema(
        &garde_nested,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("garde nested list, newtype map, and tuple should emit");
    assert_snapshot!(
        "reg_garde_nested_tuple_newtype_map",
        garde_nested_out.source
    );

    // Report inline list, map, and tuple rules in newtype mode.
    let nt_containers = extract_pure(indoc! {"
        package ntcont
        #Cfg: {
            nums: [...(int & >=1)]
            labels: {[string]: int & >=1}
            pair: [int & >=1, string]
        }
    "});
    let nt_err = emit(
        &nt_containers,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_unsupported_rule(UnsupportedRule::Error),
    )
    .expect_err("inline constrained list/map/tuple elements must fail in error mode");
    assert_eq!(nt_err.code(), "kyu.emit.unsupported_rule");
    let nt_comment = emit_schema(
        &nt_containers,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("inline constrained list/map/tuple elements should document unmapped rules");
    assert_snapshot!("reg_newtype_inline_container_rules", nt_comment.source);
}

#[rstest]
#[cfg(feature = "garde")]
fn garde_reports_sibling_tuple_elements_and_tuple_tail() {
    let src = indoc! {r#"
        package gtup
        #Port: int & >=1 & <=65535
        #Cfg: {
            ports: [#Port, #Port]
            open_pair: [string & !="", ...#Port]
        }
    "#};
    let schema = extract_pure(src);
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("garde sibling tuple and tail should emit");
    assert_snapshot!("reg_garde_sibling_tuple_and_tail", emitted.source);
}

#[rstest]
#[cfg(feature = "garde")]
fn garde_prefixes_nested_tuple_positions() {
    let src = indoc! {"
        package gnestup
        #Port: int & >=1 & <=65535
        #Pair: [#Port, #Port]
        #Cfg: {
            pairs: [#Pair, #Pair]
            tailed: [#Pair, ...#Pair]
        }
    "};
    let schema = extract_pure(src);
    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Garde)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("nested tuple garde rules should emit with outer prefixes");
    assert_snapshot!("reg_garde_nested_tuple_prefixes", emitted.source);
}

#[rstest]
#[cfg(feature = "newtype-validation")]
fn newtype_reports_inline_nested_float_string_list_map_tuple_and_pattern_rules() {
    let src = indoc! {r#"
        package ntdeep
        #InlineAlias: float & >=0.5 & <=9.5
        #RootRegex: string & =~"^[a-z]+$" & !~"^bad"
        #RootList: [...(int & >=1 & <=10)]
        #RootMap: {[string]: float & >0.0 & <1.0}
        #RootTuple: [string & !="", ...string & =~"^[a-z]+$" & !~"^tmp"]
        #Cfg: {
            nested_lists: [...([...(string & !="" & =~"^[a-z]+$" & !~"^x")])]
            nested_maps: {[string]: {[string]: null | (float & >=-1.5 & <=2.5)}}
            nested_tuple: [...[int & >=1 & <=9, ...float & >0.1 & <0.9]]
            aliased_list: [...#InlineAlias]
            [string]: int & >=2 & <=8
        }
    "#};
    let mut schema = extract_pure(src);
    // Attach list and string bounds onto the nested list elements so tests
    // exercise every inline branch in `unmapped.rs`.
    let Some(Shape::List(outer_list)) = schema
        .definitions
        .get(&SchemaId::new("ntdeep.#Cfg.nested_lists"))
        .map(|def| &def.shape)
    else {
        panic!("expected ntdeep.#Cfg.nested_lists to be Shape::List");
    };
    let nested_list_id = outer_list.element.clone();
    let Some(def) = schema.definitions.get_mut(&nested_list_id) else {
        panic!("missing inner list definition");
    };
    let Shape::List(list) = &mut def.shape else {
        panic!("expected inner list shape");
    };
    list.rules.min_len = Some(1);
    list.rules.max_len = Some(4);
    list.rules.unique = true;
    let nested_str_id = list.element.clone();
    if let Some(def) = schema.definitions.get_mut(&nested_str_id)
        && let Shape::Primitive {
            scalar: _,
            numeric_bounds: _,
            string_rules: Some(rules),
        } = &mut def.shape
    {
        rules.min_chars = Some(2);
        rules.max_chars = Some(16);
    }
    // Non-root inline alias so `collect_inline_child_rules` exercises Alias
    // traversal.
    schema
        .roots
        .retain(|id| id.as_str() != "ntdeep.#InlineAlias");

    let emitted = emit_schema(
        &schema,
        &Config::default()
            .with_validation(ValidationMode::Newtype)
            .with_unsupported_rule(UnsupportedRule::Comment),
    )
    .expect("deep inline newtype unmapped rules should emit");
    assert_snapshot!("reg_newtype_unmapped_deep", emitted.source);
}
