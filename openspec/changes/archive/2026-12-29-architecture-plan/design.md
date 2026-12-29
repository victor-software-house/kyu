# Design: `kyu` lossless `CUE` to Rust architecture

Queue row: [KYU-001][tasks].
Decisions: [2026-12-28-kyu-architecture.md][decisions].
Ecosystem survey: [research.md][research].
API and usage examples: [docs/api.md][api-doc].

## Context

JSON Schema bridges like `typify` drop `CUE` rules before code emission.
They lose `CUE` packages, `#Def` closed structs, `*default | ...` defaults, bounds, `bytes`, aliases, doc comments, spans, and `@rust(...)` tags.

`kyu` uses a lossless three-stage pipeline.
It never shells out to a `cue` CLI and never fetches opaque prebuilt binaries in `build.rs`.

First, either `kyu-pure` (pure Rust) or opt-in `kyu-go` (source-built Go [`cuelang.org/go/cue`][cue-go]) extracts schemas into a versioned intermediate representation (`IR`).
Next, caller-scoped config and `@rust(...)` tags resolve all naming, type, and preset knobs.
Finally, a Rust 2024 emitter writes lint-clean code via `quote`, `syn 3`, and `prettyplease`.

All design choices are locked in this specification.

## Brand and crates.io layout (`kyu`)

Other projects own `cue`, `cue-rs`, `cue-core`, `cue-cli`, and `cue-rust` on crates.io (see [research.md][research]).
Per `/rust-projects` naming (`workspaces.md` sections 5.1 and 5.3), the workspace uses the free 3-letter prefix `kyu`.
The same `kyu` name covers crates, the CLI binary (`kyu`), config files (`.config/kyu.*`), and Cargo metadata (`[*.metadata.kyu]`):

| Directory | Crate | Role |
|:--|:--|:--|
| `crates/kyu/` | `kyu` | Bare facade, `kyu::codegen` helper, optional `build-rs` |
| `crates/kyu-ir/` | `kyu-ir` | Versioned schema `IR` (no Go, no default proc-macros) |
| `crates/kyu-config/` | `kyu-config` | Multi-format config, caller-scoped discovery, `@rust(...)` |
| `crates/kyu-pure/` | `kyu-pure` | Pure-Rust declarative `CUE` frontend on `rscue-parser` |
| `crates/kyu-go/` | `kyu-go` | Opt-in source-built Go `c-archive` and `cue vet` |
| `crates/kyu-extract/` | `kyu-extract` | Typed `Extractor` trait unifying `kyu-pure` and `kyu-go` |
| `crates/kyu-emit/` | `kyu-emit` | `quote`, `syn 3`, `prettyplease` Rust 2024 emitter |
| `crates/kyu-macros/` | `kyu-macros` | IDE-ready `cue_include!` proc-macro on `kyu-pure` |
| `crates/kyu-cli/` | `kyu-cli` | `kyu` binary on [`ctl-core`][ctl-core-repo] errors |
| `codegen/` | `kyu-codegen` | Excluded pure-Rust internal codegen (`publish = false`) |

`kyu` publishes zero empty namesquatting stubs.
Each crate bootstraps at `0.0.0` only after working code lands in that crate.

## Two in-process frontends (zero shelling out)

Both backends implement `Extractor` inside `kyu-extract` and produce matching `ir_version: 1` `Schema` records.
Neither backend shells out to an external `cue` CLI or sidecar binary.

### 1. `kyu-pure`: pure-Rust declarative frontend

- Wraps [`rscue-parser`][rscue-repo] and `rscue-core` privately inside `crates/kyu-pure/`.
  That adds ~16 small crates with zero `syn 2`, zero `HTTP`, zero `TLS`, and zero C code, while `kyu-pure` itself uses zero `unsafe`.
- Never pulls `rscue-evaluator` or `rscue-loader`.
  Those pull 210 crates (including `aws-lc-sys`, `ureq`, and `syn 2`) and drop doc comments.
