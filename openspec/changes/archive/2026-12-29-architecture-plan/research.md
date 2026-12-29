# Research: Existing `CUE` crates, `libcue`, and codegen patterns

Queue row: [KYU-001][tasks].
Survey date: 2026-12-28.

## Existing crates and `libcue` survey

Every existing `CUE`-related repository and crates.io family was inspected at a pinned commit before locking the `kyu` architecture.

### 1. `lipnitsk/libcue` and `cue` (`mistydemeo/libcue.rs`)

- **Source:** [`lipnitsk/libcue`][lipnitsk-libcue] and [`mistydemeo/libcue.rs`][libcue-rs] (`cue 3.0.1`, 16.5k downloads; `cue-sys 2.0.1`, 7.5k downloads; `GPL-2.0-or-later`).
- **Role:** 2009 C library and Rust bindings for CD audio `.cue` cue sheets (tracks, indices, pregaps).
- **Verdict:** Unrelated to CUElang; explains why the bare `cue` name is taken on crates.io.

### 2. Official `cue-lang/libcue`

- **Source:** [`cue-lang/libcue`][cue-libcue] ([`go.mod`][cue-libcue-gomod], [`cue.h`][cue-libcue-h]).
- **Role:** Experimental C `ABI` wrapper over Go `cuelang.org/go` (`-buildmode=c-archive` or `c-shared`).
- **Rejected because:**
  - The README warns of constant churn and breakage.
  - `go.mod` sits at `cuelang.org/go v0.15.3` (three minor versions behind `v0.18.1`, last commit 2025-12-30).
  - `cue.h` exposes only ~20 runtime handle functions (`cue_newctx`, `cue_compile_string`, `cue_compile_bytes`, `cue_unify`, `cue_lookup_string`, primitive codecs, `cue_dec_json`, `cue_validate`, `cue_default`, `cue_attrs`).
  - It lacks `cue/load` package and module loading, struct field iteration, `Doc()` doc comments, `Expr()` bound and disjunction decomposition, and `Pos()` source spans.

### 3. `Mr-Leshiy/cue-rs` (`cue-rs 0.2.0`)

- **Source:** [`Mr-Leshiy/cue-rs`][mr-leshiy] ([`build.rs`][mr-leshiy-build], [`src/value.rs`][mr-leshiy-value]; 1.1k downloads, `MIT OR Apache-2.0`).
- **Role:** Thin Rust bindings over `cue-lang/libcue` exposing `Ctx` and `Value`.
- **Rejected because:** Inherits every `cue-lang/libcue` schema-inspection gap and cannot extract definitions, bounds, disjunctions, docs, or spans.
- **Lesson kept:** The [`build.rs`][mr-leshiy-build] script confirmed that linking a Go `c-archive` on macOS requires `CoreFoundation` and `Security` frameworks, and that `DOCS_RS` builds must bypass `go build`.

### 4. `zendev-lab/cue` (`cue-core`, `cue-cli 0.2.1`)

- **Source:** [`zendev-lab/cue`][zendev-cue] (`MIT`, 10 workspace crates).
- **Role:** Persistent local process execution kernel (`cued`, TUI, SQLite store).
- **Verdict:** Unrelated to CUElang; explains why `cue-core` and `cue-cli` are taken on crates.io.

### 5. `tyrchen/cue-rust` (`cue-rust 0.2.0`)

- **Source:** [`tyrchen/cue-rust`][tyrchen-cue] ([`Cargo.toml`][tyrchen-cargo], [`crates/sdk/src/lib.rs`][tyrchen-sdk]; 1.4k downloads, `MIT`).
- **Role:** Clean-room Rust `CUE` scanner, parser, `ADT` evaluator, local loader, and CLI (`eval`, `export`, `vet`).
- **Rejected because:**
  - Lacks `OCI` registry and module proxy support, `Subsume`, `FillPath`, and full stdlib parity.
  - Pulls `miette 7.6.0` and `typed-builder 0.23.2`, both on `syn 2` (failing our `deny.toml` `multiple-versions = "deny"` check against `syn 3`).
  - Targets concrete JSON export rather than lossless schema codegen.

