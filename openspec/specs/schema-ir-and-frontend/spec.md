# `schema-ir-and-frontend` Specification

## Purpose

Define the pure-Rust declarative frontend (`kyu-pure`), the opt-in source-built Go `CUE` frontend (`kyu-go`), the versioned schema intermediate representation (`IR`), and round-trip `cue vet`.

## Requirements

### Requirement: Pure-Rust declarative `CUE` extraction

`kyu-pure` SHALL parse and extract declarative `CUE` schemas in pure Rust over private `rscue-parser` and `rscue-core` with zero Go, zero foreign function interface (`FFI`), and zero network crates.
It SHALL attach doc comments from `File.comments` and fail with `kyu.pure.unsupported_dynamic` on comprehensions, `OCI` imports, or stdlib calls.

#### Scenario: Extract declarative schema without Go

- **WHEN** `kyu-pure` extracts a `#Config` definition with doc comments, defaults, bounds, and `@rust(...)`
- **THEN** it returns `Schema` (`ir_version: 1`) matching `kyu-go` without invoking Go

#### Scenario: Reject dynamic comprehension cleanly

- **WHEN** `kyu-pure` encounters a `for` comprehension or stdlib call
- **THEN** it fails with code `kyu.pure.unsupported_dynamic`, exact source span, and a hint to use `kyu-go`

### Requirement: Source-built opt-in Go `CUE` frontend

`kyu-go` SHALL wrap stable [`cuelang.org/go/cue`][cue-go] packages through a frozen 3-function `c-archive` C `ABI` compiled from checked-in Go source in `crates/kyu-go/extractor/`.
It SHALL NOT shell out to an external `cue` CLI or download opaque prebuilt archives in `build.rs`.

#### Scenario: Load package with module imports

- **WHEN** `kyu-go` evaluates a package with `cue.mod/` imports and `#Config`
- **THEN** it resolves all imports and returns `Schema` with `ir_version: 1` and the evaluated `cue_version`

#### Scenario: Build docs cleanly on docs.rs

- **WHEN** `kyu-go` compiles with `DOCS_RS` set
- **THEN** `build.rs` skips `go build` and compiles stub `ABI` symbols returning a structured unavailable error so `--all-features` docs link cleanly

### Requirement: Preserve `CUE` rules in `Schema`

The schema `IR` SHALL keep closed and open flags, `#Def` definitions, optional and nullable flags, defaults, unions, bounds, regex rules, doc comments, spans, and `@rust(...)` attributes.

#### Scenario: Distinguish optional from nullable field

- **WHEN** a definition declares `host?: string` and `proxy: null | string`
- **THEN** `host` records `optional: true, nullable: false` and `proxy` records `optional: false, nullable: true`

#### Scenario: Capture default disjunction value

- **WHEN** a field declares `retries: *3 | int & >=0 & <=10`
- **THEN** the `IR` stores default `3` and numeric bounds `>=0` and `<=10`

### Requirement: Isolated foreign function interface

`kyu-go` SHALL contain all `unsafe` Go C `ABI` calls behind a safe Rust interface with `#[expect(unsafe_code, reason = "...")]`, `// SAFETY:` comments, macOS `CoreFoundation` and `Security` framework links, and Go panic recovery.

#### Scenario: Go evaluation error crosses ABI

- **WHEN** `CUE` evaluation returns a conflict or syntax error
- **THEN** `kyu_extract` recovers cleanly and returns structured JSON error spans without aborting the host process

### Requirement: Bounded foreign function requests

Each `kyu-go` request SHALL enforce a deadline and response size cap, returning `kyu.extract.timeout` or `kyu.extract.response_too_large` when exceeded.
Untrusted schemas belong in a separate process because stuck in-process Go work cannot be force-killed without process exit.

#### Scenario: Evaluation exceeds deadline

- **WHEN** Go evaluation exceeds the configured request deadline
- **THEN** `kyu_extract` returns code `kyu.extract.timeout` without hanging the caller indefinitely

#### Scenario: Response exceeds configured cap

- **WHEN** extracted `IR` JSON exceeds `max_response_bytes`
- **THEN** `kyu_extract` returns code `kyu.extract.response_too_large` without copying the oversized payload

### Requirement: Real `cue vet` round-trip check

`kyu-extract` (with feature `vet`) SHALL expose a `vet` function backed by `kyu-go` so JSON from Rust types validates against source `CUE` schemas.

#### Scenario: Reject schema-violating JSON

- **WHEN** JSON breaks a `CUE` regex or numeric bound
- **THEN** `vet` returns structured diagnostic spans naming the rule

[cue-go]: https://pkg.go.dev/cuelang.org/go/cue
