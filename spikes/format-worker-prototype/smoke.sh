#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
fixture="${1:-../../test-data/prisena-demo.parquet}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p results
export PROTOTYPE_WORKER_BUILD=baseline
cargo build --locked --offline -p format-worker-host -p parquet-format-worker
cargo test --locked --offline --workspace
cargo tree --locked --offline -p format-worker-host -e normal > results/host-dependencies.txt
host="$CARGO_TARGET_DIR/debug/format-worker-host"
worker="$CARGO_TARGET_DIR/debug/parquet-format-worker"
shasum -a 256 "$host" "$worker" > results/baseline-sha256.txt
for mode in descriptor proxy; do
  "$host" "$worker" "$fixture" "$mode" > /dev/null
done
for mode in descriptor proxy; do
  "$host" "$worker" "$fixture" "$mode" > "results/$mode.json"
done
# Only the worker package is rebuilt, with a changed advertised build marker.
export PROTOTYPE_WORKER_BUILD=rebuild-proof
cargo build --locked --offline -p parquet-format-worker
shasum -a 256 "$host" "$worker" > results/rebuilt-sha256.txt
for mode in descriptor proxy; do
  "$host" "$worker" "$fixture" "$mode" > /dev/null
done
for mode in descriptor proxy; do
  "$host" "$worker" "$fixture" "$mode" > "results/rebuilt-$mode.json"
done
python3 verify.py
