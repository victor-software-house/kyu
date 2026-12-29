#!/usr/bin/env bash
#MISE description="Verify golangci-lint config and lint crates/kyu-go/extractor"
#MISE tags=["lint"]
#USAGE about "Validate .golangci.yml and run golangci-lint v2 on crates/kyu-go/extractor."
set -euo pipefail

cd crates/kyu-go/extractor
golangci-lint config verify
golangci-lint run ./...
