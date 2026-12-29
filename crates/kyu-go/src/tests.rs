use rstest::rstest;

use super::*;

#[rstest]
fn default_limits_are_bounded() {
    let extractor = GoExtractor::new();
    assert_eq!(extractor.limits().deadline, Duration::from_secs(30));
    assert_eq!(extractor.limits().max_response_bytes, 32 * 1024 * 1024);
}

#[rstest]
fn stub_extract_reports_unavailable_and_size_limit() {
    let err = GoExtractor::new()
        .extract_source("a.cue", "package a")
        .expect_err("scaffold stub should return unavailable");
    assert_eq!(err.code(), "kyu.go.unavailable");

    let capped = GoExtractor::new().with_limits(ExtractLimits {
        deadline: Duration::from_secs(1),
        max_response_bytes: 2,
    });
    let big_err = capped
        .extract_source("a.cue", "package a")
        .expect_err("oversized input should fail");
    assert_eq!(big_err.code(), "kyu.extract.response_too_large");

    let timeout_err = GoExtractError::Timeout {
        deadline: Duration::from_secs(1),
    };
    assert_eq!(timeout_err.code(), "kyu.extract.timeout");
}

#[cfg(feature = "vet")]
#[rstest]
fn vet_stub_enforces_limits_and_reports_unavailable() {
    let req = VetRequest::new("a.cue", br#"{"ok":true}"#);
    let err = GoExtractor::new()
        .vet(&req)
        .expect_err("vet stub should return unavailable");
    assert_eq!(err.code(), "kyu.go.unavailable");

    let capped = GoExtractor::new().with_limits(ExtractLimits {
        deadline: Duration::from_secs(1),
        max_response_bytes: 2,
    });
    let cap_err = capped.vet(&req).expect_err("oversized payload should fail");
    assert_eq!(cap_err.code(), "kyu.extract.response_too_large");
}