### 6. `cuenv/cuenv` (`cuengine 0.40.6` and `cuenv-codegen`)

- **Source:** [`cuenv/cuenv`][cuenv-repo] ([`crates/codegen/src/lib.rs`][cuenv-codegen]; `cuengine` 29.4k downloads).
- **Role:** `cuengine` was `cuenv`'s original Go `c-archive` bridge over `cuelang.org/go`; `cuenv-codegen` syncs managed project files from a manifest.
- **Verdict:** `cuenv-codegen` is file syncing, not schema-to-Rust codegen.
  `cuengine` proved Go `c-archive` viability at scale.
  `cuenv`'s later move to `rscue` showed why Go `c-archive` should stay opt-in rather than mandatory for pure-Rust consumers and proc-macros.

### 7. `rscue` (`rscue-* 0.18.0`, inside `cuenv/cuenv` and `rawkode/rscue`)

- **Source:** [`cuenv/cuenv/crates/rscue`][rscue-dir] and mirror [`rawkode/rscue`][rawkode-rscue] (`MIT OR Apache-2.0`, published 2026-12-11, 5 to 178 downloads per crate).
- **Split verdict (verified directly from `Cargo.toml` and `Cargo.lock`):**
  - **`rscue-evaluator` + `rscue-loader` + `rscue-hir` rejected today:**
    1. `rscue-evaluator` pulls **210 crates** because it hard-depends on `rscue-loader`, which unconditionally pulls `ureq`, `rustls`, `aws-lc-sys` (C/CMake), `zip`, `rayon`, and `syn 2` crates (`zerocopy-derive`, `zeroize_derive`, `phf_macros`).
    2. `rscue-hir` ([`hir.rs`][rscue-hir]) and `rscue-evaluator` ([`graph.rs`][rscue-graph]) keep `Attr` and `Span` but drop doc comments completely.
    3. Passes 299 of 303 upstream `CUE` evaluation tests and lacks `encoding/{toml,jsonschema,openapi,protobuf}`.
  - **`rscue-parser` + `rscue-core` adopted privately inside `kyu-pure`:**
    1. All 303 upstream `CUE` test files parse cleanly (the 4 failures live in `rscue-evaluator`).
    2. Direct deps (`bigdecimal`, `indexmap`, `memchr`, `num-bigint`, `num-traits`, `rustc-hash`, `smallvec`, `thiserror`) resolve to **~16 small pure-Rust crates** in a clean `syn 3` workspace with zero `syn 2`, zero `HTTP`, zero `TLS`, and zero C code.
    3. [`rscue-parser/src/ast.rs`][rscue-ast] exposes every declarative schema node plus `File.comments: IdxRange<CommentId>` with byte spans, so `kyu-pure` attaches doc comments accurately.
    4. Upstream maintenance is active (last parser commit 2026-12-16).
       It stays private inside `kyu-pure`, so a full in-house Rust evaluator (`KYU-009`) can replace it later with zero API break.

## Go archive size, Wasm, and avoiding prebuilt `build.rs` downloads

- The official `cue` v0.18.1 Go binary weighs 23 MB on disk.
- Even a minimal Go extractor over `cuelang.org/go/cue` + `cue/load` pulls the Go runtime, `internal/core/adt`, `mod/modload`, `net/http`, `crypto/tls`, `math/big`, `regexp`, and `reflect` (~10 to 18 MB for both `c-archive` and `GOOS=wasip1` `Wasm`; `TinyGo` cannot compile `cuelang.org/go`).
- Downloading prebuilt `.a` or `.wasm` blobs inside `build.rs` or bundling opaque binaries inside `crates.io` tarballs repeats the `serde_derive` supply-chain trap and breaks offline builds.
- Therefore, `kyu-go` stays opt-in and compiles strictly from checked-in Go source (`crates/kyu-go/extractor/`), while prebuilt binaries ship only as normal CI-built `kyu` CLI GitHub Releases.

## `cue` CLI v0.18.1 limits and `codegen/` layout

