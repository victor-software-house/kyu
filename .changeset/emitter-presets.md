---
kyu: patch!
_:
  kind: added
  scope: emit
  highlight: true
---

Add `bok`, `garde`, `TryFrom` newtype, and `schemars` presets to `kyu-emit`.
Mark `EmitError` `#[non_exhaustive]` and add `EmitError::FeatureDisabled`.
Scope `kyu::codegen` stale-file pruning to each target header.
