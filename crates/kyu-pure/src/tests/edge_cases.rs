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

#[rstest]
fn folds_default_against_forward_ref_and_drops_eliminated_conjunction_defaults() {
    let src = indoc! {"
        #Svc: {
            port: *8080 | #Port
            bad_port: (*8080 | int) & >9000
            non_null: (*null | string) & string
        }
        #Port: int & >=1 & <=65535
    "};
    let schema = PureExtractor::new()
        .extract_source("ref_default.cue", src)
        .expect("ref default and conjunction default pruning should succeed");
    let Shape::Struct(ref svc) = schema
        .definition(&SchemaId::new("#Svc"))
        .expect("#Svc")
        .shape
    else {
        panic!("expected struct");
    };
    let port = svc.fields.iter().find(|f| f.name == "port").expect("port");
    assert_eq!(port.schema_id, SchemaId::new("#Port"));
    assert_eq!(port.default_literal, Some(Literal::Int { number: 8080 }));

    let bad = svc
        .fields
        .iter()
        .find(|f| f.name == "bad_port")
        .expect("bad_port");
    assert_eq!(bad.default_literal, None);

    let non_null = svc
        .fields
        .iter()
        .find(|f| f.name == "non_null")
        .expect("non_null");
    assert!(!non_null.nullable);
    assert_eq!(non_null.default_literal, None);
}

#[rstest]
fn unifies_forward_ref_struct_fields_and_rehomes_nested_children_without_and_prefix() {
    let src = indoc! {"
        #B: #A & {
            p: >0
            extra: string
        }
        #A: {
            p: #Port
            nested: {
                x: int
            }
        }
        #Port: int & <=65535
    "};
    let schema = PureExtractor::new()
        .extract_source("rehome.cue", src)
        .expect("forward ref field unification and nested rehoming should succeed");

    for id in schema.definitions.keys() {
        assert!(
            !id.as_str().contains(".$and."),
            "temporary $and prefix leaked into published IR id `{}`",
            id.as_str()
        );
    }

    let Shape::Struct(ref b) = schema.definition(&SchemaId::new("#B")).expect("#B").shape else {
        panic!("expected struct #B");
    };
    let p_field = b.fields.iter().find(|f| f.name == "p").expect("p field");
    let Shape::Primitive {
        scalar: Scalar::Int,
        numeric_bounds: Some(ref bounds),
        string_rules: None,
    } = schema.definition(&p_field.schema_id).expect("p def").shape
    else {
        panic!("expected unified bounded int for #B.p");
    };
    assert_eq!(bounds.int_min.map(|m| m.limit), Some(0));
    assert_eq!(bounds.int_max.map(|m| m.limit), Some(65535));

    let nested = b
        .fields
        .iter()
        .find(|f| f.name == "nested")
        .expect("nested field");
    assert_eq!(nested.schema_id, SchemaId::new("#B.nested"));
    assert!(schema.definition(&SchemaId::new("#B.nested.x")).is_some());
}

