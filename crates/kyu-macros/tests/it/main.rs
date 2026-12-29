//! Live compile-pass runtime tests and `trybuild` compile-fail tests for
//! `kyu_macros::cue_include!`.

use rstest::rstest;
use trybuild::TestCases;

mod serde_mod {
    kyu_macros::cue_include! {
        file = "tests/fixtures/basic/service.cue",
        preset = serde,
        validation = none,
    }
}

#[cfg(all(feature = "bok", feature = "newtype-validation"))]
mod bok_newtype_mod {
    kyu_macros::cue_include! {
        file = "tests/fixtures/rich/service.cue",
        preset = bok,
        validation = newtype,
        bool_mode = flag,
    }
}

#[rstest]
fn cue_include_serde_round_trips_at_runtime() {
    let parsed: serde_mod::Service = serde_json::from_str(r#"{"name":"api"}"#)
        .expect("serde deserialization should apply default");
    assert_eq!(parsed.name, "api");
    assert_eq!(parsed.port, 8080);
}

#[rstest]
#[cfg(all(feature = "bok", feature = "newtype-validation"))]
fn cue_include_bok_and_newtype_validate_and_build_at_runtime() {
    use bok_newtype_mod::{Format, ServiceConfig, ServiceConfigName, ServiceConfigPort};

    let name = ServiceConfigName::try_from(String::from("billing"))
        .expect("non-empty name should validate");
    let cfg = ServiceConfig::builder().name(name).without_tls().build();
    assert_eq!(cfg.name().as_str(), "billing");
    assert_eq!(cfg.port().get(), 8080);
    assert!(!cfg.tls());
    assert_eq!(cfg.format(), Format::Json);

    let err = ServiceConfigPort::try_from(0_u16).expect_err("port 0 must violate >=1 & <=65535");
    assert_eq!(
        err.to_string(),
        "ServiceConfigPort 0 violates >=1 & <=65535"
    );
}

#[rstest]
fn cue_include_trybuild_compile_fail_suite() {
    let cases = TestCases::new();
    cases.compile_fail("tests/ui/fail/*.rs");
}
