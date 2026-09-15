#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

selected_tree="$(cargo tree --locked -p prisena --no-default-features --features selected-worker --edges normal --prefix none)"
forbidden='^(arrow($|[- ]|_))|^(datafusion($|[- ]))|^(deltalake($|[- ]))|^(hudi-core|hudi-datafusion)( |$)|^(iceberg-datafusion|paimon-datafusion)( |$)|^(parquet)( |$)|^(prisena-format-worker-runtime|prisena-(avro|capture|csv|delta|generator|hudi|iceberg|orc|paimon|parquet|query))( |$)'
if rg --quiet "$forbidden" <<<"$selected_tree"; then
  printf '%s\n' "selected-worker host dependency graph contains a forbidden implementation:" >&2
  rg "$forbidden" <<<"$selected_tree" >&2
  exit 1
fi

cargo check --locked -p prisena-core --no-default-features --features selected-worker
cargo check --locked -p prisena --no-default-features --features selected-worker

for facade in crates/prisena-core/src/lib.rs src-tauri/src/lib.rs; do
  if ! rg --quiet 'cfg\(all\(feature = "compatibility-all", feature = "selected-worker"\)\)' "$facade" \
    || ! rg --quiet 'compatibility-all and selected-worker cannot be combined' "$facade"; then
    printf '%s\n' "$facade does not fail closed when both cohorts are selected" >&2
    exit 1
  fi
done

printf '%s\n' "selected-worker host graph is format-neutral and cohort features are exclusive"