#[rstest]
fn preserves_shared_recursive_ref_any_merge_nested_scratch_and_recursive_disj() {
    let src = indoc! {"
        #X: { u: #User } & { u: #User }
        #User: { friend?: #User }
        #AnyMerge: { cfg: _ } & { cfg: { x: int } }
        #Outer: #OuterBase & { a: { a: >0 } }
        #OuterBase: { a: #Inner }
        #Inner: { a: int, b: string }
        #RecDisj: { next: *false | #RecDisj }
    "};
    let schema = PureExtractor::new()
        .extract_source("hard_unify.cue", src)
        .expect("recursive refs, any-merge, nested scratch, and recursive disj must succeed");

    for id in schema.definitions.keys() {
        assert!(!id.as_str().contains(".$and."));
    }
    assert!(
        schema
            .definition(&SchemaId::new("#AnyMerge.cfg.x"))
            .is_some()
    );
    assert!(schema.definition(&SchemaId::new("#Outer.a.a")).is_some());
    assert!(schema.definition(&SchemaId::new("#Outer.a.b")).is_some());

    let Shape::Struct(ref rec) = schema
        .definition(&SchemaId::new("#RecDisj"))
        .expect("#RecDisj")
        .shape
    else {
        panic!("expected struct #RecDisj");
    };
    assert!(matches!(
        schema
            .definition(&rec.fields[0].schema_id)
            .expect("next")
            .shape,
        Shape::Disjunction(_)
    ));
}

#[rstest]
fn rejects_conjunction_default_with_regex_constraint_instead_of_dropping() {
    let err = PureExtractor::new()
        .extract_source("regex_def.cue", r#"#A: { s: (*"abc" | string) & =~"^a" }"#)
        .expect_err("regex default verification must fail instead of silently dropping default");
    assert_eq!(err.code(), "kyu.pure.unsupported_dynamic");
}

#[rstest]
fn rehomes_non_struct_conjunction_multi_patterns_enum_default_and_caches_forward_refs() {
    let mut src = String::from(indoc! {r#"
        #ListMerge: _ & [...{ x: int }]
        #PatMerge: { a: int, [=~"^a"]: int } & { [=~"^b"]: int, [=~"^c"]: string }
        #EnumHolder: { level: *"info" | #Level }
        #Level: "debug" | "info"
    "#});
    for i in 0..24 {
        let next = i + 1;
        let _ = writeln!(
            src,
            "#Chain{i}: {{ x: *1 | #Chain{next}, y: *1 | #Chain{next} }}"
        );
    }
    src.push_str("#Chain24: { v: int }\n");

    let schema = PureExtractor::new()
        .extract_source("conj_hard.cue", &src)
        .expect("non-struct rehome, multi-pattern merge, enum default, and cached refs must pass");

    for id in schema.definitions.keys() {
        assert!(
            !id.as_str().contains(".$and."),
            "leaked $and id `{}`",
            id.as_str()
        );
    }
    assert!(
        schema
            .definition(&SchemaId::new("#ListMerge.$elem.x"))
            .is_some()
    );

    let Shape::Struct(ref pm) = schema
        .definition(&SchemaId::new("#PatMerge"))
        .expect("#PatMerge")
        .shape
    else {
        panic!("expected struct #PatMerge");
    };
    assert_eq!(pm.patterns.len(), 3);
    for pat in &pm.patterns {
        assert!(
            schema.definition(&pat.entry_schema).is_some(),
            "missing pattern entry `{}`",
            pat.entry_schema.as_str()
        );
    }

    let Shape::Struct(ref eh) = schema
        .definition(&SchemaId::new("#EnumHolder"))
        .expect("#EnumHolder")
        .shape
    else {
        panic!("expected struct #EnumHolder");
    };
    assert_eq!(eh.fields[0].schema_id, SchemaId::new("#Level"));
    assert_eq!(
        eh.fields[0].default_literal,
        Some(Literal::String {
            text: String::from("info")
        })
    );
}

#[rstest]
fn handles_rehomed_stems_any_ref_null_merge_mutual_fit_and_primitive_disj_defaults() {
    let src = indoc! {r#"
        #RehomeDisj: _ & ({ a: int } | { b: int })
        #AnyDef: _
        #NullMerge: { v: #AnyDef } & { v: *null | #AnyDef }
        #MutualB: { a: #MutualA & { y: int } }
        #MutualA: { x: *1 | #MutualB, y: int }
        #PortOrAuto: "auto" | int
        #PortHolder: { port: *8080 | #PortOrAuto }
    "#};
    let schema = PureExtractor::new()
        .extract_source("followup_conj.cue", src)
        .expect("all 4 follow-up conjunction cases should lower cleanly");

    let arm0 = schema
        .definition(&SchemaId::new("#RehomeDisj.0"))
        .expect("#RehomeDisj.0");
    assert!(!arm0.rust_stem.contains('$'));

    let Shape::Struct(ref nm) = schema
        .definition(&SchemaId::new("#NullMerge"))
        .expect("#NullMerge")
        .shape
    else {
        panic!("expected #NullMerge struct");
    };
    assert!(nm.fields[0].nullable);
    assert_eq!(nm.fields[0].default_literal, Some(Literal::Null));

    let Shape::Struct(ref ph) = schema
        .definition(&SchemaId::new("#PortHolder"))
        .expect("#PortHolder")
        .shape
    else {
        panic!("expected #PortHolder struct");
    };
    assert_eq!(ph.fields[0].schema_id, SchemaId::new("#PortOrAuto"));
    assert_eq!(
        ph.fields[0].default_literal,
        Some(Literal::Int { number: 8080 })
    );
}
