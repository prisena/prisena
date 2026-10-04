#!/usr/bin/env python3
"""Run ignored, in-process runtime experiments; never build product binaries.

Uses only Python's standard library and existing Rust dependencies. The
default target is isolated from normal Cargo output. Result files contain
measurements and public build facts, never source paths or user SQL/data.
"""

import argparse
import hashlib
import json
import os
import pathlib
import platform
import statistics
import subprocess
import tempfile
from datetime import datetime, timezone

ROOT = pathlib.Path(__file__).resolve().parents[1]
MARKER = "PRISENA_RUNTIME_PROBE "
FEATURES = "plugin-parquet,query,generate"


def summarize(samples):
    return {"n": len(samples), "median": statistics.median(samples), "min": min(samples), "max": max(samples)}


def attach_summaries(value):
    if isinstance(value, dict):
        for key, item in list(value.items()):
            attach_summaries(item)
            if key.endswith("_ms") and isinstance(item, list) and item and all(isinstance(v, (int, float)) for v in item):
                value[key + "_summary"] = summarize(item)
    elif isinstance(value, list):
        for item in value:
            attach_summaries(item)


def run_probe(package, test, env, features=None):
    command = ["cargo", "test", "-p", package, "--lib", "--locked"]
    if features:
        command += ["--no-default-features", "--features", features]
    command += [test, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
    print(f"Running {test}", flush=True)
    completed = subprocess.run(command, cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if completed.returncode:
        raise RuntimeError(completed.stdout[-16000:])
    records = []
    for line in completed.stdout.splitlines():
        position = line.find(MARKER)
        if position >= 0:
            records.append(json.loads(line[position + len(MARKER):]))
    if len(records) != 1:
        raise RuntimeError("Expected exactly one structured probe result")
    return records[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-dir", type=pathlib.Path, default=ROOT / "target/runtime-probes")
    parser.add_argument("--output", type=pathlib.Path, required=True)
    parser.add_argument("--quick", action="store_true", help="validate harnesses with fewer rows/rounds; do not mix with full-run samples")
    parser.add_argument("--stages", nargs="+", choices=["query", "projection", "watch", "channel", "flavor"], default=["query", "projection", "watch", "channel", "flavor"])
    args = parser.parse_args()
    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(args.target_dir.resolve())
    env["CARGO_BUILD_JOBS"] = "2"
    env["CARGO_PROFILE_TEST_OPT_LEVEL"] = "0"
    env.pop("PRISENA_TRACE_PLUGIN_PERF", None)
    env["PRISENA_PROBE_ROWS"] = "65536" if args.quick else "262144"
    env["PRISENA_PROBE_ROUNDS"] = "3" if args.quick else "5"
    env["PRISENA_PROBE_ROW_GROUPS"] = "256" if args.quick else "1024"
    env["PRISENA_PROBE_COLUMNS"] = "32"
    sources = ["scripts/probe-plugin-runtime.py", "crates/prisena-default-worker/src/query_engine.rs",
               "crates/prisena-default-worker/src/query_runtime_probes.rs", "crates/prisena-default-worker/src/host_query_tests.rs",
               "crates/prisena-default-worker/src/host_runtime_probes.rs", "src-tauri/src/job_events.rs", "src-tauri/src/test_worker.rs",
               "crates/prisena-format-plugin-host/src/operation/job_channel/tests.rs"]
    digest = hashlib.sha256()
    for source in sorted(sources):
        digest.update(source.encode())
        digest.update((ROOT / source).read_bytes())
    output = {"schemaVersion": 1, "startedAtUtc": datetime.now(timezone.utc).isoformat(),
              "baseCommit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
              "harnessSha256": digest.hexdigest(), "machine": {"os": platform.system(), "release": platform.release(),
              "architecture": platform.machine(), "logicalCpuCount": os.cpu_count()},
              "rustc": subprocess.check_output(["rustc", "--version"], cwd=ROOT, text=True).strip(),
              "profile": "test debug (unoptimized)", "quick": args.quick,
              "limitations": ["in-process tests, not spawned Worker or WKWebView measurements", "RSS not measured", "OS page cache not flushed", "background machine load not controlled"],
              "probes": []}
    if "query" in args.stages:
        output["probes"].append(run_probe("prisena-default-worker", "query_engine::runtime_probes::runtime_probe_query_executor", env, FEATURES))
    if "projection" in args.stages:
        output["probes"].append(run_probe("prisena-default-worker", "host_query_tests::runtime_probes::runtime_probe_retained_projection", env, FEATURES))
    if "watch" in args.stages:
        if not (ROOT / "src-tauri/icons/AppIcon.png").is_file():
            print("Preparing ignored Tauri icon resources from the tracked icon source", flush=True)
            subprocess.run(["bun", "run", "icon"], cwd=ROOT, env=env, check=True)
        output["probes"].append(run_probe("prisena", "job_events::tests::runtime_probe_watch_observation_lag", env))
    if "channel" in args.stages:
        # The Job channel against polling; wire counting needs the trace flag.
        output["probes"].append(run_probe("prisena-format-plugin-host", "operation::job_channel::tests::runtime_probe_job_channel_observation",
                                          dict(env, PRISENA_TRACE_PLUGIN_PERF="1")))
    if "flavor" in args.stages:
        with tempfile.TemporaryDirectory(prefix="prisena-flavor-probe-") as scratch:
            default = pathlib.Path(scratch) / "default.json"
            controls = pathlib.Path(scratch) / "controls.json"
            test = "host_query_tests::runtime_probes::runtime_probe_build_flavor"
            first = dict(env, PRISENA_PROBE_EXPORT_DESCRIPTION=str(default))
            first.pop("PRISENA_PROBE_PEER_DESCRIPTION", None)
            output["probes"].append(run_probe("prisena-default-worker", test, first, FEATURES))
            second = dict(env, PRISENA_PROBE_EXPORT_DESCRIPTION=str(controls), PRISENA_PROBE_PEER_DESCRIPTION=str(default))
            output["probes"].append(run_probe("prisena-default-worker", test, second, FEATURES + ",query-test-controls"))
            own_controls = dict(env)
            own_controls.pop("PRISENA_PROBE_PEER_DESCRIPTION", None)
            own_controls.pop("PRISENA_PROBE_EXPORT_DESCRIPTION", None)
            output["probes"].append(run_probe("prisena-default-worker", test, own_controls, FEATURES + ",query-test-controls"))
            fourth = dict(env, PRISENA_PROBE_PEER_DESCRIPTION=str(controls))
            fourth.pop("PRISENA_PROBE_EXPORT_DESCRIPTION", None)
            output["probes"].append(run_probe("prisena-default-worker", test, fourth, FEATURES))
    attach_summaries(output)
    for probe in output["probes"]:
        if probe["kind"] == "watch_lag":
            probe["adapter_return_to_channel_ms_summary"] = summarize([sample["adapter_return_to_channel_ms"] for sample in probe["samples"]])
        if probe["kind"] == "job_channel":
            probe["summaries"] = {transport: {
                "adapter_return_to_observation_ms": summarize([sample["adapter_return_to_observation_ms"] for sample in probe["samples"] if sample["transport"] == transport]),
                "control_bytes": summarize([sample["control_bytes"] for sample in probe["samples"] if sample["transport"] == transport]),
            } for transport in ("channel", "poll")}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2, ensure_ascii=False) + "\n")
    print(f"Saved {len(output['probes'])} measured probe records", flush=True)


if __name__ == "__main__":
    main()