- Walks the parsed `AST` directly and attaches doc comments from `File.comments` by byte span.
- Supports `#Def` closed and open structs (`...`), `&` unification, `*default | T` defaults, disjunctions, numeric/string/regex bounds, local imports, spans, and `@rust(...)` tags.
- Fails with `kyu.pure.unsupported_dynamic` on comprehensions, `OCI` downloads, stdlib calls, or cyclic unification.
  The error gives the exact span and points callers to `kyu-go`.
- `rscue-parser` types stay private to `kyu-pure`.
  A full in-house Rust evaluator (`KYU-009` in [`tasks.yaml`][tasks]) can replace it later with zero breaking changes.

### 2. `kyu-go`: opt-in source-built Go `c-archive`

- Lives in `crates/kyu-go/extractor/` (~300 to 500 lines of Go) so `cargo package` ships it in the `kyu-go` crate tarball.
  It imports only stable [`cuelang.org/go`][cue-go] packages: `cue`, `cue/cuecontext`, `cue/load`, and `cue/errors`.
  Updating `CUE` comes down to bumping `cuelang.org/go` in `go.mod`.
- Exposes a frozen 3-function C `ABI` via `go build -buildmode=c-archive`:
  - `kyu_extract(req_ptr, req_len, out_ptr, out_len) -> status`
  - `kyu_vet(req_ptr, req_len, out_ptr, out_len) -> status`
  - `kyu_free(ptr, len)`
  Calls exchange versioned JSON (`ir_version: 1`).
  Go panics recover and return structured JSON error spans.
- **No `serde_derive` prebuilt trap:** `kyu-go` never bundles opaque `.a` blobs or downloads prebuilt archives in `build.rs`.
  When a caller enables `go`, `kyu-go/build.rs` builds transparently from checked-in Go source in `crates/kyu-go/extractor/`.
- **macOS and `docs.rs` builds:** On macOS, `build.rs` links `CoreFoundation` and `Security` frameworks.
  Under `DOCS_RS`, `build.rs` skips Go builds and compiles stub `ABI` symbols returning a structured error so `--all-features` docs link cleanly.
- **Isolated `unsafe`:** `kyu-go` contains all foreign function interface (`FFI`) calls behind safe Rust APIs.
  Each `unsafe` item uses `#[expect(unsafe_code, reason = "...")]`, `// SAFETY:` notes, and `# Safety` docs.
  On macOS with `tokio`, Go owns `SIGTERM` and `SIGINT` (`SA_ONSTACK` signal caveat).
- **Bounded requests:** Each call sets a deadline (`kyu.extract.timeout`) and `max_response_bytes` (`kyu.extract.response_too_large`).
  Untrusted schemas run in a separate process because stuck Go work cannot be force-killed in-process.
- Prebuilt binaries ship only as normal CI-built `kyu` CLI GitHub Releases (`linux-x64`, `linux-arm64`, `linux-x64-musl`, `linux-arm64-musl`, `darwin-arm64`) for `mise`.

## Invocation surfaces

All surfaces share `kyu-ir`, `kyu-config`, `kyu-extract`, and `kyu-emit`:

1. **Excluded `codegen/` crate (`kyu::codegen`, first-class for Rust repos):**
   Mirrors our `bok`, `kiban`, and `ctl-core` setup (`exclude = ["codegen"]`, `publish = false`, `CARGO_TARGET_DIR = "codegen/target"`, `mise run codegen:check`).
   It resolves paths from `repo_root()` with zero `../..` walks and runs as a pure-Rust library call (zero CLI exec):

   ```rust
   let mode = kyu::codegen::Mode::from_args(std::env::args_os().skip(1))?;
   kyu::codegen::Generator::builder()
       .root(repo_root())
       .schema("schemas/config.cue")
       .out_dir("crates/my-crate/src/generated")
       .preset(kyu::Preset::Bok)
       .sync(mode)
   ```

   Published crates get checked-in `.rs` modules, native IDE support, and zero codegen or Go deps.

