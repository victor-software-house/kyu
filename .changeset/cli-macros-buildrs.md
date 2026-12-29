---
kyu: patch!
_:
  kind: added
  scope: cli
  highlight: true
---

- Upgrade `ctl-core` and `ctl-fixture` to `0.9.0-rc.29`.
- Complete `kyu` CLI verbs (`generate`, `check`, `vet`, `ir dump`, `schema export`, `init --codegen`), progressive `skill` topics, `[workspace.metadata.size]` budgets, and `#[derive(ctl_core::Diagnostic)]` span errors.
- Upgrade `kyu-macros` (`cue_include!`) with error-recovering `syn 3` parsing, Cargo metadata cascading, `include_bytes!` config anchors, and zero-runtime-byte editor probes.
- Add opt-in `kyu::build_rs` `OUT_DIR` helper, `examples/generate_tool.cue`, and `#[non_exhaustive]` on `kyu::Error` and `kyu_cli::CliError`.
