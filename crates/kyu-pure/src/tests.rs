use std::time::Duration;

use indoc::indoc;
use rstest::rstest;

use super::*;

#[rstest]
fn parses_declarative_cue_source() {
    let extractor = PureExtractor::new();
    let src = indoc! {"
        package service
        #Config: { port: *8080 | int }
    "};
    let schema = extractor
        .extract_source("service.cue", src)
        .expect("valid CUE should parse");
    assert_eq!(schema.ir_version, kyu_ir::IR_VERSION);
    assert_eq!(schema.diagnostics, []);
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
}

#[rstest]
fn unsupported_dynamic_code_is_stable() {
    let err = PureExtractError::UnsupportedDynamic {
        file: String::from("dyn.cue"),
        detail: String::from("for comprehension"),
    };
    assert_eq!(err.code(), "kyu.pure.unsupported_dynamic");
}