2. **Standalone CLI (`kyu` binary on [`ctl-core`][ctl-core-repo]):**
   Ships `generate`, `check`, `vet`, `ir dump`, `schema export`, and `init --codegen`, plus built-in `kyu skill`, `kyu describe`, and `kyu completion`.
   Uses `App::<Cli>::new("kyu")` with `#[command(env_prefix = "KYU")]`, `--input`, and `pretty`/`tsv`/`csv`/`markdown`/`json` output.
   Includes both `pure` and `go` backends and ships signed `packslip` release tarballs (`share/skills/kyu/SKILL.md` and `share/usage/kyu.kdl`).

3. **IDE-ready proc-macro (`kyu-macros`, `cue_include!`):**
   Expands declarative `.cue` schemas inline inside `rustc`, `rust-analyzer`, and RustRover.
   It uses `kyu-pure` only (zero Go and zero `FFI`, with zero `build.rs` in `kyu-macros`).
   It parses with error recovery over `proc_macro2::TokenStream`, keeps exact spans, and emits `CompleteWithBraces` and `const _: fn()` probes.
   It never uses recursive `macro_rules!`.

4. **Opt-in `build-rs` helper and `*_tool.cue` recipe:**
   Supports `OUT_DIR` builds and `cue cmd` (`*_tool.cue` via `tool/exec`).
   Upstream `cue` has no `git-*` external plugin dispatch.

## Workspace layout and `/rust-projects` compliance

```text
kyu/
├── Cargo.toml                   # virtual workspace, resolver = "3", [workspace.lints]
├── codegen/                     # excluded build-only crate (quote + syn 3 + prettyplease)
│   └── schema/*.toml            # grammar, defaults, preset tables
├── crates/
│   ├── kyu/                     # bare facade, kyu::codegen, optional build-rs
│   ├── kyu-ir/                  # lossless schema IR (no default proc-macro deps)
│   ├── kyu-config/              # caller-scoped discovery, multi-format, @rust(...)
│   ├── kyu-pure/                # pure-Rust declarative frontend (no FFI)
│   ├── kyu-go/                  # opt-in source-built Go c-archive + vet
│   │   └── extractor/           # packaged Go module (latest Go and cuelang.org/go)
│   │       ├── bridge.go        # //export kyu_extract, kyu_vet, kyu_free
│   │       └── internal/        # loader, walker, ir, attrs, errors
│   ├── kyu-extract/             # Extractor trait unifying pure + go
│   ├── kyu-emit/                # Rust 2024 emitter + serde/bok/garde/schemars
│   ├── kyu-macros/              # IDE-ready cue_include! on kyu-pure only
│   └── kyu-cli/                 # bin `kyu`, ctl-core diagnostics
├── cue.mod/module.cue           # pinned CUE module (latest release)
├── schemas/                     # CUE config and IR schemas
├── generated/schemas/           # Draft 2020-12 JSON Schemas (never hand-edited)
└── openspec/                    # decisions, specs, changes
```

- **`syn 3` allowed; `syn 1` and `syn 2` banned.**
  Update `deny.toml`, `feature_sets`, and `generated_paths` through `copier update --data` (never hand-editing `.copier-answers.yml`).
  `deny.toml` enforces `multiple-versions = "deny"`, bans `syn 1` and `syn 2` by version, confines `ctl-core` to `kyu-cli` and `rscue-parser` to `kyu-pure` via `wrappers`, and never wraps `quote` or `syn 3`.
- **Internal codegen (`codegen/`):** mirrors root `[lints]` and `[profile.dev]`.
  It formats with `quote!`, `syn::parse_file`, and `prettyplease::unparse` (`#[rustfmt::skip]` on `@generated` files) and wires `mise run codegen:check`.
- **Prose names (`code-rules.md` section 3.5):** no `Kind`, `Type`, `Info`, `Data`, `Item`, `Value`, `Helper`, or `Util` identifiers.
- **docs.rs (`docs-rs.md`):** crate-root `//!` docs, `[package.metadata.docs.rs]` with `all-features = true` and `rustdoc-args = ["--cap-lints", "warn"]`, `#![cfg_attr(docsrs, feature(doc_cfg))]`, and `document-features`.

