use indoc::indoc;
use insta::{Settings, assert_snapshot};
use kyu_ir::{
    BoundEdge, DisjunctionForm, IntBound, Literal, Scalar, SchemaId, Shape, StructOpenness,
};
use rscue_core::Span;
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
fn extracts_service_schema_with_docs_bounds_defaults_and_nullability() {
    let src = indoc! {r#"
        // Service runtime definitions.
        package service

        // HTTP service configuration.
        #Service: {
            // Listening port.
            port: *8080 | (int & >=1 & <=65535) // inline comment ignored
            // Optional host name.
            host?: string & !="" & =~"^[a-z][a-z0-9-]*$"
            // Nullable upstream proxy.
            proxy!: null | string
            // Attached tags.
            tags: [...string]
            // Static key-value metadata.
            labels: {[string]: string}
            // Output format.
            format: *"json" | "yaml" @rust(aliases(yaml = "yml"))
        } @deprecated("use #ServiceV2")
    "#};
    let schema = PureExtractor::new()
        .extract_source("schemas/service.cue", src)
        .expect("declarative CUE should extract cleanly");

    assert_eq!(schema.ir_version, kyu_ir::IR_VERSION);
    assert_eq!(schema.diagnostics, []);
    assert_eq!(schema.roots, [SchemaId::new("service.#Service")]);
    assert_eq!(schema.packages.len(), 1);
    assert_eq!(schema.packages[0].docs, ["Service runtime definitions."]);

    let svc = schema
        .definition(&SchemaId::new("service.#Service"))
        .expect("service definition should exist");
    assert_eq!(svc.rust_stem, "Service");
    assert_eq!(svc.docs, ["HTTP service configuration."]);
    assert_eq!(svc.deprecated.as_deref(), Some(r#""use #ServiceV2""#));

    let Shape::Struct(ref st) = svc.shape else {
        panic!("expected struct shape for #Service");
    };
    assert_eq!(st.openness, StructOpenness::Closed);
    assert_eq!(st.fields.len(), 6);

    assert_eq!(st.fields[0].name, "port");
    assert_eq!(st.fields[0].docs, ["Listening port."]);
    assert_eq!(
        st.fields[0].default_literal,
        Some(Literal::Int { number: 8080 })
    );
    assert!(!st.fields[0].optional && !st.fields[0].nullable);

    assert_eq!(st.fields[1].name, "host");
    assert_eq!(st.fields[1].docs, ["Optional host name."]);
    assert!(st.fields[1].optional && !st.fields[1].nullable);

    assert_eq!(st.fields[2].name, "proxy");
    assert!(st.fields[2].required && st.fields[2].nullable);

    let port_def = schema
        .definition(&st.fields[0].schema_id)
        .expect("port schema should exist");
    let Shape::Primitive {
        scalar,
        numeric_bounds: Some(ref bounds),
        string_rules: None,
    } = port_def.shape
    else {
        panic!("expected bounded integer primitive for port");
    };
    assert_eq!(scalar, Scalar::Int);
    assert_eq!(
        bounds.int_min,
        Some(IntBound {
            limit: 1,
            edge: BoundEdge::Inclusive,
        })
    );
    assert_eq!(
        bounds.int_max,
        Some(IntBound {
            limit: 65_535,
            edge: BoundEdge::Inclusive,
        })
    );

    let host_def = schema
        .definition(&st.fields[1].schema_id)
        .expect("host schema should exist");
    let Shape::Primitive {
        scalar: Scalar::String,
        numeric_bounds: None,
        string_rules: Some(ref rules),
    } = host_def.shape
    else {
        panic!("expected string rules for host");
    };
    assert!(rules.non_empty);
    assert_eq!(rules.patterns, ["^[a-z][a-z0-9-]*$"]);
}

#[rstest]
#[case::string_enum(
    r#"#Kind: *"json" | "yaml" | "toml""#,
    DisjunctionForm::StringEnum,
    None
)]
#[case::literal_enum("#Code: 200 | 404 | 500", DisjunctionForm::LiteralEnum, None)]
#[case::tagged_struct(
    r#"#Event: { kind: "start", id: int } | { kind: "stop", code: int }"#,
    DisjunctionForm::TaggedStruct,
    Some("kind")
)]
#[case::untagged_struct(
    "#Shape: { radius: number } | { width: number, height: number }",
    DisjunctionForm::Untagged,
    None
)]
#[case::mixed("#Mixed: string | { raw: bytes }", DisjunctionForm::Mixed, None)]
fn classifies_disjunction_forms(
    #[case] src: &str,
    #[case] expected_form: DisjunctionForm,
    #[case] expected_tag: Option<&str>,
) {
    let schema = PureExtractor::new()
        .extract_source("disj.cue", src)
        .expect("disjunction should lower");
    let root = schema.definition(&schema.roots[0]).expect("root exists");
    let Shape::Disjunction(ref disj) = root.shape else {
        panic!("expected disjunction shape, got {:?}", root.shape);
    };
    assert_eq!(disj.form, expected_form);
    assert_eq!(disj.tag_field.as_deref(), expected_tag);
}

