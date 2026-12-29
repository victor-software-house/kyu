//! Static files and error metadata compiled into `kyu-cli`.

#[cfg(feature = "diagnostics")]
use bok::{Defaults, Getter};

/// Template for `codegen/src/main.rs` written by `kyu init --codegen`.
pub(crate) const CODEGEN_MAIN_TEMPLATE: &str = include_str!("assets/codegen_main.rs.tmpl");

/// Static exit code and help text for one CLI error case.
#[cfg(feature = "diagnostics")]
#[derive(Clone, Debug, PartialEq, Eq, Getter, Defaults)]
#[bok(defaults(
    file = "src/assets/errors.toml",
    preset(section = "read_file", default),
    preset(section = "write_file"),
    preset(section = "missing_schema"),
    preset(section = "missing_output"),
    preset(section = "drift"),
    preset(section = "duplicate_output"),
    preset(section = "unsupported_package"),
    preset(section = "directory_schema"),
    preset(section = "init_exists"),
    preset(section = "feature_disabled"),
    preset(section = "vet_failed"),
    preset(section = "config_failed"),
    preset(section = "extract_failed"),
    preset(section = "emit_failed"),
))]
pub(crate) struct ErrorCatalogEntry {
    /// Exit code for this error.
    #[bok(getter(copy))]
    exit_code: u8,
    /// Help text shown below the error.
    help: String,
}