## Versioned schema `IR` (`ir_version: 1`)

`kyu-ir` defines a canonical, graph-indexed `IR` with stable `SchemaId` keys.
It has zero Go deps and zero proc-macro deps under default features (`serde`, `schema`, and `bok` opt into derives):

- `Schema`: `ir_version`, `cue_version`, `module_path`, `packages`, `definitions` (`BTreeMap<SchemaId, Definition>`), `roots`, and `diagnostics`.
- `Definition`: `id`, canonical `CUE` path, Rust stem, doc comments, `SourceSpan`, `Attributes`, deprecation state, `aliases`, and `Shape`.
- `Shape` variants:
  - `Primitive` (`Bool`, `Null`, `String`, `Bytes`, `Int`, `Uint`, `Float`, `Number`) with `NumericBounds` or `StringRules`, plus `Literal`.
  - `Struct` (`Closed`, `Open`, `ClosedWithPattern`, fields, `pattern_rules`, embeddings), `List` / `Tuple` (`min_items`, `max_items`, `unique_items`), and `Map`.
  - `Disjunction` (`StringEnum`, `LiteralEnum`, `TaggedStruct`, `Nullable`, `Untagged`, `Mixed`, plus `default_variant` or `default_literal`) and `Alias` / `Newtype`.
- `Field`: JSON and `CUE` name, `schema_id`, `optional` (`?`), `required` (`!`), `nullable` (`null | T` distinct from `optional`), `default_literal`, doc comments, `SourceSpan`, and `@rust(...)` tags.
- `Rule`: numeric bounds, string length and regex rules, list and struct bounds, and raw expression text.
- `SourceSpan`: file path, 1-based line and column, and `UTF-8` byte range.

Cycles break through `recursive = "box" | "arc" | "error"`.

## Pure-Rust emitter and `bok` preset

`kyu-emit` builds syntax trees with `quote!` and `syn 3`, then formats in-process with `prettyplease::unparse`.
It uses zero `syn 2`, zero `rustfmt` subprocesses, and emits byte-stable code without timestamps.
Generated Rust 2024 satisfies `missing_docs`, `missing_debug_implementations`, `unreachable_pub`, `clippy::pedantic`, `#[must_use]`, zero `bool` params by default, zero `as` casts, and zero `unwrap`/`expect`/`panic!`.

Composable presets:

1. **`serde` (default on):** `Serialize`/`Deserialize`, `deny_unknown_fields` on closed `#Def` structs, flattened `BTreeMap<String, JsonValue>` on open structs (`...`), `#[serde(default)]` functions from `*default | ...`, `skip_serializing_if` on optional fields, `#[serde(deserialize_with = "Option::deserialize")]` on required-nullable (`null | T`) fields, and tagged/adjacent/untagged enums.

2. **`bok` (first-class opt-in):**
   - Pure string unions emit `#[derive(bok::EnumStr)]` with single-source `#[bok(serde)]`, default `Copy` `as_str(self)` (`no_copy` opt-out), `aliases(...)`, `trim`, `case_insensitive`, `Display`, `FromStr`, and `ParseEnumError`.
   - Structs emit `#[derive(bok::Builder)]`, `With`, `Getter`, and `Partial` with scoped `#[bok(builder(...))]` and `#[bok(getter(...))]` tags, `#[bok(iter)]` on open maps and sequences, `#[bok(required)]` on required-nullable `Option<T>`, and zero-arg `bool` toggles.
   - Composites whose fields all have defaults get `#[bok(nested, partial(nested))]`.
     Composites with any required field derive `bok::Builder` without `Default` and use a direct setter (`#[bok(partial(nested))]` only) so required child fields stay enforced at compile time.
   - Structs with 4 or more bare `#[bok(default)]` fields hoist to `#[bok(on(_, default))]` only when every builder field is already a bare default.
     Structs with any required field keep per-field `#[bok(default)]` attributes, and optional `[workspace.metadata.bok]` defaults keep generated modules terse.

