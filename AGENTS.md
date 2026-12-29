# `kyu` agent guide

`kyu` generates Rust 2024 code from `CUE` schemas.
It extracts schemas into a versioned intermediate representation (`IR`).
It ships both a pure-Rust frontend and an opt-in Go [`cuelang.org/go/cue`][cue-go] frontend.
The emitter uses `quote`, `syn 3`, and `prettyplease`, plus [`bok`][bok-repo] presets.

## Rules

- Run cargo and tools through `mise`, not directly.
- Never build Rust on macOS laptops.
  Use GitHub Actions CI or a short-lived Linux build host.
  Always remove each host when done.
- Keep versions patch-only at `0.0.0`, `0.0.1-rc.*`, or `0.0.x` via [`verctl`][verctl-repo].
  Never bump to `0.1.0`.
- Bootstrap initial `0.0.0` crates once per crate locally with token-authenticated
  `mise run release:bootstrap` (skipping published crates) only after working code lands.
  Never publish empty namesquatting stubs.
  Switch to `0.0.1-rc.*` pre-releases in CI via `OIDC` trusted publishing until all surfaces are ready, then graduate `0.0.1`.
- Never shell out to an external `cue` CLI or sidecar binary.
- Never bundle or download opaque prebuilt binaries inside `crates.io` crates or `build.rs`.
  `kyu-go` compiles transparently from checked-in Go source in `crates/kyu-go/extractor/` via `go build -buildmode=c-archive` behind the opt-in `go` feature.
  Prebuilt binaries ship only as normal CI-built `kyu` CLI GitHub Releases for `mise`.
- Keep `kyu-macros` (`cue_include!`) backed only by `kyu-pure` so proc-macros stay pure Rust and fast in IDEs.
- Keep `crates/kyu-emit/` and `codegen/` on `quote`, `syn 3`, and `prettyplease`.
  Ban `syn 1` and `syn 2`, never `syn 3`.
  Add zero `rustfmt` subprocesses.
- Keep `crates/kyu-ir/` free of Go crates and free of proc-macro crates under default features.
- Follow `/rust-projects` naming: bare facade `kyu`, short `kyu-*` crates under `crates/<pkg>/`, no `Kind`/`Type`/`Value`/`Data` placeholder names, and `#[expect]` instead of `#[allow]`.
- Keep every user-facing domain-specific language (`DSL`) macro error-recovering over `proc_macro2::TokenStream` with `rust-analyzer` completion probes, never a recursive `macro_rules!` token-tree muncher.
- Keep internal codegen in excluded `codegen/` (`repo_root()`, zero `../..` paths) with `mise run codegen:check`.
- Gate each optional integration behind an additive `dep:*` Cargo feature.
- Split config homes by caller.
  The CLI reads standalone `.config/kyu.*`, `.kyu.*`, and `kyu.*` files only.
  `codegen/` crates use `kyu::codegen::Generator` or standalone files.
  `Cargo.toml` metadata (`[workspace.metadata.kyu]`, `[package.metadata.kyu]`) applies only to in-code helpers (`kyu-macros`, `build-rs`).
- Write config and `IR` schemas in `CUE` under `schemas/`.
  Export Draft 2020-12 JSON Schemas to `generated/schemas/`.
- Never pin dependency or tool versions in guidance docs because they drift.
  Always prefer the latest available dependency and tool releases when updating manifests (`Cargo.toml`, `go.mod`, `mise.toml`, `cue.mod/module.cue`).
- Build `kyu-cli` on the latest [`ctl-core`][ctl-core-repo] (`App`, `EnvPrefix` `KYU_*`, `skill!`/`topic!`/`doc!` in `crates/kyu-cli/src/skill.rs`, `CommandMeta`, `completion`, Usage `KDL`, `--input`, `mimalloc` on `musl`, `ctl-fixture`, and `packslip` archive packaging; never commit `skills/kyu/SKILL.md`).
- Keep emitted code clean, documented, and valid for [`bok`][bok-repo].
  Use scoped attributes and zero-arg `bool` flags unless `bool_mode = "param"` is set.
  Hoist to `#[bok(on(_, default))]` only when every builder field is already a bare default.
  Keep per-field `#[bok(default)]` on structs with any required field, and emit `#[bok(nested)]` only on composites with valid `Default`.
- Test with `#[rstest]`, `insta`, `trybuild`, and real `cue vet` checks.
- Follow the [architecture decisions][decisions] and [`tasks.yaml`][tasks].

Run `mise run verify` for all offline checks.

[cue-go]: https://pkg.go.dev/cuelang.org/go/cue
[bok-repo]: https://github.com/victor-software-house/bok
[ctl-core-repo]: https://github.com/victor-software-house/ctl-core
[verctl-repo]: https://github.com/victor-software-house/verctl
[decisions]: openspec/decisions/2026-12-28-kyu-architecture.md
[tasks]: tasks.yaml
