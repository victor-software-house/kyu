# Tasks: `kyu` phased rollout

Queue rows live in [`tasks.yaml`][tasks].
Keep versions patch-only at `0.0.0`, `0.0.1-rc.*`, and `0.0.x` via [`verctl`][verctl-repo].
Never compile Rust on macOS laptops.

## Phase 1: Locked architecture and research (`KYU-001`)

- [x] `KYU-001.1` Survey `libcue`, `cue`, `cue-rs`, `cue-core`, `cue-rust`, `cuengine`, `rscue`, `bok`, `ctl-core`, `cue` CLI, sibling `codegen/` patterns, and crates.io names.
  Verify: [`research.md`][research] pins every inspected repo by commit SHA and records free `kyu` crate names.
  - 2026-12-28 UTC: Verified all 7 repos, `rscue-parser` (~16 crates) vs `rscue-evaluator` (210 crates), `cue` v0.18.1 (23 MB), and `kyu` HTTP 404 on crates.io.
- [x] `KYU-001.2` Author locked OpenSpec proposal, design, specs, decisions, and `tasks.yaml` (including `KYU-009` horizon row).
  Verify: `mise run specs`, `mise run specs:budget`, `lint:md`, `lint:prose`, and `qctl check` pass.
- [x] `KYU-001.3` Operator reviews and approves the locked plan PR on `victor-software-house/kyu` before scaffolding starts.
  Verify: operator approval recorded on the plan PR and the plan PR merged to `main`.
  - 2026-12-29 UTC: Operator approved [PR #1][pr-1] and it merged to `main` at `83e99d0` with all checks green and zero open threads.

## Phase 2: Workspace scaffold and `verctl` wiring (`KYU-002`)

- [x] `KYU-002.1` Scaffold `crates/kyu-{ir,config,pure,go,extract,emit,macros,cli}/`, excluded `codegen/`, `schemas/`, `generated/schemas/`, `mise` tasks (`codegen:check`, `check:schemas`), `copier update --data` (`deny_bans`, `feature_sets`, `generated_paths`), `.config/ver.toml`, `.config/packslip.toml`, and `OIDC` `release.yml`.
  Verify: `mise run verify`, `mise run codegen:check`, and `mise run check:schemas` pass in CI.
  - 2026-12-29 UTC: Merged [PR #2][pr-2] at `4282ac2` with all checks green (including `verify:coverage`), zero open threads, and `release.yml` registered on `main` (`.config/ver.toml` and `push` trigger follow in `KYU-003`).

## Phase 3: Schema `IR` and caller-scoped config (`KYU-003`)

- [x] `KYU-003.1` Implement `kyu-ir` (`ir_version: 1`, zero Go crates, zero default proc-macro deps) and `schemas/ir.cue` with additive `serde`, `schema`, and `bok` features.
  Verify: `rstest` and `insta` `IR` snapshot tests pass in CI.
  - 2026-12-29 UTC: Implemented lossless `ir_version: 1` `Schema`, `Definition`, `Shape`, `Literal`, `NumericBounds`, `StringRules`, `ListRules`, `ConstraintRule`, and zero-alloc decimal-string `i128`/`u128` codecs; verified golden `IR` snapshot passes `cue vet -c ./schemas -d '#Schema'`.
- [x] `KYU-003.2` Implement `kyu-config`, `schemas/config.cue`, `codegen/` grammar, CLI standalone discovery (`.config/kyu.*`, `.kyu.*`, `kyu.*`), in-code `Cargo.toml` metadata discovery (`[workspace/package.metadata.kyu]`), `TOML`/`YAML`/`JSON` loading, and `@rust(...)` validation.
  Verify: `mise run codegen:check`, `mise run check:schemas`, ambiguity, caller-split, and cascade tests pass.
  - 2026-12-29 UTC: Added `bok::Partial` config layers, `CallerScope::Cli` and `CallerScope::InCode` lookup, `KYU_*` env vars, typo hints, and `@rust(...)` checks.
    Added `.config/ver.toml` and merged [PR #3][pr-3] at `67afc4b`.

## Phase 4: Pure-Rust and Go frontends (`KYU-004`)

- [x] `KYU-004.1` Implement `kyu-pure` over private `rscue-parser` + `rscue-core` (~16 crates, pure Rust, zero Go) with `File.comments` doc capture, declarative schema extraction, and `kyu.pure.unsupported_dynamic` diagnostics.
  Verify: pure-Rust fixture tests, doc-comment tests, and dynamic-feature error snapshots pass in CI.
  - 2026-12-29 UTC: Built `kyu-pure` (`eval`, `unify`, `literal`, `span`, `concrete`) with leading doc capture, `&` unification, union forms, `.cue` JSON eval, and span-exact snapshots.
- [x] `KYU-004.2` Build `crates/kyu-go/extractor/` (latest Go and `cuelang.org/go`) and `kyu-go` source-built `c-archive` (`kyu_extract`, `kyu_vet`, `kyu_free`, macOS links, `DOCS_RS` stubs, no prebuilt fetch).
  Wire `kyu-extract` parity and `CUE` config loading.
  Verify: `go test -race -count=1 ./...`, fuzz seeds, `golangci-lint`, panic, deadline, size cap, `DOCS_RS`, and parity tests pass in CI.
  - 2026-12-29 UTC: Built the Go `c-archive` bridge with `go:verify` green, safe `kyu-go` foreign-function calls, pure and Go parity tests, and `.cue` config loading.

## Phase 5: Pure-Rust emitter, `kyu::codegen`, and `0.0.0` bootstrap (`KYU-005`)

- [x] `KYU-005.1` Implement `kyu-emit` (`quote`, `syn 3`, `prettyplease`, plain `serde` preset) and `kyu::codegen` (`Generator::builder().root(repo_root())...sync(mode)` with zero `../..` paths).
  Verify: generated `.rs.snap` snapshots and `kyu::codegen` drift checks pass full workspace lints in CI.
  - 2026-12-29 UTC: Shipped `kyu-emit` and `kyu::codegen` in [PR #5][pr-5] (`09ed269`) with all workspace lints, feature checks, and snapshot tests green.
- [x] `KYU-005.2` Run local token-authenticated `mise run release:bootstrap` once per implemented crate (`0.0.0`, `trustpub_only = true`, zero empty stubs), then cut `0.0.1-rc.1` through CI `OIDC` trusted publishing.
  Verify: crates.io lists each implemented crate with `trustpub_only = true` and `mise run check:registry` passes.
  - 2026-12-29 UTC: Wired `verctl` `OIDC` release config in [PR #6][pr-6] (`d0fdf6a`) and bootstrapped all 9 crates at `0.0.0` with `trustpub_only = true` (`ver check registry trust` green).
    Merged [PR #8][pr-8] (`bb67a96`) and published `0.0.1-rc.1` via pure `OIDC` in [release run `52505390223`][run-52505390223].

## Phase 6: `bok`, validation, and `schemars` presets (`KYU-006`)

- [x] `KYU-006.1` Add first-class `bok` preset (`EnumStr` with single-source `serde`, `Copy` default, `aliases`, `Builder`, `With`, `Getter`, `Partial`) plus `garde`, `TryFrom` newtype, and `schemars` presets; publish next `0.0.1-rc.*` via `OIDC`.
  Verify: `rstest`, `insta`, and `trybuild` compile-fail tests pass in CI.
  - 2026-12-29 UTC: Merged [PR #7][pr-7] (`c6656dc`) with `bok`, `garde`, `TryFrom` newtype, and `schemars` presets plus `trybuild` suites.
    Published `0.0.1-rc.2` via `OIDC` in [PR #11][pr-11] (`1785598`, [release run `52532277709`][run-52532277709]).

## Phase 7: CLI, `kyu-macros`, `build-rs`, and `*_tool.cue` (`KYU-007`)

- [x] `KYU-007.1` Build `kyu-cli` (`kyu` binary on latest `ctl-core` with `App`, `EnvPrefix`, `skill!`/`describe`, `completion`, Usage `KDL`, `--input`, `Diagnostic`/`Text`, `ANSI`-free JSON, `mimalloc` on `musl`, `ctl-fixture`, `[workspace.metadata.size]`, `generate`, `check`, `vet`, `ir dump`, `schema export`, and `init --codegen`).
  Verify: terminal, JSON, `kyu skill`, `kyu describe`, and `check:size` snapshots pass with zero `ANSI` in JSON mode.
  - 2026-12-29 UTC: Shipped `kyu-cli` in [PR #9][pr-9] (`9dd915c`) with `ctl-core` `App`, `skill!`, `describe`, Usage `KDL`, `ANSI`-free JSON diagnostics, and passing `check:size` budgets.
- [x] `KYU-007.2` Build IDE-ready `kyu-macros` (`cue_include!` on `kyu-pure` only, pure Rust, zero Go, `CompleteWithBraces`, `const _: fn()` probes), opt-in `build-rs`, and `*_tool.cue` recipe.
  Bootstrap `kyu-cli` and `kyu-macros` locally at `0.0.0` once their code lands, then ship next `0.0.1-rc.*` via `OIDC`.
  Verify: `mise run check:features`, `trybuild` macro tests, example tests, and `mise run check:registry` pass.
  - 2026-12-29 UTC: Shipped pure-Rust `kyu-macros`, opt-in `build-rs`, and `generate_tool.cue` in [PR #9][pr-9] (`9dd915c`), then published `0.0.1-rc.2` via `OIDC` in [PR #11][pr-11] ([run `52532277709`][run-52532277709]).

## Phase 8: Round-trip `cue vet`, CLI releases, and `0.0.1` graduation (`KYU-008`)

- [x] `KYU-008.1` Add end-to-end `cue vet` round-trip tests covering valid and invalid payloads across every preset against real Go `CUE`.
  Verify: CI validates every fixture round-trip cleanly.
  - 2026-12-29 UTC: Added [`vet_roundtrip.rs`][vet-roundtrip] in [PR #12][pr-12] (`5c088ef`) exercising live `cue_include!` presets, bad-input parity, `schemars` `$defs`, `garde` parity, and dynamic Go `list` validators.
- [x] `KYU-008.2` Ship signed `packslip` `kyu` CLI GitHub Releases (`linux-x64`, `linux-arm64`, `linux-x64-musl`, `linux-arm64-musl`, `darwin-arm64` bundling `share/skills/kyu/SKILL.md` and `share/usage/kyu.kdl`) and cut `0.0.1` via `verctl` `OIDC`.
  Verify: release workflow ships signed CLI tarballs and verified `0.0.1` crates.io packages.
  - 2026-12-29 UTC: Shipped `v0.0.1-rc.3` in [PR #13][pr-13] ([run `52562258999`][run-52562258999]).
    Promoted [PR #14][pr-14] (`e0ed89f`) to [`v0.0.1`][rel-v001] in [run `52565167478`][run-52565167478] with all five signed `packslip` tarballs and `mise run check:registry` green across all 9 crates.

[tasks]: ../../../../tasks.yaml
[research]: research.md
[verctl-repo]: https://github.com/victor-software-house/verctl
[vet-roundtrip]: ../../../../crates/kyu/tests/it/vet_roundtrip.rs
[pr-1]: https://github.com/victor-software-house/kyu/pull/1
[pr-2]: https://github.com/victor-software-house/kyu/pull/2
[pr-3]: https://github.com/victor-software-house/kyu/pull/3
[pr-5]: https://github.com/victor-software-house/kyu/pull/5
[pr-6]: https://github.com/victor-software-house/kyu/pull/6
[pr-7]: https://github.com/victor-software-house/kyu/pull/7
[pr-8]: https://github.com/victor-software-house/kyu/pull/8
[pr-9]: https://github.com/victor-software-house/kyu/pull/9
[pr-11]: https://github.com/victor-software-house/kyu/pull/11
[pr-12]: https://github.com/victor-software-house/kyu/pull/12
[pr-13]: https://github.com/victor-software-house/kyu/pull/13
[pr-14]: https://github.com/victor-software-house/kyu/pull/14
[rel-v001]: https://github.com/victor-software-house/kyu/releases/tag/v0.0.1
[run-52505390223]: https://github.com/victor-software-house/kyu/actions/runs/52505390223
[run-52532277709]: https://github.com/victor-software-house/kyu/actions/runs/52532277709
[run-52562258999]: https://github.com/victor-software-house/kyu/actions/runs/52562258999
[run-52565167478]: https://github.com/victor-software-house/kyu/actions/runs/52565167478
