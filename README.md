# `kyu`

`kyu` builds Rust 2024 code from `CUE` schemas without lossy JSON Schema bridges.
It lowers schemas into a versioned intermediate representation (`IR`).
It offers a fast pure-Rust frontend (`kyu-pure`) and an opt-in Go [`cuelang.org/go/cue`][cue-go] v0.18.1 frontend (`kyu-go`).
The emitter writes clean Rust 2024 with `quote`, `syn 3`, `prettyplease`, and [`bok`][bok-repo] `0.0.5` presets.

## Architecture

```mermaid
flowchart LR
  Cue["CUE schemas and modules"] --> Pure["kyu-pure (zero-FFI pure Rust)"]
  Cue --> Go["kyu-go (opt-in Go v0.18.1 c-archive)"]
  Pure --> Ir["kyu-ir (Schema v1)"]
  Go --> Ir
  Cfg["Config files / Cargo metadata / @rust(...)"] --> Emit["kyu-emit (quote + syn 3 + prettyplease)"]
  Ir --> Emit
  Emit --> Out["Rust 2024 (serde, bok 0.0.5, garde, schemars)"]
  Out --> Vet["Round-trip cue vet"]
```

## Workspace crates

| Path | Crate | Role |
|:--|:--|:--|
| `crates/kyu/` | `kyu` | Bare facade, `kyu::codegen` helper, optional `build-rs` |
| `crates/kyu-ir/` | `kyu-ir` | Lossless versioned schema `IR` (`ir_version: 1`) |
| `crates/kyu-config/` | `kyu-config` | Multi-format config, caller-scoped discovery, `@rust(...)` |
| `crates/kyu-pure/` | `kyu-pure` | Pure-Rust declarative `CUE` schema frontend |
| `crates/kyu-go/` | `kyu-go` | Opt-in Go v0.18.1 `c-archive` frontend and `cue vet` |
| `crates/kyu-extract/` | `kyu-extract` | Typed `Extractor` trait unifying `kyu-pure` and `kyu-go` |
| `crates/kyu-emit/` | `kyu-emit` | Pure-Rust Rust 2024 emitter and presets |
| `crates/kyu-macros/` | `kyu-macros` | IDE-friendly `cue_include!` proc-macro on `kyu-pure` |
| `crates/kyu-cli/` | `kyu-cli` | `kyu` CLI with [`ctl-core`][ctl-core-repo] errors |

## Workflows

- **Excluded `codegen/` crate (`kyu::codegen`):** Generate checked-in `.rs` modules from `schemas/` with `Generator::builder().root(repo_root())...sync(mode)` and drift checks in CI.
  Published consumer crates take zero codegen or Go dependencies.
- **Standalone CLI (`kyu`):** Run `kyu generate`, `kyu check`, `kyu vet`, and `kyu init --codegen` from `.config/kyu.{toml,cue,yaml,json}`, `.kyu.*`, or `kyu.*`.
- **Inline proc-macro (`kyu::cue_include!`):** Expand declarative `.cue` schemas inline using pure Rust, IDE autocomplete, hover docs, and `[package.metadata.kyu]` defaults.

## Highlights

- Preserves closed versus open structs, `#Def` definitions, `*default | ...` defaults, numeric and regex rules, `bytes`, doc comments, source spans, and `@rust(...)` attributes.
- Emits deterministic, documented, lint-clean Rust 2024 via `quote`, `syn 3`, and `prettyplease`.
- First-class `bok 0.0.5` preset (`EnumStr` with single-source `serde`, `Copy` `as_str(self)`, `aliases(...)`, `Builder`, `With`, `Getter`, `Partial`) alongside `serde`, `garde`, `TryFrom` newtypes, and `schemars`.
- Validates `kyu` config with `CUE` and exports Draft 2020-12 JSON Schemas for editor autocomplete.

## License

MIT.
See [LICENSE](LICENSE).

[cue-go]: https://pkg.go.dev/cuelang.org/go/cue
[bok-repo]: https://github.com/victor-software-house/bok
[ctl-core-repo]: https://github.com/victor-software-house/ctl-core
