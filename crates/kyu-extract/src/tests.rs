use std::time::Duration;

#[cfg(feature = "pure")]
use indoc::indoc;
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

#[cfg(feature = "go")]
#[rstest]
fn go_extractor_implements_trait() {
    let req = ExtractRequest::from_source("demo.cue", "package demo");
    let err = GoExtractor::new()
        .extract(&req)
        .expect_err("go scaffold should report unavailable");
    assert_eq!(err.code(), "kyu.go.unavailable");
}
