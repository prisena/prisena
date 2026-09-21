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
  printf '%s\n' "host dependency graph contains a forbidden implementation" >&2
  exit 1
fi

cargo fmt --all -- --check
# Native codegen reads the generated icon on a fresh checkout as well.
bun run icon
cargo check --locked -p prisena-core
cargo check --locked -p prisena

printf '%s\n' "host graph is engine-free on both macOS targets"