#[rstest]
#[case::def_closed("#Box: { a: int }", StructOpenness::Closed)]
#[case::def_open_ellipsis("#Box: { a: int, ... }", StructOpenness::Open)]
#[case::regular_open("box: { a: int }", StructOpenness::Open)]
#[case::regular_closed_call("box: close({ a: int })", StructOpenness::Closed)]
#[case::closed_with_pattern(
    r#"#Box: { a: int, [=~"^x-"]: string }"#,
    StructOpenness::ClosedWithPattern
)]
fn lowers_struct_openness(#[case] src: &str, #[case] expected: StructOpenness) {
    let schema = PureExtractor::new()
        .extract_source("openness.cue", src)
        .expect("struct should lower");
    let root = schema.definition(&schema.roots[0]).expect("root exists");
    let Shape::Struct(ref st) = root.shape else {
        panic!("expected struct shape");
    };
    assert_eq!(st.openness, expected);
}

#[rstest]
#[case::int8("#V: int8", Scalar::Int, Some(-128), Some(127))]
#[case::uint16("#V: uint16", Scalar::Uint, Some(0), Some(65_535))]
#[case::uint64("#V: uint64", Scalar::Uint, Some(0), Some(i128::from(u64::MAX)))]
#[case::rune("#V: rune", Scalar::Uint, Some(0), Some(0x10_ffff))]
#[case::uint128("#V: uint128", Scalar::Uint, Some(0), None)]
fn lowers_predeclared_bounded_integers(
    #[case] src: &str,
    #[case] expected_scalar: Scalar,
    #[case] expected_min: Option<i128>,
    #[case] expected_max: Option<i128>,
) {
    let schema = PureExtractor::new()
        .extract_source("ints.cue", src)
        .expect("predeclared int should lower");
    let root = schema.definition(&schema.roots[0]).expect("root exists");
    let Shape::Primitive {
        scalar,
        numeric_bounds: Some(ref bounds),
        string_rules: None,
    } = root.shape
    else {
        panic!("expected bounded integer primitive");
    };
    assert_eq!(scalar, expected_scalar);
    assert_eq!(bounds.int_min.map(|b| b.limit), expected_min);
    assert_eq!(bounds.int_max.map(|b| b.limit), expected_max);
}

