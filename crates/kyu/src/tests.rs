#[cfg(feature = "config")]
use std::path::PathBuf;

#[cfg(feature = "config")]
use kyu_config::ConfigError;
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
fn codegen_mode_distinguishes_write_and_check() {
    assert_ne!(codegen::Mode::Write, codegen::Mode::Check);
}
