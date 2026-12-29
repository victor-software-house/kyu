use std::fmt::Write as _;

use indoc::indoc;
use kyu_ir::{BoundEdge, DisjunctionForm, Literal, Scalar, SchemaId, Shape, StructOpenness};
use rstest::rstest;

use crate::PureExtractor;

#[rstest]
fn preserves_quoted_underscore_and_hash_labels() {
    let src = indoc! {r##"
        "_top": string
        "#tag": int
        #Cfg: {
            "_id": string
            _hidden: int
        }
    "##};
    let schema = PureExtractor::new()
        .extract_source("quoted.cue", src)
        .expect("quoted labels should lower");
    assert!(schema.definition(&SchemaId::new("_top")).is_some());
    assert!(schema.definition(&SchemaId::new("#tag")).is_some());
    assert_eq!(schema.roots, [SchemaId::new("#Cfg")]);

    let cfg = schema
        .definition(&SchemaId::new("#Cfg"))
        .expect("#Cfg exists");
    let Shape::Struct(ref st) = cfg.shape else {
        panic!("expected struct");
    };
    assert_eq!(st.fields.len(), 1);
    assert_eq!(st.fields[0].name, "_id");
}

#[rstest]
#[case::null_first("#Cfg: { v: *null | string }")]
#[case::null_second("#Cfg: { v: string | *null }")]
fn preserves_nullability_for_marked_null_default(#[case] src: &str) {
    let schema = PureExtractor::new()
        .extract_source("null_def.cue", src)
        .expect("marked null default should lower");
    let cfg = schema
        .definition(&SchemaId::new("#Cfg"))
        .expect("#Cfg exists");
    let Shape::Struct(ref st) = cfg.shape else {
        panic!("expected struct");
    };
    assert!(st.fields[0].nullable);
    assert_eq!(st.fields[0].default_literal, Some(Literal::Null));
}

#[rstest]
#[case::string_vs_int(r#"#Cfg: { v: *"auto" | int }"#)]
#[case::string_vs_struct(r#"#Cfg: { v: *"none" | { x: int } }"#)]
fn refuses_invalid_default_folding_in_disjunctions(#[case] src: &str) {
    let schema = PureExtractor::new()
        .extract_source("bad_fold.cue", src)
        .expect("mixed disjunction should stay intact");
    let cfg = schema
        .definition(&SchemaId::new("#Cfg"))
        .expect("#Cfg exists");
    let Shape::Struct(ref st) = cfg.shape else {
        panic!("expected struct");
    };
    let field_def = schema
        .definition(&st.fields[0].schema_id)
        .expect("field def exists");
    assert!(matches!(field_def.shape, Shape::Disjunction(_)));
    assert_eq!(st.fields[0].default_literal, None);
}

#[rstest]
#[case::intersect_clears_nullable("#Cfg: { v: (null | string) & string }", false)]
#[case::any_preserves_nullable("#Cfg: { v: (null | string) & _ }", true)]
fn intersects_nullability_across_conjunction(#[case] src: &str, #[case] expected_nullable: bool) {
    let schema = PureExtractor::new()
        .extract_source("null_and.cue", src)
        .expect("conjunction should lower");
    let cfg = schema
        .definition(&SchemaId::new("#Cfg"))
        .expect("#Cfg exists");
    let Shape::Struct(ref st) = cfg.shape else {
        panic!("expected struct");
    };
    assert_eq!(st.fields[0].nullable, expected_nullable);
}

