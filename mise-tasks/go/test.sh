#!/usr/bin/env bash
#MISE description="Run Go unit and race tests in crates/kyu-go/extractor"
#MISE tags=["test"]
#USAGE about "Run go test -race -count=1 across crates/kyu-go/extractor."
set -euo pipefail

cd crates/kyu-go/extractor
go test -race -count=1 ./...
