#!/usr/bin/env bash

set -euo pipefail

slow=false
if [[ $# -eq 1 && "$1" == "--slow" ]]; then
  slow=true
elif [[ $# -ne 0 ]]; then
  printf '%s\n' 'Usage: ./verify-local.sh [--slow]' >&2
  exit 2
fi

repository_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
smoke_dir="$(mktemp -d "${TMPDIR:-/tmp}/prisena-local-checks.XXXXXX")"
trap 'rm -rf "$smoke_dir"' EXIT

if ! command -v bun >/dev/null 2>&1; then
  echo "Bun is required. Install it from https://bun.sh and retry." >&2
  exit 1
fi

(cd "$repository_dir" && bun run scripts/check-bun-version.ts)

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust and Cargo are required. Install them with rustup and retry." >&2
  exit 1
fi

echo "== Discarded failure causes =="
(cd "$repository_dir" && bun run failure-causes:check)

echo "== Generated failure codes =="
(cd "$repository_dir" && bun run failure-codes:check)

echo "== Documentation links and line budgets =="
(cd "$repository_dir" && bun run docs:check)

echo "== Frontend build =="
(cd "$repository_dir" && bun run build)

echo "== Frontend tests =="
(cd "$repository_dir" && bun run test:frontend)

echo "== Generated wire types =="
(cd "$repository_dir" && bun run wire:check)

echo "== Rust format =="
(cd "$repository_dir" && cargo fmt --all -- --check)

echo "== Rust tests =="
(cd "$repository_dir" && cargo test --workspace --locked --features prisena-default-worker/test-support)

echo "== Rust Clippy =="
(cd "$repository_dir" && cargo clippy --workspace --all-targets --locked --features prisena-default-worker/test-support -- -D warnings)

echo "== Engine-free host graph =="
(cd "$repository_dir" && bun run format-host:check)

echo "== Worker binary for the default build configuration =="
(cd "$repository_dir" && bun run scripts/build-worker.ts && ./target/debug/prisena-default-worker --describe >/dev/null)

echo "== Disposable Parquet fixture verification =="
(cd "$repository_dir" && cargo run -p prisena-parquet --locked --example generate_demo_parquet -- "$smoke_dir/prisena-demo.parquet")

if [[ "$slow" == true ]]; then
  echo "== Extension Probe =="
  (cd "$repository_dir" && bun run extension-probe:check)
fi

echo "== Diff check =="
(cd "$repository_dir" && git diff --check)

echo
echo "Automated local checks passed."
echo "Manual GUI smoke remains required: bun run dev (bundle: bun run app:build)"
