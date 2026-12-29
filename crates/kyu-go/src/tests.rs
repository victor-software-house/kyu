#[cfg(not(kyu_go_stub))]
use ctl_fixture::{fixtures, suite};
use indoc::indoc;
#[cfg(not(kyu_go_stub))]
use kyu_ir::{DisjunctionForm, SchemaId, Shape, StructOpenness};
use rstest::rstest;

use super::*;

#[rstest]
fn enforces_input_byte_limit() {
    let limits = ExtractLimits {
        deadline: Duration::from_secs(5),
        max_response_bytes: 4,
    };
    let extractor = GoExtractor::new().with_limits(limits);
    assert_eq!(extractor.limits(), limits);
    let err = extractor
        .extract_source("big.cue", "package big")
        .expect_err("oversized input must fail");
    assert_eq!(err.code(), "kyu.extract.response_too_large");
    assert_eq!(err.span(), None);
}

#[cfg(feature = "vet")]
#[rstest]
fn vet_enforces_payload_byte_limit() {
    let limits = ExtractLimits {
        deadline: Duration::from_secs(5),
        max_response_bytes: 2,
    };
    let req = VetRequest::new("schemas/service.cue", br#"{ "port": 8080 }"#.to_vec());
    let err = GoExtractor::new()
        .with_limits(limits)
        .vet(&req)
        .expect_err("oversized vet payload must fail");
    assert_eq!(err.code(), "kyu.extract.response_too_large");
}

#[cfg(kyu_go_stub)]
#[rstest]
fn stub_mode_reports_unavailable() {
    let src = indoc! {"
        package service
        #Cfg: { port: int }
    "};
    let err = GoExtractor::new()
        .extract_source("service.cue", src)
        .expect_err("stub build must report unavailable");
    assert_eq!(err.code(), "kyu.go.unavailable");
}

#[cfg(not(kyu_go_stub))]
#[rstest]
fn extracts_dynamic_cue_with_imports_and_comprehensions() {
    let src = indoc! {r#"
        package dyn

        import "strings"

        let prefix = "svc"

        // Dynamic service config.
        #Service: {
            name: string & strings.MinRunes(2) & strings.MaxRunes(40)
            label: "\(prefix)-api"
            format: *"json" | "yaml"
        }
    "#};
    let schema = GoExtractor::new()
        .extract_source("dyn.cue", src)
        .expect("Go bridge should evaluate dynamic CUE");
    assert_eq!(schema.ir_version, kyu_ir::IR_VERSION);
    assert_eq!(schema.roots, [SchemaId::new("dyn.#Service")]);

    let svc = schema
        .definition(&SchemaId::new("dyn.#Service"))
        .expect("dyn.#Service should exist");
    assert_eq!(svc.docs, ["Dynamic service config."]);
    let Shape::Struct(ref st) = svc.shape else {
        panic!("expected struct shape");
    };
    assert_eq!(st.openness, StructOpenness::Closed);
    assert_eq!(st.fields.len(), 3);

    let fmt_def = schema
        .definition(&st.fields[2].schema_id)
        .expect("format def should exist");
    let Shape::Disjunction(ref disj) = fmt_def.shape else {
        panic!("expected disjunction shape");
    };
    assert_eq!(disj.form, DisjunctionForm::StringEnum);
}

#[cfg(not(kyu_go_stub))]
#[rstest]
fn eval_json_evaluates_dynamic_cue_config() {
    let src = indoc! {r#"
        package kyu
        let mode = "bok"
        preset: mode
        schemars: true
    "#};
    let json = GoExtractor::new()
        .eval_json("kyu.cue", src)
        .expect("Go bridge should evaluate dynamic CUE config to JSON");
    let decoded: serde_json::Value =
        serde_json::from_str(&json).expect("output should be valid JSON");
    assert_eq!(decoded["preset"], "bok");
    assert_eq!(decoded["schemars"], true);
}

#[cfg(all(feature = "vet", not(kyu_go_stub)))]
enum VetOutcome {
    Accepted,
    Rejected,
}

#[cfg(all(feature = "vet", not(kyu_go_stub)))]
#[rstest]
#[case::valid(r#"{"port":8080,"name":"api"}"#, VetOutcome::Accepted)]
#[case::out_of_range(r#"{"port":70000,"name":"api"}"#, VetOutcome::Rejected)]
#[case::extra_closed_field(r#"{"port":8080,"name":"api","extra":1}"#, VetOutcome::Rejected)]
fn vet_validates_json_payloads_against_cue_schema(
    #[case] payload: &str,
    #[case] expected: VetOutcome,
) {
    let schema_src = indoc! {r#"
        package service
        #Service: {
            port: int & >=1 & <=65535
            name: string & !=""
        }
    "#};
    let req = VetRequest::from_source("service.cue", schema_src, payload.as_bytes().to_vec())
        .with_definition("#Service");
    let res = GoExtractor::new().vet(&req);
    match expected {
        VetOutcome::Accepted => res.expect("valid payload must pass cue vet"),
        VetOutcome::Rejected => {
            let err = res.expect_err("invalid payload must fail cue vet");
            assert_eq!(err.code(), "kyu.go.vet_error");
        }
    }
}

#[cfg(not(kyu_go_stub))]
#[rstest]
fn extract_dir_loads_multi_file_cue_package() {
    let tree = fixtures!("pkg_dir");
    let suite = suite!();
    let root = suite.scenario("multi").seed(&tree);

    let schema = GoExtractor::new()
        .extract_dir(root.path(), Some("demo"))
        .expect("Go extractor should load multi-file directory");
    assert!(schema.definition(&SchemaId::new("demo.#Svc")).is_some());
}

#[cfg(not(kyu_go_stub))]
#[rstest]
fn reports_parse_error_with_span_and_eval_json_errors() {
    let err = GoExtractor::new()
        .extract_source("broken.cue", "#Bad: { port:")
        .expect_err("broken syntax must fail");
    assert_eq!(err.code(), "kyu.go.parse_error");
    assert!(err.span().is_some());

    let eval_err = GoExtractor::new()
        .eval_json("nonconcrete.cue", "port: int")
        .expect_err("non-concrete CUE must fail eval_json");
    assert_eq!(eval_err.code(), "kyu.go.eval_error");
}

#[cfg(all(feature = "vet", not(kyu_go_stub)))]
#[rstest]
fn vet_rejects_non_utf8_and_missing_definition() {
    let bad_utf8 = VetRequest::from_source("a.cue", "#A: { x: int }", vec![0xff, 0xfe]);
    let err = GoExtractor::new()
        .vet(&bad_utf8)
        .expect_err("non-utf8 payload must fail");
    assert_eq!(err.code(), "kyu.go.vet_error");
    assert_eq!(err.span(), None);

    let missing_def = VetRequest::from_source("a.cue", "#A: { x: int }", br#"{"x":1}"#.to_vec())
        .with_definition("#Missing");
    let err = GoExtractor::new()
        .vet(&missing_def)
        .expect_err("missing definition must fail");
    assert_eq!(err.code(), "kyu.go.vet_error");
}

#[rstest]
#[case::unavailable(
    GoExtractError::Unavailable { reason: "stub" },
    "kyu.go.unavailable"
)]
#[case::timeout(
    GoExtractError::Timeout { deadline: Duration::from_secs(1) },
    "kyu.extract.timeout"
)]
#[case::bridge(
    GoExtractError::Bridge { message: String::from("broken") },
    "kyu.go.bridge_error"
)]
fn error_code_and_span_cover_all_variants(
    #[case] err: GoExtractError,
    #[case] expected_code: &str,
) {
    assert_eq!(err.code(), expected_code);
    assert_eq!(err.span(), None);
}
