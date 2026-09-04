#!/usr/bin/env bash
set -euo pipefail

snapshot_root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repository_root="$(cd "$snapshot_root/../.." && pwd)"
expected_patch_sha="31c7d025983f6637b1de1b94c2aa6881819979770361f837a9363d3f5c7a9e58"
patch_path="$repository_root/spikes/hudi-df54-route/hudi-pr698-df54-caller-owned-store.patch"

cd "$snapshot_root"
shasum -a 256 -c SOURCE_SHA256SUMS

actual_patch_sha="$(shasum -a 256 "$patch_path" | awk '{print $1}')"
if [[ "$actual_patch_sha" != "$expected_patch_sha" ]]; then
  echo "Hudi patch identity mismatch: $actual_patch_sha" >&2
  exit 1
fi

uri_patch_path="$snapshot_root/patches/0001-decode-parquet-url-path-once.patch"
expected_uri_patch_sha="46d6df5962b2ae0238fe54bb2680c080b0102dcd6b6438f2fc24c84f725399c5"
actual_uri_patch_sha="$(shasum -a 256 "$uri_patch_path" | awk '{print $1}')"
if [[ "$actual_uri_patch_sha" != "$expected_uri_patch_sha" ]]; then
  echo "Hudi URI path patch identity mismatch: $actual_uri_patch_sha" >&2
  exit 1
fi

cargo fmt -p hudi-core -p hudi-datafusion -- --check
cargo check --locked --offline -p hudi-core --no-default-features
cargo check --locked --offline -p hudi-datafusion --no-default-features
cargo clippy --locked --offline \
  -p hudi-core -p hudi-datafusion \
  --no-default-features --lib -- -D warnings

if [[ $# -eq 1 ]]; then
  cargo test --manifest-path "$1" --locked --offline
elif [[ $# -gt 1 ]]; then
  echo "usage: verify.sh [PACKAGED_CONSUMER_CARGO_TOML]" >&2
  exit 2
fi

