# `rust-emitter-and-presets` Specification

## Purpose

Define deterministic Rust 2024 code emission, composable presets (`serde`, `bok`, validation, `schemars`), the first-class `kyu::codegen` workflow, and pure-Rust `kyu-macros`.

## Requirements

### Requirement: Pure-Rust in-process emission

`kyu-emit` SHALL generate Rust 2024 source using `quote`, `syn 3`, and `prettyplease` without `syn 2` crates or `rustfmt` subprocesses.

#### Scenario: Deterministic output across runs

- **WHEN** `kyu-emit` runs twice on the same `Schema` and config
- **THEN** it produces byte-identical Rust output with no timestamps

### Requirement: Lint-clean generated Rust 2024

Generated Rust SHALL satisfy strict workspace lint rules including `missing_docs`, `missing_debug_implementations`, `unreachable_pub`, and `clippy::pedantic`.

#### Scenario: Closed and open structs with defaults

- **WHEN** a `#Config` definition is closed and an open struct uses `...`
- **THEN** `#Config` emits `deny_unknown_fields`, the open struct flattens extra keys into a map, and both have doc comments and `Debug`

### Requirement: First-class `bok` preset

When the `bok` preset is enabled, `kyu-emit` SHALL emit idiomatic [`bok`][bok-repo] derives using strict scoped attributes.

#### Scenario: Unit string enum with single-source serde

- **WHEN** a field uses `"json" | "yaml" | "toml"` with `preset = "bok"`
- **THEN** the emitter outputs `#[derive(bok::EnumStr)]` with `#[bok(serde)]`, `Copy` `as_str(self)`, and no duplicate `#[serde(...)]` attributes

#### Scenario: Struct builder toggles bool flags

- **WHEN** a struct includes `enabled: bool` under `preset = "bok"`
- **THEN** `bok::Builder` emits zero-arg flag toggles unless `bool_mode = "param"` is configured

### Requirement: Composable validation and schema presets

`kyu-emit` SHALL support opt-in `garde`, zero-dependency `TryFrom` newtype checks, and `schemars` derives independently of `bok`.

#### Scenario: Bounded integer with `validation = "garde"`

- **WHEN** a field declares `port: int & >=1 & <=65535` with `garde` enabled
- **THEN** the emitted field has `#[garde(range(min = 1, max = 65535))]`

### Requirement: First-class excluded `codegen/` workflow

`kyu::codegen` SHALL provide a pure-Rust `Generator` builder taking `repo_root()` (no `../..` paths) and `Mode::Write | Check`.
Excluded `codegen/` crates SHALL use it to generate and drift-check committed `.rs` files without shelling out to a CLI.

#### Scenario: Detect drift in check mode

- **WHEN** `Generator::sync(Mode::Check)` runs after a `.cue` schema changes without regenerating
- **THEN** it returns a structured drift error listing the stale output paths without modifying disk

### Requirement: IDE-ready pure-Rust proc-macro

`kyu-macros` SHALL provide `cue_include!` backed exclusively by `kyu-pure` (zero Go, zero foreign function interface (`FFI`)) with error-recovering `proc_macro2::TokenStream` parsing, glob-import recovery probes for partial identifiers, and `const _: fn()` completion probes.

#### Scenario: Expand declarative schema inline in IDE

- **WHEN** a crate invokes `kyu::cue_include!` on a declarative `.cue` file
- **THEN** it expands cleanly inside `rustc` and IDEs without linking Go or running external tools

[bok-repo]: https://github.com/victor-software-house/bok