#[rstest]
#[case::decimal("#N: 42_000", Literal::Int { number: 42_000 })]
#[case::hex("#N: 0xFF", Literal::Int { number: 255 })]
#[case::octal("#N: 0o755", Literal::Int { number: 493 })]
#[case::binary("#N: 0b1010", Literal::Int { number: 10 })]
#[case::si_k("#N: 1.5K", Literal::Int { number: 1_500 })]
#[case::iec_ki("#N: 4Ki", Literal::Int { number: 4_096 })]
#[case::negative("#N: -99", Literal::Int { number: -99 })]
#[case::u128_large(
    "#N: 340282366920938463463374607431768211455",
    Literal::Uint { number: u128::MAX }
)]
fn lowers_integer_literal_forms(#[case] src: &str, #[case] expected: Literal) {
    let schema = PureExtractor::new()
        .extract_source("literals.cue", src)
        .expect("integer literal should lower");
    let root = schema.definition(&schema.roots[0]).expect("root exists");
    assert_eq!(root.shape, Shape::Literal { literal: expected });
}

#[rstest]
fn unifies_base_definition_into_extending_struct() {
    let src = indoc! {"
        package net
        #Base: {
            host: string
            port: int & >0
        }
        #Tls: #Base & {
            port: <=65535
            tls: *true | bool
        }
    "};
    let schema = PureExtractor::new()
        .extract_source("net.cue", src)
        .expect("conjunction should unify");
    let tls = schema
        .definition(&SchemaId::new("net.#Tls"))
        .expect("tls def exists");
    let Shape::Struct(ref st) = tls.shape else {
        panic!("expected unified struct");
    };
    assert_eq!(st.openness, StructOpenness::Closed);
    assert_eq!(st.embeddings, [SchemaId::new("net.#Base")]);
    assert_eq!(st.fields.len(), 3);
}

#[rstest]
fn lowers_tuples_with_optional_tail_and_shorthand_labels() {
    let src = indoc! {"
        #Pair: [string, int, ...bool]
        #Nested: outer: inner: string
    "};
    let schema = PureExtractor::new()
        .extract_source("compound.cue", src)
        .expect("tuple and shorthand labels should lower");
    let pair = schema
        .definition(&SchemaId::new("#Pair"))
        .expect("pair exists");
    let Shape::Tuple(ref tuple) = pair.shape else {
        panic!("expected tuple shape");
    };
    assert_eq!(tuple.elements.len(), 2);
    assert!(tuple.tail.is_some());

    let nested = schema
        .definition(&SchemaId::new("#Nested"))
        .expect("nested exists");
    let Shape::Struct(ref st) = nested.shape else {
        panic!("expected nested struct");
    };
    assert_eq!(st.fields.len(), 1);
    assert_eq!(st.fields[0].name, "outer");
}

#[rstest]
#[case::kyu_config_cue(
    indoc! {r#"
        package kyu
        preset: "bok"
        schemars: true
        targets: [{
            name: "service"
            input: "schemas/service.cue"
            output: "src/generated.rs"
        }]
    "#},
    r#"{"preset":"bok","schemars":true,"targets":[{"name":"service","input":"schemas/service.cue","output":"src/generated.rs"}]}"#
)]
#[case::skips_defs_and_hidden_and_escapes(
    indoc! {r#"
        #HiddenDef: { a: int }
        _secret: 123
        header: ["line\t1", "quote \"ok\""]
        count: -42
        empty: null
    "#},
    r#"{"header":["line\t1","quote \"ok\""],"count":-42,"empty":null}"#
)]
fn eval_concrete_json_renders_declarative_cue(#[case] src: &str, #[case] expected_json: &str) {
    let json = eval_concrete_json("kyu.cue", src).expect("concrete CUE should render to JSON");
    assert_eq!(json, expected_json);
}

#[rstest]
#[case::import(indoc! {r#"
    package dyn
    import "strings"
    #A: strings.MinRunes(1)
"#})]
#[case::for_comprehension(indoc! {"
    #A: { for k, v in _src { (k): v } }
"})]
#[case::interpolation(indoc! {r#"
    #A: "hello \(world)"
"#})]
#[case::stdlib_call(indoc! {"
    #A: len([1, 2])
"})]
#[case::let_binding(indoc! {"
    let x = 1
    #A: x
