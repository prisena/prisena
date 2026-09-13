#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export PROTOTYPE_WORKER_BUILD=medium-scan
mkdir -p results
run_dir="$(mktemp -d "$PWD/results/medium.XXXXXX")"
cargo build --locked --offline -p format-worker-host -p parquet-format-worker
cargo run --locked --offline -p parquet-format-worker --example generate_scan_fixture -- "$run_dir/scan.parquet" > "$run_dir/fixture.json"
host="$CARGO_TARGET_DIR/debug/format-worker-host"
worker="$CARGO_TARGET_DIR/debug/parquet-format-worker"
for mode in descriptor proxy; do
  "$host" "$worker" "$run_dir/scan.parquet" "$mode" aggregate-only > /dev/null
done
for mode in descriptor proxy; do
  "$host" "$worker" "$run_dir/scan.parquet" "$mode" aggregate-only > "$run_dir/$mode.json"
done
shasum -a 256 "$host" "$worker" > "$run_dir/sha256.txt"
python3 - "$run_dir" <<'PY'
import json
import sys
from pathlib import Path
out = Path(sys.argv[1])
fixture = json.loads((out / "fixture.json").read_text())
reports = {name: json.loads((out / f"{name}.json").read_text()) for name in ["descriptor", "proxy"]}
for name, report in reports.items():
    assert report["shutdownReaped"]
    assert report["opened"]["overview"]["rowCount"] == fixture["rows"]
    assert report["retainedProjection"]["reads"] == report["opened"]["reads"]
    assert report["queries"][0]["response"]["result"]["rows"] == fixture["aggregateRows"]
    assert report["queries"][0]["sourceReads"] == reports["descriptor"]["queries"][0]["sourceReads"]
    assert report["opened"]["reads"] == reports["descriptor"]["opened"]["reads"]
summary = {"passed": True, "fixture": fixture, "runs": {name: {
    "startupMicros": r["startupMicros"], "openWallMicros": r["openWallMicros"],
    "openReads": r["opened"]["reads"], "queryWallMicros": r["queries"][0]["wallMicros"],
    "queryReads": r["queries"][0]["sourceReads"], "totalReads": r["workerReads"]
} for name, r in reports.items()}, "note": "One warmup then one sample per mode, descriptor first. Feasibility evidence, not performance acceptance."}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2))
print(out)
PY
