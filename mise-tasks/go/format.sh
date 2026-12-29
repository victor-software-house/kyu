#!/usr/bin/env bash
#MISE description="Fail when a Go file in kyu-go/extractor needs formatting"
#MISE tags=["format"]
#USAGE about "Check gofumpt and goimports formatting for crates/kyu-go/extractor."
set -euo pipefail

cd crates/kyu-go/extractor
golangci-lint fmt --diff ./...
