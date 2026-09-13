#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target-paimon}"
cargo build --locked --offline -p format-worker-host -p parquet-format-worker
cargo test --locked --offline --workspace
python3 verify_paimon.py "$CARGO_TARGET_DIR/debug/format-worker-host" "$CARGO_TARGET_DIR/debug/parquet-format-worker"
