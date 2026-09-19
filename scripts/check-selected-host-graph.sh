#!/usr/bin/env bash
set -euo pipefail

repository_root="$(cd "$(dirname "$0")/.." && pwd -P)"
cd "$repository_root"

# Resolve the normal and build dependency edges of prisena-core and prisena for
# macOS aarch64 and x86_64 through Cargo's resolver and reject every engine,
# format, Worker-runtime or helper package (ADR-0144). The report is JSON on
# stdout; each violation is printed with its dependency path on stderr.
report="$(mktemp)"
trap 'rm -f "$report"' EXIT
if ! cargo run --locked --quiet -p prisena-format-plugin-build --bin prisena-format-build -- host-graph > "$report"; then
  printf '%s\n' "selected-worker host dependency graph contains a forbidden implementation" >&2
  exit 1
fi

cargo fmt --all -- --check
rustfmt --check --edition 2024 \
  crates/prisena-core/src/compatibility_all.rs \
  crates/prisena-core/src/selected_worker.rs \
  src-tauri/src/compatibility_all.rs \
  src-tauri/src/selected_worker.rs
cargo check --locked -p prisena-core --no-default-features --features selected-worker
cargo check --locked -p prisena --no-default-features --features selected-worker

for facade in crates/prisena-core/src/lib.rs src-tauri/src/lib.rs; do
  if ! grep -Eq 'cfg\(all\(feature = "compatibility-all", feature = "selected-worker"\)\)' "$facade" \
    || ! grep -Eq 'compatibility-all and selected-worker cannot be combined' "$facade"; then
    printf '%s\n' "$facade does not fail closed when both cohorts are selected" >&2
    exit 1
  fi
done

printf '%s\n' "selected-worker host graph is engine-free on both macOS targets and cohort features are exclusive"
