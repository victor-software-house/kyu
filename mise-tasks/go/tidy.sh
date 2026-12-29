#!/usr/bin/env bash
#MISE description="Fail when go mod tidy or go fix would change crates/kyu-go/extractor"
#MISE tags=["check"]
#USAGE about "Verify go.mod/go.sum tidiness and go fix modernizers in crates/kyu-go/extractor."
set -euo pipefail

cd crates/kyu-go/extractor
go mod tidy -diff
go fix -diff ./...
