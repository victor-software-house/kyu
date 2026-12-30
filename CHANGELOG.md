# Changelog

## kyu [0.0.3](https://github.com/victor-software-house/kyu/compare/v0.0.2...v0.0.3) - 2026-12-30

- Warn with `kyu.go.unsupported_constraint` when multi-kind checks fall back to `AnyShape` ([`4318125`](https://github.com/victor-software-house/kyu/commit/4318125111be87ffed83bd5f88af0a40c1dd214f)).

## kyu [0.0.2](https://github.com/victor-software-house/kyu/compare/v0.0.1...v0.0.2) - 2026-12-30

- Upgrade `ctl-core` to `0.9.0-rc.31`.
  `kyu skill` now drops the repeated blurb below its title ([`e4c9752`](https://github.com/victor-software-house/kyu/commit/e4c975258b11fe544678e6c4b9938ce1810038af)).

## kyu [0.0.1](https://github.com/victor-software-house/kyu/compare/v0.0.1-rc.3...v0.0.1) - 2026-12-29

### Added

- Add the initial `kyu` `CUE`-to-Rust 2024 workspace crates: `kyu-ir`, `kyu-config`, `kyu-pure`, `kyu-go`, `kyu-extract`, `kyu-emit`, `kyu`, `kyu-macros`, and `kyu-cli` ([`9b046ce`](https://github.com/victor-software-house/kyu/commit/9b046ce3cc3e942a38e00f9db87c19a122f7c879)).

### Changed

- Add `cue vet` round-trip tests across all presets, ship signed `packslip` CLI archives for macOS and Linux, and cut `0.0.1` ([`d9dc955`](https://github.com/victor-software-house/kyu/commit/d9dc955219e38d180d8f03d54c9ab30dd034fa9d)).

### Breaking

- **emit**: Add `bok`, `garde`, `TryFrom` newtype, and `schemars` presets to `kyu-emit`.
  Mark `EmitError` `#[non_exhaustive]` and add `EmitError::FeatureDisabled`.
  Scope `kyu::codegen` stale-file pruning to each target header ([`2eac009`](https://github.com/victor-software-house/kyu/commit/2eac00950e0a274d8fc49271aeb7284a66e665ba)).
- **cli**: - Upgrade `ctl-core` and `ctl-fixture` to `0.9.0-rc.29`.
  - Complete `kyu` CLI verbs (`generate`, `check`, `vet`, `ir dump`, `schema export`, `init --codegen`), progressive `skill` topics, `[workspace.metadata.size]` budgets, and `#[derive(ctl_core::Diagnostic)]` span errors.
  - Upgrade `kyu-macros` (`cue_include!`) with error-recovering `syn 3` parsing, Cargo metadata cascading, `include_bytes!` config anchors, and zero-runtime-byte editor probes.
  - Add opt-in `kyu::build_rs` `OUT_DIR` helper, `examples/generate_tool.cue`, and `#[non_exhaustive]` on `kyu::Error` and `kyu_cli::CliError` ([`97a7ce9`](https://github.com/victor-software-house/kyu/commit/97a7ce95411c18b94f6037a0166c1b55844f89e5)).

## kyu [0.0.1-rc.3](https://github.com/victor-software-house/kyu/compare/v0.0.1-rc.2...v0.0.1-rc.3) - 2026-12-29

- Add `cue vet` round-trip tests across all presets, ship signed `packslip` CLI archives for macOS and Linux, and cut `0.0.1` ([`d9dc955`](https://github.com/victor-software-house/kyu/commit/d9dc955219e38d180d8f03d54c9ab30dd034fa9d)).

## kyu [0.0.1-rc.2](https://github.com/victor-software-house/kyu/compare/v0.0.1-rc.1...v0.0.1-rc.2) - 2026-12-29

### Breaking

- **cli**: - Upgrade `ctl-core` and `ctl-fixture` to `0.9.0-rc.29`.
  - Complete `kyu` CLI verbs (`generate`, `check`, `vet`, `ir dump`, `schema export`, `init --codegen`), progressive `skill` topics, `[workspace.metadata.size]` budgets, and `#[derive(ctl_core::Diagnostic)]` span errors.
  - Upgrade `kyu-macros` (`cue_include!`) with error-recovering `syn 3` parsing, Cargo metadata cascading, `include_bytes!` config anchors, and zero-runtime-byte editor probes.
  - Add opt-in `kyu::build_rs` `OUT_DIR` helper, `examples/generate_tool.cue`, and `#[non_exhaustive]` on `kyu::Error` and `kyu_cli::CliError` ([`97a7ce9`](https://github.com/victor-software-house/kyu/commit/97a7ce95411c18b94f6037a0166c1b55844f89e5)).
- **emit**: Add `bok`, `garde`, `TryFrom` newtype, and `schemars` presets to `kyu-emit`.
  Mark `EmitError` `#[non_exhaustive]` and add `EmitError::FeatureDisabled`.
  Scope `kyu::codegen` stale-file pruning to each target header ([`2eac009`](https://github.com/victor-software-house/kyu/commit/2eac00950e0a274d8fc49271aeb7284a66e665ba)).

## kyu 0.0.1-rc.1 - 2026-12-29

### Added

- Add the initial `kyu` `CUE`-to-Rust 2024 workspace crates: `kyu-ir`, `kyu-config`, `kyu-pure`, `kyu-go`, `kyu-extract`, `kyu-emit`, `kyu`, `kyu-macros`, and `kyu-cli` ([`9b046ce`](https://github.com/victor-software-house/kyu/commit/9b046ce3cc3e942a38e00f9db87c19a122f7c879)).
