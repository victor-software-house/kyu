# Proposal: `kyu` lossless `CUE` to Rust plan

Queue row: [KYU-001][tasks].
Decisions: [2026-12-28-kyu-architecture.md][decisions].
Survey: [research.md][research].
API examples: [docs/api.md][api-doc].

## Motivation

Rust projects using `CUE` often use JSON Schema bridges like `typify`.
That path drops closed structs, `#Def` types, defaults, bounds, `bytes`, regex rules, spans, doc comments, and `@rust(...)` tags.
Other crates also own `cue`, `cue-rs`, `cue-core`, `cue-cli`, and `cue-rust` on crates.io.

We want a lossless `CUE` to Rust tool in [`victor-software-house/kyu`][kyu-repo].
The tool never shells out to a `cue` CLI or fetches opaque binaries in `build.rs`.
Proc-macros stay pure Rust and fast in IDEs.
Excluded `codegen/` crates stay first-class.

## Changes

- Set up the workspace under `crates/kyu*` using the short, free `kyu` name (`kyu`, `kyu-ir`, `kyu-config`, `kyu-pure`, `kyu-go`, `kyu-extract`, `kyu-emit`, `kyu-macros`, `kyu-cli`).
  Add excluded `codegen/`, Go `crates/kyu-go/extractor/`, and `CUE` `schemas/`.
- Ship two in-process frontends behind `Extractor`:
  - `kyu-pure`: pure-Rust `CUE` frontend on `rscue-parser` and `rscue-core` (~16 small crates, keeps `File.comments`).
    It powers pure-Rust builds and `kyu-macros` (`cue_include!`).
  - `kyu-go`: opt-in source-built Go [`cuelang.org/go/cue`][cue-go] v0.18.1 `c-archive` behind a frozen 3-function C `ABI` (zero prebuilt downloads, `DOCS_RS` stub symbols, real `cue vet`).
- Define a schema intermediate representation (`IR`, `ir_version: 1`) and a Rust 2024 emitter on `quote`, `syn 3`, and `prettyplease`.
  Add `serde`, [`bok`][bok-repo] `0.0.5`, `garde`, `TryFrom` newtype, and `schemars` presets.
- Ship `kyu::codegen::Generator` (`root(repo_root())`, no `../..` paths, `Mode::Write | Check`) alongside the `kyu` CLI, `kyu-macros`, opt-in `build-rs`, and `*_tool.cue`.
- Split config by caller.
  The CLI reads `.config/kyu.*`, `.kyu.*`, and `kyu.*` (`TOML`, `YAML`, `JSON`, `CUE`) only.
  `codegen/` crates use the Rust builder or standalone files.
  `Cargo.toml` metadata (`[workspace.metadata.kyu]`, `[package.metadata.kyu]`) applies only to `kyu-macros` and `build-rs`.
- Add rows `KYU-001` through `KYU-008` and horizon row `KYU-009` in [`tasks.yaml`][tasks].

## Capabilities

- **`schema-ir-and-frontend`:** Pure-Rust extraction (`kyu-pure`), opt-in Go v0.18.1 extraction (`kyu-go`), schema `IR`, request limits, and `cue vet`.
- **`rust-emitter-and-presets`:** Rust 2024 code emission via `quote`, `syn 3`, and `prettyplease`, presets (`serde`, `bok 0.0.5`, validation, `schemars`), `kyu::codegen`, and `kyu-macros`.
- **`config-and-attributes`:** Caller-scoped config discovery, `Cargo.toml` metadata for macros, `bok`-style order, `@rust(...)` checks, and additive features.

## Impact

- Phase 1 adds docs, OpenSpec specs, crate research, and [`tasks.yaml`][tasks] only.
  It publishes zero crates and avoids namesquatting.
- Versions stay patch-only through [`verctl`][verctl-repo].
  Bootstrap `0.0.0` once per crate locally only after working code lands.
  Next, ship `0.0.1-rc.*` builds in CI through `OIDC` trusted publishing, then cut `0.0.1` (never `0.1.0`).
- The repo adopts the shared `rust-crate` template `v0.0.265` with `layout: workspace`, `rust_bok: true`, `published: true`, `repository_visibility: public`, and `merge_queue: true`.

[tasks]: ../../../tasks.yaml
[decisions]: ../../decisions/2026-12-28-kyu-architecture.md
[research]: research.md
[api-doc]: ../../../docs/api.md
[kyu-repo]: https://github.com/victor-software-house/kyu
[cue-go]: https://pkg.go.dev/cuelang.org/go/cue
[bok-repo]: https://github.com/victor-software-house/bok
[verctl-repo]: https://github.com/victor-software-house/verctl