3. **Validation (opt-in):** latest `garde` derives or zero-dep `TryFrom` newtypes with generated `Display` and `std::error::Error` impls (`validation = "garde" | "newtype" | "none"`).

4. **JSON Schema (opt-in):** latest `schemars` derives.

Unsupported rules follow `unsupported_rule = "warn" | "error" | "comment"`.

## Caller-scoped config discovery and `@rust(...)`

Config homes split cleanly by caller:

1. **Standalone CLI (`kyu`):** reads standalone files only (`.config/kyu.*`, `.kyu.*`, `kyu.*` in `TOML`, `YAML`, `JSON`, or `CUE`, or `--config <path>`).
   It never reads `Cargo.toml`.

2. **Excluded `codegen/` crate (`kyu::codegen`):** uses typed builder calls on `Generator` or loads a standalone file from `repo_root()`.

3. **In-code helpers (`kyu-macros`, `build-rs`):** mirrors [`bok`][bok-repo] Cargo workspace discovery (`[workspace.metadata.kyu]`, `[package.metadata.kyu]`, optional `config = "<rel>"`, `(len, modified)` cache, `include_bytes!` rebuild hooks).
   Standalone files act as the base; inline `[*.metadata.kyu]` overrides them.

Two sibling files at the same level fail with `kyu.config.ambiguous_file` unless `--config` or `config = "..."` picks one.
`TOML`, `YAML`, and `JSON` load in `KYU-003`; `CUE` config loading lands in `KYU-004`.
All formats validate against `schemas/config.cue` and Draft 2020-12 `generated/schemas/kyu.schema.json`.

Locked precedence (broadest to narrowest):

- **CLI:** built-in defaults (`codegen/schema/defaults.toml`) < standalone file < `KYU_*` env vars < CLI flags < package `@rust(...)` < definition `@rust(...)` < field/variant `@rust(...)`.
- **In-code helpers:** built-in defaults < workspace file < `[workspace.metadata.kyu]` < package file < `[package.metadata.kyu]` < `KYU_*` env vars < macro/builder overrides < package `@rust(...)` < definition `@rust(...)` < field/variant `@rust(...)`.

Representative knobs: `preset`, `layout`, `vis`, `closed_structs`, `open_structs`, `int_default`, `string_type`, `bytes_type`, `list_type`, `bool_mode`, `recursive`, `non_exhaustive`, `nullable_optional`, `validation`, `emit_docs`, `emit_defaults`, `extra_derives`, `header`, and `backend`.
`@rust(...)` keys use the same names per scope and fail with spans and typo hints on bad keys or conflicts.

## CLI chassis and diagnostics (`ctl-core`)

`kyu-cli` builds on the latest [`ctl-core`][ctl-core-repo] (`completion`, `describe`, `diagnostics`, `input`, `input-document`, `skill`, `usage`).
Core crates (`kyu-ir`, `kyu-config`, `kyu-pure`, `kyu-emit`) never depend on `ctl-core`.

- **App and env binding:** `App::<Cli>::new("kyu")` with `#[command(env_prefix = "KYU")]` binds every long flag to `KYU_<LONG>`, supports `--input FILE` (`--input-format`), and renders `pretty`, `tsv`, `csv`, `markdown`, or `ANSI`-free `json`.
- **Bundled skill and metadata:** `crates/kyu-cli/src/skill.rs` defines `SkillDoc` with `skill!`, `topic!`, `doc!`, and `text!` plus `CommandMeta` hints (`read_only`, `idempotent`, `open_world`) for `kyu skill` and `kyu describe`.
  No static `skills/kyu/SKILL.md` is committed to git.
