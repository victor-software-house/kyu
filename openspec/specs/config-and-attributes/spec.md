# `config-and-attributes` Specification

## Purpose

Define caller-scoped multi-format config discovery, `Cargo.toml` metadata for in-code helpers, `@rust(...)` attribute validation, checked precedence, and modular additive Cargo features.

## Requirements

### Requirement: Schema-validated config files

Standalone config files SHALL follow `schemas/config.cue`, exported as Draft 2020-12 JSON Schema to `generated/schemas/kyu.schema.json`.

#### Scenario: Reject unknown config key

- **WHEN** a config file contains a misspelled key such as `presett = "serde"`
- **THEN** config loading fails with code `kyu.config.unknown_key` and a close-match hint naming `preset`

### Requirement: Caller-scoped multi-format discovery

The standalone `kyu` CLI SHALL discover `.config/kyu.*`, `.kyu.*`, and `kyu.*` files in enabled `TOML`, `YAML`, `JSON`, or `CUE` formats and SHALL NOT read `Cargo.toml`.
In-code helpers (`kyu-macros`, `build-rs`) SHALL discover `[workspace.metadata.kyu]` and `[package.metadata.kyu]` alongside standalone files.

#### Scenario: CLI ignores Cargo.toml metadata

- **WHEN** `kyu generate` runs in a workspace with `[workspace.metadata.kyu]` and `.config/kyu.toml`
- **THEN** the CLI reads `.config/kyu.toml` and ignores `[workspace.metadata.kyu]`

#### Scenario: Reject ambiguous sibling config files

- **WHEN** both `.config/kyu.toml` and `kyu.toml` exist at the same scope without `--config` or `config = "..."`
- **THEN** loading fails with code `kyu.config.ambiguous_file` naming both files

### Requirement: Explicit `bok`-matching precedence

Every codegen knob SHALL cascade from built-in defaults through standalone files, `KYU_*` env vars, caller flags or builder overrides, and `@rust(...)`.
For in-code helpers only, inline `Cargo.toml` metadata SHALL override standalone files (matching `bok`).

#### Scenario: CLI flag beats environment variable

- **WHEN** `KYU_BOOL_MODE=flag` is exported and `--bool-mode=param` is passed on the CLI
- **THEN** the CLI flag wins and emits `bool` parameter setters

#### Scenario: Inline Cargo metadata beats standalone base in macros

- **WHEN** a package sets `preset = "serde"` in `.config/kyu.toml` and `preset = "bok"` in `[package.metadata.kyu]`
- **THEN** `kyu-macros` resolves `preset = "bok"`

#### Scenario: Field attribute overrides workspace preset

- **WHEN** workspace config sets `bool_mode = "flag"` and a field declares `@rust(bool_mode = "param")`
- **THEN** only that field emits a `bool` parameter setter

### Requirement: Strict `@rust(...)` attribute validation

The parser SHALL validate `@rust(...)` keys and conflicting option pairs using exact `CUE` source spans.

#### Scenario: Conflicting enum options

- **WHEN** a definition declares `@rust(enum_style = "untagged", tag = "k")`
- **THEN** checks fail with code `kyu.attr.conflict` pointing at the `CUE` line and column

### Requirement: Modular additive Cargo features

Workspace crates SHALL place optional integrations behind additive `dep:*` features so `--no-default-features` and pure-Rust default builds stay small and free of Go.

#### Scenario: Feature matrix check

- **WHEN** `mise run check:features` runs across workspace crates
- **THEN** `--no-default-features`, each single feature, and `--all-features` all build cleanly
