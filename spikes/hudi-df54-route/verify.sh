#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
checkout="${1:-/private/tmp/prisena-hudi-df54-route-verify}"
revision="c3e4009136443057be564b717c41c99420ae821c"

if [[ -e "$checkout" ]]; then
  echo "Refusing to overwrite existing path: $checkout" >&2
  exit 2
fi

git clone https://github.com/apache/hudi-rs.git "$checkout"
git -C "$checkout" fetch origin pull/698/head
git -C "$checkout" checkout --detach "$revision"
git -C "$checkout" apply "$script_dir/hudi-pr698-df54-caller-owned-store.patch"

cargo check --manifest-path "$checkout/Cargo.toml" \
  -p hudi-datafusion --no-default-features
cargo test --manifest-path "$checkout/Cargo.toml" \
  -p hudi-datafusion --no-default-features --test caller_owned_store
cargo test --manifest-path "$checkout/Cargo.toml" \
  -p hudi-datafusion --no-default-features --test query_tests \
  test_v9_txns_cow_tables
cargo test --manifest-path "$checkout/Cargo.toml" \
  -p hudi-datafusion --no-default-features --test query_tests \
  test_partitioned_parquet_mor_snapshot_query_matches_core_after_partition_pruning
cargo test --manifest-path "$checkout/Cargo.toml" \
  -p hudi-core --no-default-features --lib
cargo clippy --manifest-path "$checkout/Cargo.toml" \
  -p hudi-core -p hudi-datafusion --no-default-features --all-targets -- -D warnings
cargo fmt --manifest-path "$checkout/Cargo.toml" \
  -p hudi-core -p hudi-datafusion -- --check
cargo tree --manifest-path "$checkout/Cargo.toml" \
  -p hudi-datafusion --no-default-features --depth 1