"})]
#[case::cyclic_unification(indoc! {"
    #A: #B & { x: int }
    #B: #A & { y: int }
"})]
#[case::bottom_literal("#A: _|_")]
fn rejects_dynamic_constructs_with_span_and_stable_code(
    #[context] ctx: Context,
    #[case] src: &str,
) {
    let err = PureExtractor::new()
        .extract_source("dyn.cue", src)
        .expect_err("dynamic CUE must fail in pure mode");
    assert_eq!(err.code(), "kyu.pure.unsupported_dynamic");
    assert!(err.span().is_some());
    case_settings(&ctx).bind(|| assert_snapshot!(err.to_string()));
}

#[rstest]
fn warns_on_empty_source() {
    let schema = PureExtractor::new()
        .extract_source("empty.cue", "   ")
        .expect("empty source should parse with warning");
    assert_eq!(schema.diagnostics.len(), 1);
}

#[rstest]
fn rejects_invalid_cue_syntax() {
    let extractor = PureExtractor::new();
    let src = indoc! {"
        package broken
        #Config: { port:
    "};
    let err = extractor
        .extract_source("broken.cue", src)
        .expect_err("broken syntax must fail");
    assert_eq!(err.code(), "kyu.pure.parse_error");
    assert!(err.span().is_some());
}

#[rstest]
fn enforces_input_byte_limit() {
    let limits = ExtractLimits {
        deadline: Duration::from_secs(5),
        max_response_bytes: 4,
    };
    let extractor = PureExtractor::new().with_limits(limits);
    assert_eq!(extractor.limits(), limits);
    let err = extractor
        .extract_source("big.cue", "package big")
        .expect_err("oversized input must fail");
    assert_eq!(err.code(), "kyu.extract.response_too_large");
    assert_eq!(err.span(), None);
}

#[rstest]
fn enforces_deadline_limit() {
    let limits = ExtractLimits {
        deadline: Duration::ZERO,
        max_response_bytes: 1024,
    };
    let err = PureExtractor::new()
        .with_limits(limits)
        .extract_source("slow.cue", "package slow\n")
        .expect_err("zero deadline must time out");
    assert_eq!(err.code(), "kyu.extract.timeout");
    assert_eq!(err.span(), None);
}

#[rstest]
fn forwards_warnings_and_notes_without_failing() {
    let source = indoc! {"
        package demo
        #Cfg: {}
    "};
    let file_id = FileId::new(0);
    let diagnostics = vec![
        Diagnostic::warning(Span::new(file_id, 13, 17), "unused alias")
            .with_code("W001")
            .with_note("remove unused alias"),
        Diagnostic::note(Span::dummy(), "context note"),
    ];
    let mapped =
        collect_diagnostics("demo.cue", source, diagnostics).expect("non-errors must not fail");
    assert_eq!(mapped.len(), 2);
    assert_eq!(mapped[0].severity, DiagnosticSeverity::Warning);
    assert_eq!(mapped[0].code, "kyu.pure.W001");
    assert_eq!(
        mapped[0].span,
        Some(SourceSpan {
            file: String::from("demo.cue"),
            range: ByteRange::new(2, 1, 13, 17),
        })
    );
    assert_eq!(mapped[0].hint.as_deref(), Some("remove unused alias"));
    assert_eq!(mapped[1].severity, DiagnosticSeverity::Note);
    assert_eq!(mapped[1].span, None);
}

#[rstest]
fn fails_when_error_follows_warning() {
    let file_id = FileId::new(0);
    let diagnostics = vec![
        Diagnostic::warning(Span::new(file_id, 0, 1), "minor warning"),
        Diagnostic::error(Span::new(file_id, 2, 4), "unexpected token"),
    ];
    let err = collect_diagnostics("demo.cue", "ab cd", diagnostics)
        .expect_err("error diagnostic must fail extraction");
    assert_eq!(err.code(), "kyu.pure.parse_error");
}