- **`packslip` packaging:** `.config/ver.toml` defines `[[assets.generated]]` entries with `path = "share/skills/kyu/SKILL.md"` (`run = ["{binary}", "skill", "--stub"]`) and `path = "share/usage/{bin}.kdl"` (`run = ["{binary}", "--usage-spec"]`), both referenced by `.config/packslip.toml`.
- **Static `musl` allocator:** `crates/kyu-cli` configures `mimalloc` under `[target.'cfg(target_env = "musl")'.dependencies]` with `#[global_allocator]` so static Linux binaries avoid `mallocng` lock contention.
- **Diagnostics and sizing:** Static error catalogs use `bok::Defaults` (`src/assets/errors.toml`) with `kyu.<domain>.<reason>` codes rendered by `Diagnostic` (`annotate-snippets`).
  `Cargo.toml` records `[workspace.metadata.size]` binary-size budgets checked by `check:size`, and integration tests use `ctl-fixture` in one `tests/it/main.rs` binary (`autotests = false`).

## Modular additive Cargo features

| Crate | Default | Optional additive features |
|:--|:--|:--|
| `kyu-ir` | `std` | `alloc`, `serde`, `schema`, `bok` |
| `kyu-config` | `std`, `toml` | `yaml`, `json`, `cue`, `cargo-metadata`, `serde`, `schema`, `bok` |
| `kyu-pure` | `std` | none |
| `kyu-go` | `std` | `vet` |
| `kyu-extract` | `pure` | `go`, `vet` |
| `kyu-emit` | `serde` | `bok`, `garde`, `schemars`, `newtype-validation`, `diff` |
| `kyu-macros` | `pure` | `bok`, `garde`, `newtype-validation`, `schemars` |
| `kyu-cli` | `pure`, `go`, `bok`, `garde`, `newtype-validation`, `schemars`, `vet`, `diagnostics` | `cue-config`, `yaml-config`, `json-config` |
| `kyu` | `ir`, `config`, `pure`, `emit`, `codegen` | `go`, `vet`, `bok`, `garde`, `newtype-validation`, `schemars`, `build-rs`, `macros`, `diagnostics` |

With pure-Rust defaults, `kyu` and `kyu-macros` need zero Go toolchain.
First-party crates in that graph add zero `unsafe` and zero `build.rs` scripts unless a consumer turns on `go`.

## Verification and release lifecycle

- **Parity and `cue vet`:** compare `kyu-pure` against `kyu-go` on declarative fixtures, and validate Rust JSON against real Go `CUE` via `kyu-go`.
- **Snapshots and compile-fail:** `#[rstest]` + `insta` (`require_full_match: true`, `test.unreferenced: reject`) plus `trybuild` tests for `bok::Builder` typestate errors and strict lints.
- **Go checks:** `go test -race -count=1 ./...`, fuzzing on attr and `IR` encoders, `golangci-lint v2`, and `go mod tidy -diff`.
- **Schema and codegen checks:** `mise run check:schemas` and `mise run codegen:check`.
- **Linux-only Rust builds:** zero Rust compilation on macOS laptops; run cargo in GitHub Actions CI or short-lived Linux build hosts.
- **Release train (`verctl`, zero namesquatting):** wire `.config/ver.toml` and `OIDC` `release.yml` in `KYU-002`.
  Run local token-authenticated `mise run release:bootstrap` once per crate (skipping published crates) only after working code lands (`trustpub_only = true`).
  Next, run the `0.0.1-rc.*` pre-release train via CI `OIDC` trusted publishing across multiple OpenSpec changes, then cut `0.0.1` (never `0.1.0`).

[tasks]: ../../../../tasks.yaml
[decisions]: ../../../decisions/2026-12-28-kyu-architecture.md
[research]: research.md
[api-doc]: ../../../../docs/api.md
[cue-go]: https://pkg.go.dev/cuelang.org/go/cue
[bok-repo]: https://github.com/victor-software-house/bok
[ctl-core-repo]: https://github.com/victor-software-house/ctl-core
[rscue-repo]: https://github.com/cuenv/cuenv/tree/7b2bc5b15df3c40c0e1b48150b1f674d9e196ea7/crates/rscue/parser
