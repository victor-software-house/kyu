#!/usr/bin/env bash
#MISE description="Fail when the kyu CLI .text at a feature tier grows past its budget"
# Builds `kyu-cli` (`kyu` bin) with the release profile at each tier in
# `[workspace.metadata.size]` of root `Cargo.toml`, reads `.text` with
# binutils `size`, and fails past `tolerance-percent`. Skips outside linux-x64.
set -euo pipefail
platform="$(uname -s)-$(uname -m)"
if [[ "${platform}" != "Linux-x86_64" ]]; then
  echo "check:size: budgets are linux-x64 numbers; skipped on ${platform}" >&2
  exit 0
fi
config="$(cargo metadata --format-version 1 --no-deps --locked | jq -c '.metadata.size')"
tolerance="$(jq -r '.["tolerance-percent"]' <<<"${config}")"
status=0
while IFS=$'\t' read -r tier features budget; do
  binary="$(cargo build --locked --release --package kyu-cli --bin kyu \
    --no-default-features --features "${features}" --message-format json-render-diagnostics |
    jq -r 'select(.reason == "compiler-artifact" and .target.name == "kyu") | .executable')"
  text=""
  while read -r section bytes _; do
    if [[ "${section}" == ".text" ]]; then
      text="${bytes}"
      break
    fi
  done < <(size -A "${binary}")
  if [[ ! "${text}" =~ ^[0-9]+$ ]]; then
    echo "check:size: ${tier}: size -A found no .text size in ${binary}" >&2
    status=1
    continue
  fi
  limit=$((budget + budget * tolerance / 100))
  echo "check:size: ${tier} (${features}): .text ${text} bytes, budget ${budget}, limit ${limit}"
  if ((text > limit)); then
    echo "check:size: ${tier} is ${text} bytes, over its limit of ${limit}" >&2
    status=1
  fi
done < <(jq -r '.tiers | to_entries[] | [.key, .value.features, .value.text] | @tsv' <<<"${config}")
exit "${status}"
