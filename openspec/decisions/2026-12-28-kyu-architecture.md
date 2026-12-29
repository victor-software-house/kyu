# `kyu` architecture decisions

Status: **Accepted (locked for `KYU-001` sign-off)**.

- **2026-12-28 Free 3-letter brand and crate family (`kyu`):**
  Other crates own `cue`, `cue-rs`, `cue-core`, `cue-cli`, and `cue-rust` on crates.io.
  Use `kyu` (phonetic `CUE`, 100% free) for crates, the `kyu` CLI, `.config/kyu.*`, and `[*.metadata.kyu]`.
- **2026-12-28 Two in-process frontends behind `Extractor`:**
  Never shell out to a `cue` CLI or sidecar binary.
  Ship `kyu-pure` (pure Rust over private `rscue-parser` and `rscue-core`, ~16 crates, keeps `File.comments`).
  Ship opt-in `kyu-go` (`cuelang.org/go` `c-archive`, 3-function C `ABI`, `#[expect(unsafe_code, reason = "...")]`).
- **2026-12-28 Dynamic `CUE` boundary and horizon evaluator:**
  `kyu-pure` fails with `kyu.pure.unsupported_dynamic` on comprehensions, `OCI` imports, or stdlib calls and points to `kyu-go`.
  Track a full in-house pure-Rust `CUE` evaluator in [`tasks.yaml`][tasks] (`KYU-009` horizon row).
- **2026-12-28 Source-built `kyu-go` (no `serde_derive` prebuilt trap):**
  Never bundle opaque archives or download prebuilts in `build.rs`.
  `kyu-go` builds from checked-in `crates/kyu-go/extractor/` Go source and links macOS `CoreFoundation` and `Security`.
  Under `DOCS_RS`, it compiles stub `ABI` symbols returning a structured error.
  Prebuilt binaries ship only as normal `kyu` CLI GitHub Releases.
- **2026-12-28 First-class `codegen/`, CLI, and pure-Rust proc-macro:**
  Ship `kyu::codegen::Generator` (`root(repo_root())`, no `../..`, `Mode::Write | Check`, `kyu init --codegen`).
  Ship the `kyu` CLI, opt-in `build-rs`, and `*_tool.cue`.
  Ship IDE-ready `kyu-macros` (`cue_include!`) on `kyu-pure` only (error-recovering `proc_macro2::TokenStream`, `CompleteWithBraces`, `const _: fn()` probes, never `macro_rules!`).
- **2026-12-28 Caller-scoped config and `bok`-style order:**
  The CLI reads `.config/kyu.*`, `.kyu.*`, and `kyu.*` (`TOML`, `YAML`, `JSON`, `CUE`) only, never `Cargo.toml`.
  `codegen/` crates use `Generator` or standalone files.
  `Cargo.toml` metadata (`[workspace.metadata.kyu]`, `[package.metadata.kyu]`) applies only to `kyu-macros` and `build-rs`, overriding standalone files like [`bok`][bok-repo].
- **2026-12-28 Virtual workspace, additive features, and `deny.toml`:**
  Place crates in `crates/<pkg>/` with `dep:*` features and keep `kyu-ir` free of default proc-macro deps.
  `deny.toml` bans `syn 1` and `syn 2` by version and confines `ctl-core` to `kyu-cli` through `wrappers` (never wrapping `quote` or `syn 3`).
- **2026-12-28 Pure-Rust emitter and `bok` preset:**
  Emit Rust 2024 via `quote`, `syn 3`, and `prettyplease` (no `syn 2`, no `rustfmt` subprocesses).
  Support `bok::EnumStr` (single-source `serde`, `Copy` `as_str(self)`, `aliases`), `Builder`, `With`, `Getter`, `Partial`, `garde`, `TryFrom` newtypes, and `schemars`.
- **2026-12-28 Full `ctl-core` CLI bundle and `packslip` packaging:**
  Build `kyu-cli` on the latest [`ctl-core`][ctl-core-repo] with `App::<Cli>::new("kyu")` and `EnvPrefix` (`KYU_*`).
  Bundle `skill!`/`topic!`/`doc!` (`kyu skill`, `kyu describe`, zero committed `SKILL.md`), `kyu completion`, Usage `KDL`, `--input`, and `Diagnostic` (`kyu.<domain>.<reason>`, `ANSI`-free JSON).
  Package `share/skills/kyu/SKILL.md` and `share/usage/kyu.kdl` through `.config/ver.toml` and `.config/packslip.toml`, allocate with `mimalloc` on `musl`, test with `ctl-fixture`, and track `[workspace.metadata.size]`.
- **2026-12-28 Latest available dependencies (no fixed pins in guidance):**
  Never hardcode dependency or tool versions in guidance docs because they drift.
  Always pick the latest available dependency and tool versions when updating manifests (`Cargo.toml`, `go.mod`, `mise.toml`, `cue.mod/module.cue`).
- **2026-12-28 Patch-only `0.0.0` -> `0.0.1-rc.*` -> `0.0.1` releases:**
  Wire [`verctl`][verctl-repo] right after `KYU-001`.
  Bootstrap `0.0.0` once per crate locally only after working code lands (`trustpub_only = true`, zero empty stubs).
  Ship `0.0.1-rc.*` via CI `OIDC` trusted publishing across specs, then cut `0.0.1` (never `0.1.0`).
- **2026-12-28 Linux-only Rust builds:**
  Run cargo only through `mise` in CI or short-lived Linux build hosts.
  Never compile Rust on macOS laptops.

[tasks]: ../../tasks.yaml
[bok-repo]: https://github.com/victor-software-house/bok
[ctl-core-repo]: https://github.com/victor-software-house/ctl-core
[verctl-repo]: https://github.com/victor-software-house/verctl