#[rstest]
fn preserves_standalone_disjunctions_outside_struct_fields() {
    let src = indoc! {"
        #TopNull: null | string
        #TopListNull: [...(null | string)]
    "};
    let schema = PureExtractor::new()
        .extract_source("standalone.cue", src)
        .expect("standalone disjunctions should lower");
    let top_null = schema
        .definition(&SchemaId::new("#TopNull"))
        .expect("#TopNull");
    assert!(matches!(top_null.shape, Shape::Disjunction(_)));

    let list_def = schema
        .definition(&SchemaId::new("#TopListNull"))
        .expect("#TopListNull");
    let Shape::List(ref list) = list_def.shape else {
        panic!("expected list");
    };
    let elem = schema.definition(&list.element).expect("list elem");
    assert!(matches!(elem.shape, Shape::Disjunction(_)));
}

#[rstest]
fn threads_closedness_into_lists_patterns_and_close_call() {
    let src = indoc! {r#"
        #Closed: {
            items: [...{ id: int }]
            pats: { [=~"^a"]: int, [=~"^b"]: string }
            mapped: { [string]: port: int }
        }
        closed_box: close({ inner: { a: int } })
    "#};
    let schema = PureExtractor::new()
        .extract_source("struct_rules.cue", src)
        .expect("struct rules should lower");

    let closed = schema
        .definition(&SchemaId::new("#Closed"))
        .expect("#Closed exists");
    let Shape::Struct(ref st) = closed.shape else {
        panic!("expected #Closed struct");
    };
    let Shape::List(ref items) = schema
        .definition(&st.fields[0].schema_id)
        .expect("items")
        .shape
    else {
        panic!("expected list");
    };
    let Shape::Struct(ref item_st) = schema.definition(&items.element).expect("item").shape else {
        panic!("expected item struct");
    };
    assert_eq!(item_st.openness, StructOpenness::Closed);

    let Shape::Struct(ref pats_st) = schema
        .definition(&st.fields[1].schema_id)
        .expect("pats")
        .shape
    else {
        panic!("expected pats struct");
    };
    assert_eq!(pats_st.patterns.len(), 2);
    assert_ne!(
        pats_st.patterns[0].entry_schema,
        pats_st.patterns[1].entry_schema
    );

    let Shape::Map(ref mapped) = schema
        .definition(&st.fields[2].schema_id)
        .expect("mapped")
        .shape
    else {
        panic!("expected map");
    };
    assert!(matches!(
        schema
            .definition(&mapped.entry_schema)
            .expect("entry")
            .shape,
        Shape::Struct(_)
    ));

    let Shape::Struct(ref outer) = schema
        .definition(&SchemaId::new("closed_box"))
        .expect("closed_box")
        .shape
    else {
        panic!("expected closed_box struct");
    };
    assert_eq!(outer.openness, StructOpenness::Closed);
    let Shape::Struct(ref inner) = schema
        .definition(&outer.fields[0].schema_id)
        .expect("inner")
        .shape
    else {
        panic!("expected inner struct");
    };
    assert_eq!(inner.openness, StructOpenness::Open);
}

#[rstest]
fn expands_shorthand_defs_propagates_defaults_and_classifies_forward_unions() {
    let src = indoc! {r#"
        #Port: *8080 | int
        #Svc: { port: #Port & >0 }
        #Nested: outer: string
        #User: #Nested
        #Ext: #Nested & { extra: int }
        #Event: #Start | #Stop
        #Start: { kind: "start", id: int }
        #Stop: { kind: "stop", code: int }
    "#};
    let schema = PureExtractor::new()
        .extract_source("refs.cue", src)
        .expect("reference patterns should lower");

    let Shape::Struct(ref svc) = schema
        .definition(&SchemaId::new("#Svc"))
        .expect("#Svc")
        .shape
    else {
        panic!("expected #Svc struct");
    };
    assert_eq!(
        svc.fields[0].default_literal,
        Some(Literal::Int { number: 8080 })
    );

    assert!(matches!(
        schema
            .definition(&SchemaId::new("#User"))
            .expect("#User")
            .shape,
        Shape::Ref { target: _ }
    ));

    let Shape::Struct(ref ext) = schema
        .definition(&SchemaId::new("#Ext"))
        .expect("#Ext")
        .shape
    else {
        panic!("expected #Ext struct");
    };
    assert_eq!(ext.fields.len(), 2);

    let Shape::Disjunction(ref ev) = schema
        .definition(&SchemaId::new("#Event"))
        .expect("#Event")
        .shape
    else {
        panic!("expected #Event disjunction");
    };
    assert_eq!(ev.form, DisjunctionForm::TaggedStruct);
    assert_eq!(ev.tag_field.as_deref(), Some("kind"));
}

#[rstest]
fn tightens_float_bounds_and_allows_int_with_float_bound() {
    let src = indoc! {"
        #FloatTight: >=1.5 & >=0.5 & >1.5 & <=10.5 & <=2.5 & <2.5
        #IntFloatBound: int & >=0.5
    "};
    let schema = PureExtractor::new()
        .extract_source("bounds.cue", src)
        .expect("float bounds should lower");

    let Shape::Primitive {
        scalar: Scalar::Number,
        numeric_bounds: Some(ref fbounds),
        string_rules: None,
    } = schema
        .definition(&SchemaId::new("#FloatTight"))
        .expect("#FloatTight")
        .shape
    else {
        panic!("expected tightened float bounds");
    };
    assert_eq!(
        fbounds.float_min.as_ref().map(|b| b.limit.as_str()),
        Some("1.5")
    );
    assert_eq!(
        fbounds.float_min.as_ref().map(|b| b.edge),
        Some(BoundEdge::Exclusive)
    );
    assert_eq!(
        fbounds.float_max.as_ref().map(|b| b.limit.as_str()),
        Some("2.5")
    );
    assert_eq!(
        fbounds.float_max.as_ref().map(|b| b.edge),
        Some(BoundEdge::Exclusive)
    );

    assert!(matches!(
        schema
            .definition(&SchemaId::new("#IntFloatBound"))
            .expect("#IntFloatBound")
            .shape,
        Shape::Primitive {
            scalar: Scalar::Int,
            numeric_bounds: Some(_),
            string_rules: None,
        }
    ));
}

#[rstest]
fn deduplicates_repeated_conjunction_references_without_exponential_blowup() {
    let mut src = String::from("#A0: { x: int }\n");
    for i in 1..=25 {
        let prev = i - 1;
        let _ = writeln!(src, "#A{i}: #A{prev} & #A{prev}");
    }
    let schema = PureExtractor::new()
        .extract_source("chain.cue", &src)
        .expect("deduplicated conjunction chain must finish quickly");
    assert!(schema.definition(&SchemaId::new("#A25")).is_some());
}
