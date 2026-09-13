#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export PROTOTYPE_WORKER_BUILD=v3-large-current
mkdir -p results/v3
run_dir="$(mktemp -d "$PWD/results/v3/large.XXXXXX")"
cargo build --locked --offline -p format-worker-host -p parquet-format-worker --example generate_scan_fixture
cargo build --locked --offline -p format-worker-host -p parquet-format-worker
host="$CARGO_TARGET_DIR/debug/format-worker-host"
worker="$CARGO_TARGET_DIR/debug/parquet-format-worker"
if [[ -n "${FORMAT_WORKER_LARGE_FIXTURE:-}" ]]; then
  fixture="$(cd "$(dirname "$FORMAT_WORKER_LARGE_FIXTURE")" && pwd)/$(basename "$FORMAT_WORKER_LARGE_FIXTURE")"
  fixture_metadata="${FORMAT_WORKER_LARGE_FIXTURE_METADATA:-$(dirname "$fixture")/fixture.json}"
  test -f "$fixture"
  test -f "$fixture_metadata"
  cp "$fixture_metadata" "$run_dir/fixture.json"
  printf 'Reusing explicit >2 GiB fixture %s\n' "$fixture"
else
  fixture="$run_dir/scan.parquet"
  printf 'Generating explicit >2 GiB fixture in %s\n' "$run_dir"
  "$CARGO_TARGET_DIR/debug/examples/generate_scan_fixture" "$fixture" 180000000 --multi-gb > "$run_dir/fixture.json"
fi
for mode in descriptor proxy; do
  printf 'Open warmup: %s\n' "$mode"
  "$host" "$worker" "$fixture" "$mode" open-only --multi-gb > "$run_dir/warmup-$mode.json"
done
for mode in descriptor proxy; do
  printf 'Complete native Query: %s\n' "$mode"
  "$host" "$worker" "$fixture" "$mode" aggregate-only --multi-gb > "$run_dir/$mode.json"
done
for cancellation in cancel cancel-held; do
  for mode in descriptor proxy; do
    printf 'Midway %s: %s\n' "$cancellation" "$mode"
    "$host" "$worker" "$fixture" "$mode" --multi-gb "--$cancellation" > "$run_dir/$cancellation-$mode.json"
  done
done
python3 verify-large.py "$run_dir" "$fixture"
python3 record-large-cohort.py "$run_dir" "$host" "$worker" "$fixture"