- `cue v0.18.1` (`cue help`, `cue help cmd`, `cue help exp`) has no `git-*` external plugin dispatch; only `cue cmd` (`*_tool.cue`), `cue exp` (no Rust target), and paused `Wasm` `@extern` plugins.
- Sibling workspaces ([`bok`][bok-codegen], [`kiban`][kiban-codegen], and [`ctl-core`][ctl-core-codegen]) standardize on an excluded root `codegen/` crate (`exclude = ["codegen"]`, `publish = false`, `CARGO_TARGET_DIR = "codegen/target"`, `repo_root()` with zero `../..` paths, and `mise run codegen:check`).
  `kyu::codegen` makes this pattern first-class.

## Crates.io name availability (checked 2026-12-28)

`cue`, `cue-rs`, `cue-core`, `cue-cli`, `cue-rust`, `cuet`, and `kue` returned HTTP 200 on crates.io.
`kyu` and all subcrates (`kyu-ir`, `kyu-config`, `kyu-pure`, `kyu-go`, `kyu-extract`, `kyu-emit`, `kyu-macros`, `kyu-cli`) returned HTTP 404.

[tasks]: ../../../../tasks.yaml
[lipnitsk-libcue]: https://github.com/lipnitsk/libcue/tree/f08d4ecfbe3c18f1478cae9f74e946731a963de6
[libcue-rs]: https://github.com/mistydemeo/libcue.rs/tree/772c223fbaece4b7a35cae966189ba06bd22a21b
[cue-libcue]: https://github.com/cue-lang/libcue/tree/96d0572450429fa28d7a2345c04a8c47c85b47e4
[cue-libcue-gomod]: https://github.com/cue-lang/libcue/blob/96d0572450429fa28d7a2345c04a8c47c85b47e4/go.mod
[cue-libcue-h]: https://github.com/cue-lang/libcue/blob/96d0572450429fa28d7a2345c04a8c47c85b47e4/cue.h
[mr-leshiy]: https://github.com/Mr-Leshiy/cue-rs/tree/ff77c9803acbdb3370d8e25f1c4bcb695392e425
[mr-leshiy-build]: https://github.com/Mr-Leshiy/cue-rs/blob/ff77c9803acbdb3370d8e25f1c4bcb695392e425/build.rs
[mr-leshiy-value]: https://github.com/Mr-Leshiy/cue-rs/blob/ff77c9803acbdb3370d8e25f1c4bcb695392e425/src/value.rs
[zendev-cue]: https://github.com/zendev-lab/cue/tree/a0f52d151cdb7487ba691a7419c9a6530f57447a
[tyrchen-cue]: https://github.com/tyrchen/cue-rust/tree/1d43fab2807c128024d5b1c950d8ed24c20d4bf9
[tyrchen-cargo]: https://github.com/tyrchen/cue-rust/blob/1d43fab2807c128024d5b1c950d8ed24c20d4bf9/Cargo.toml
[tyrchen-sdk]: https://github.com/tyrchen/cue-rust/blob/1d43fab2807c128024d5b1c950d8ed24c20d4bf9/crates/sdk/src/lib.rs
[cuenv-repo]: https://github.com/cuenv/cuenv/tree/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7
[cuenv-codegen]: https://github.com/cuenv/cuenv/blob/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7/crates/codegen/src/lib.rs
[rscue-dir]: https://github.com/cuenv/cuenv/tree/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7/crates/rscue
[rawkode-rscue]: https://github.com/rawkode/rscue/tree/fa1cf61f50ca816fad6a5f4ce39aab1af0267997
[rscue-hir]: https://github.com/cuenv/cuenv/blob/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7/crates/rscue/hir/src/hir.rs
[rscue-graph]: https://github.com/cuenv/cuenv/blob/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7/crates/rscue/evaluator/src/graph.rs
[rscue-ast]: https://github.com/cuenv/cuenv/blob/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7/crates/rscue/parser/src/ast.rs
[bok-codegen]: https://github.com/victor-software-house/bok/blob/v0.0.5/codegen/src/main.rs
[kiban-codegen]: https://github.com/victor-software-house/kiban/blob/02f504c6bfa1ae549fdb8522e6f09fa44fbe84af/codegen/src/main.rs
[ctl-core-codegen]: https://github.com/victor-software-house/ctl-core/blob/v0.9.0-rc.24/codegen/src/main.rs
