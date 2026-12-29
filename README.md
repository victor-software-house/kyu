# kyu

Lossless `CUE` to Rust code generation.
`kyu` comes from キュー, the Japanese phonetic spelling of `CUE`.

`kyu` turns `CUE` schemas straight into Rust structs, enums, defaults, and validators without going through JSON Schema.
It keeps closed versus open structs, `#Def` types, `*default | ...` defaults, disjunctions, bounds, regex rules, doc comments, and `@rust(...)` attributes.

## Workflows

- **Excluded `codegen/` crate (`kyu::codegen`):** Generate checked-in `.rs` modules from `schemas/` and fail CI on drift.
  Published crates take zero codegen or Go dependencies.
- **Standalone CLI (`kyu`):** Run `kyu generate`, `kyu check`, `kyu vet`, and `kyu init --codegen` from `.config/kyu.{toml,cue,yaml,json}`, `.kyu.*`, or `kyu.*`.
- **Inline proc-macro (`kyu::cue_include!`):** Expand declarative `.cue` schemas inline in pure Rust with IDE autocomplete, hover docs, and `[package.metadata.kyu]` defaults.

## Presets

- **`serde` (default):** `Serialize`, `Deserialize`, `deny_unknown_fields` on closed structs, flattened maps on open structs, defaults, and tagged or untagged enums.
- **[`bok`][bok-repo]:** `#[derive(bok::EnumStr)]` with single-source `serde`, `Copy` `as_str(self)`, and `aliases(...)`, plus `Builder`, `With`, `Getter`, and `Partial`.
- **Validation and schemas:** Opt-in `garde` derives, zero-dependency `TryFrom` newtypes, and `schemars` derives.

## Crates

| Crate | Role |
|:--|:--|
| `kyu` | Facade crate, `kyu::codegen` helper, optional `build-rs` |
| `kyu-ir` | Lossless schema model |
| `kyu-config` | Multi-format config discovery and `@rust(...)` parsing |
| `kyu-pure` | Pure-Rust declarative `CUE` frontend |
| `kyu-go` | Opt-in Go `CUE` frontend and `cue vet` |
| `kyu-extract` | Shared extractor interface across `kyu-pure` and `kyu-go` |
| `kyu-emit` | Rust 2024 code emitter and presets |
| `kyu-macros` | Pure-Rust `cue_include!` proc-macro |
| `kyu-cli` | Standalone `kyu` binary |

## Documentation

- Full API, examples, config tables, and `@rust(...)` reference: [docs/api.md](docs/api.md)

## License

MIT.
See [LICENSE](LICENSE).

[bok-repo]: https://github.com/victor-software-house/bok
