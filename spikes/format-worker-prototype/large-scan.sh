#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export PROTOTYPE_WORKER_BUILD=v2-large
mkdir -p results/v2
run_dir="$(mktemp -d "$PWD/results/v2/large.XXXXXX")"
cargo build --locked --offline -p format-worker-host -p parquet-format-worker --example generate_scan_fixture
cargo build --locked --offline -p format-worker-host -p parquet-format-worker
host="$CARGO_TARGET_DIR/debug/format-worker-host"
worker="$CARGO_TARGET_DIR/debug/parquet-format-worker"
printf 'Generating explicit >2 GiB fixture in %s\n' "$run_dir"
"$CARGO_TARGET_DIR/debug/examples/generate_scan_fixture" "$run_dir/scan.parquet" 180000000 --multi-gb > "$run_dir/fixture.json"
for mode in descriptor proxy; do
  printf 'Open warmup: %s\n' "$mode"
  "$host" "$worker" "$run_dir/scan.parquet" "$mode" open-only --multi-gb > "$run_dir/warmup-$mode.json"
done
for mode in descriptor proxy; do
  printf 'Complete native Query: %s\n' "$mode"
  "$host" "$worker" "$run_dir/scan.parquet" "$mode" aggregate-only --multi-gb > "$run_dir/$mode.json"
done
for cancellation in cancel cancel-held; do
  for mode in descriptor proxy; do
    printf 'Midway %s: %s\n' "$cancellation" "$mode"
    "$host" "$worker" "$run_dir/scan.parquet" "$mode" --multi-gb "--$cancellation" > "$run_dir/$cancellation-$mode.json"
  done
done
python3 verify-large.py "$run_dir"
