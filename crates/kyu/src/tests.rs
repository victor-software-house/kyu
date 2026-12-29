#[cfg(feature = "config")]
use std::path::PathBuf;

#[cfg(feature = "config")]
use kyu_config::ConfigError;
#[cfg(feature = "emit")]
use kyu_emit::EmitError;
#[cfg(any(feature = "pure", feature = "go"))]
use kyu_extract::ExtractError;
use rstest::rstest;

use super::*;

#[rstest]
fn feature_disabled_error_exposes_stable_code() {
    let err = Error::FeatureDisabled { feature: "go" };
    assert_eq!(err.code(), "kyu.feature_disabled");
}

#[cfg(feature = "config")]
#[rstest]
fn config_error_forwards_stable_code() {
    let err = Error::from(ConfigError::AmbiguousFile {
        first: PathBuf::from(".kyu.toml"),
        second: PathBuf::from("kyu.toml"),
    });
    assert_eq!(err.code(), "kyu.config.ambiguous_file");
}

#[cfg(any(feature = "pure", feature = "go"))]
#[rstest]
fn extract_error_forwards_stable_code() {
    let err = Error::from(ExtractError::NoBackend);
    assert_eq!(err.code(), "kyu.extract.no_backend");
}

#[cfg(feature = "codegen")]
#[rstest]
#[case::drift(Error::Drift { paths: String::from("`a.rs`") }, "kyu.codegen.drift")]
#[case::invalid_args(Error::InvalidArgs { arg: String::from("--x") }, "kyu.codegen.invalid_args")]
#[case::invalid_path(Error::InvalidPath { path: String::from("../x") }, "kyu.codegen.invalid_path")]
#[case::invalid_target(Error::InvalidTarget { detail: String::from("bad target") }, "kyu.codegen.invalid_target")]
#[case::missing_target(Error::MissingTarget, "kyu.codegen.missing_target")]
#[case::io(Error::Io { path: String::from("x"), source: io::Error::other("disk") }, "kyu.codegen.io")]
fn codegen_error_codes_stay_stable(#[case] err: Error, #[case] expected: &str) {
    assert_ne!(codegen::Mode::Write, codegen::Mode::Check);
    assert_eq!(err.code(), expected);
}

#[cfg(feature = "emit")]
#[rstest]
fn emit_error_forwards_stable_code() {
    let err = Error::from(EmitError::MissingDefinition {
        id: String::from("#X"),
    });
    assert_eq!(err.code(), "kyu.emit.missing_definition");
}
