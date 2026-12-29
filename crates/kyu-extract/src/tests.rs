use std::time::Duration;

#[cfg(any(feature = "pure", feature = "go"))]
use indoc::indoc;
#[cfg(all(feature = "pure", feature = "go"))]
use kyu_ir::{DisjunctionForm, Shape};
use rstest::rstest;

use super::*;

#[rstest]
fn request_builder_sets_limits() {
    let limits = ExtractLimits {
        deadline: Duration::from_secs(5),
        max_response_bytes: 1024,
    };
    let req = ExtractRequest::from_source("demo.cue", "package demo").with_limits(limits);
    assert_eq!(req.limits, limits);
    assert_eq!(ExtractError::NoBackend.code(), "kyu.extract.no_backend");
    assert_eq!(ExtractError::NoBackend.span(), None);
}

#[cfg(feature = "pure")]
#[rstest]
fn pure_extractor_implements_trait() {
    let src = indoc! {"
        package demo
        #Cfg: { a: string }
    "};
    let req = ExtractRequest::from_source("demo.cue", src);
    let schema = PureExtractor::new()
        .extract(&req)
        .expect("pure extraction should succeed");
    assert_eq!(schema.ir_version, kyu_ir::IR_VERSION);
}

#[cfg(feature = "pure")]
#[rstest]
fn pure_extractor_rejects_directory_loading_with_dynamic_code() {
    let req = ExtractRequest::from_dir("schemas", None);
    let err = PureExtractor::new()
        .extract(&req)
        .expect_err("directory loading must require go backend");
    assert_eq!(err.code(), "kyu.pure.unsupported_dynamic");
}

#[cfg(all(feature = "pure", feature = "go"))]
#[rstest]
#[case::service_struct(indoc! {r#"
    package service
    // Service configuration.
    #Service: {
        // Listening port.
        port: *8080 | (int & >=1 & <=65535)
        // Optional host.
        host?: string & !="" & =~"^[a-z]+$"
        // Nullable proxy.
        proxy!: null | string
        tags: [...string]
        labels: {[string]: string}
    }
"#})]
#[case::string_enum(r#"#Format: *"json" | "yaml" | "toml""#)]
#[case::tagged_union(r#"#Event: { kind: "open", id: int } | { kind: "close", code: int }"#)]
#[case::untagged_union("#Shape: { r: number } | { w: number, h: number }")]
fn pure_and_go_frontends_achieve_ir_parity_on_declarative_schemas(#[case] src: &str) {
    let req = ExtractRequest::from_source("parity.cue", src);
    let pure_schema = PureExtractor::new()
        .extract(&req)
        .expect("pure frontend should succeed");
    let go_schema = GoExtractor::new()
        .extract(&req)
        .expect("go frontend should succeed");

    assert_parity(&pure_schema, &go_schema);
}

#[cfg(all(feature = "pure", feature = "go"))]
fn assert_parity(pure: &Schema, go: &Schema) {
    assert_eq!(pure.ir_version, go.ir_version);
    assert_eq!(pure.roots, go.roots);
    for root_id in &pure.roots {
        let p_def = pure.definition(root_id).expect("pure root exists");
        let g_def = go.definition(root_id).expect("go root exists");
        assert_eq!(p_def.rust_stem, g_def.rust_stem);
        assert_eq!(p_def.docs, g_def.docs);
        assert_shape_parity(pure, go, &p_def.shape, &g_def.shape);
    }
}

#[cfg(all(feature = "pure", feature = "go"))]
fn assert_shape_parity(pure: &Schema, go: &Schema, lhs: &Shape, rhs: &Shape) {
    match (lhs, rhs) {
        (Shape::Struct(a), Shape::Struct(b)) => {
            assert_eq!(a.openness, b.openness);
            assert_eq!(a.fields.len(), b.fields.len());
            for (fa, fb) in a.fields.iter().zip(b.fields.iter()) {
                assert_eq!(fa.name, fb.name);
                assert_eq!(fa.optional, fb.optional);
                assert_eq!(fa.required, fb.required);
                assert_eq!(fa.nullable, fb.nullable);
                assert_eq!(fa.default_literal, fb.default_literal);
                assert_eq!(fa.docs, fb.docs);
                let sa = pure.definition(&fa.schema_id).expect("pure field schema");
                let sb = go.definition(&fb.schema_id).expect("go field schema");
                assert_shape_parity(pure, go, &sa.shape, &sb.shape);
            }
        }
        (Shape::Disjunction(a), Shape::Disjunction(b)) => {
            assert_eq!(a.form, b.form);
            assert_eq!(a.tag_field, b.tag_field);
            assert_eq!(a.branches.len(), b.branches.len());
            if matches!(a.form, DisjunctionForm::StringEnum) {
                for (left, right) in a.branches.iter().zip(b.branches.iter()) {
                    assert_eq!(left.literal, right.literal);
                    assert_eq!(left.is_default, right.is_default);
                }
            }
        }
        (
            Shape::Primitive {
                scalar: sa,
                numeric_bounds: nba,
                string_rules: sra,
            },
            Shape::Primitive {
                scalar: sb,
                numeric_bounds: nbb,
                string_rules: srb,
            },
        ) => {
            assert_eq!(sa, sb);
            assert_eq!(nba, nbb);
            assert_eq!(sra, srb);
        }
        (Shape::List(a), Shape::List(b)) => {
            let ea = pure.definition(&a.element).expect("pure list elem");
            let eb = go.definition(&b.element).expect("go list elem");
            assert_shape_parity(pure, go, &ea.shape, &eb.shape);
        }
        (Shape::Map(a), Shape::Map(b)) => {
            assert_eq!(a.key_pattern, b.key_pattern);
            let ea = pure.definition(&a.entry_schema).expect("pure map entry");
            let eb = go.definition(&b.entry_schema).expect("go map entry");
            assert_shape_parity(pure, go, &ea.shape, &eb.shape);
        }
        (a, b) => assert_eq!(a, b),
    }
}

#[cfg(all(feature = "pure", feature = "go"))]
#[rstest]
fn eval_cue_config_falls_back_to_go_on_dynamic_config() {
    let src = indoc! {r#"
        package kyu
        let mode = "bok"
        preset: mode
    "#};
    let json = eval_cue_config("kyu.cue", src).expect("dynamic config should fall back to Go");
    assert_eq!(json, r#"{"preset":"bok"}"#);
}
