#!/usr/bin/env bash

set -euo pipefail

repository_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
smoke_dir="$(mktemp -d "${TMPDIR:-/tmp}/prisena-local-prototype.XXXXXX")"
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

echo "== Frontend build =="
(cd "$repository_dir" && bun run build)

echo "== Frontend tests =="
(cd "$repository_dir" && bun run test:frontend)

echo "== Rust format =="
(cd "$repository_dir" && cargo fmt --all -- --check)

echo "== Rust tests =="
(cd "$repository_dir" && cargo test --workspace --locked)

echo "== Rust Clippy =="
(cd "$repository_dir" && cargo clippy --workspace --all-targets --locked -- -D warnings)

echo "== Disposable native fixture and query smoke =="
(cd "$repository_dir" && cargo run -p prisena-core --locked --example generate_demo_parquet -- "$smoke_dir/prisena-demo.parquet")

echo "== Diff check =="
(cd "$repository_dir" && git diff --check)

echo
echo "Automated local prototype checks passed."
echo "Manual GUI smoke remains required: ./run-prototype.sh"
