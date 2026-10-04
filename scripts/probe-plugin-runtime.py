#!/usr/bin/env python3
"""Run ignored, in-process runtime experiments; never build product binaries.

Uses only Python's standard library and existing Rust dependencies. Each
profile builds in its own Cargo target, isolated from normal Cargo output:
`unoptimized` (opt-level 0, the 2026-10-02 baseline's) and `optimized`
(opt-level 3 without debug assertions or overflow checks; still the test
profile, not the release profile, so no LTO). Both apply to dependencies too.
Result files contain measurements and public build facts, never source paths
or user SQL/data.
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
# Cargo applies the test profile only to the crate under test; its
# dependencies build with the dev profile, so both are set.
PROFILES = {
    "unoptimized": {
        "target": "target/runtime-probes",
        "env": {"OPT_LEVEL": "0", "DEBUG": "0"},
    },
    "optimized": {
        "target": "target/runtime-probes-optimized",
        "env": {"OPT_LEVEL": "3", "DEBUG": "0", "DEBUG_ASSERTIONS": "false",
                "OVERFLOW_CHECKS": "false", "INCREMENTAL": "false"},
    },
}
# The follow-up phase 2 stages; the 2026-10-02 stages stay the default. Those
# label their own records `test debug (unoptimized)`; the top-level
# `profile` names the build that actually ran.
NEW_STAGES = ["metadata", "pressure", "lock", "hub"]
OLD_STAGES = ["query", "projection", "watch", "channel", "flavor"]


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


def cargo_profile_env(profile):
    env = {}
    for key, value in PROFILES[profile]["env"].items():
        env[f"CARGO_PROFILE_DEV_{key}"] = value
        env[f"CARGO_PROFILE_TEST_{key}"] = value
    return env


def sysctl(name):
    try:
        return subprocess.check_output(["sysctl", "-n", name], text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=sorted(PROFILES), default="unoptimized")
    parser.add_argument("--target-dir", type=pathlib.Path, help="defaults to the profile's own target")
    parser.add_argument("--fixture-dir", type=pathlib.Path, default=ROOT / "target/runtime-probe-fixtures",
                        help="synthetic Parquet files of the metadata stage, shared by both profiles")
    parser.add_argument("--output", type=pathlib.Path, required=True)
    parser.add_argument("--quick", action="store_true", help="validate harnesses with fewer rows/rounds; do not mix with full-run samples")
    parser.add_argument("--stages", nargs="+", choices=OLD_STAGES + NEW_STAGES, default=OLD_STAGES)
    args = parser.parse_args()
    target_dir = args.target_dir or ROOT / PROFILES[args.profile]["target"]
    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(target_dir.resolve())
    env["CARGO_BUILD_JOBS"] = "2"
    env.update(cargo_profile_env(args.profile))
    env.pop("PRISENA_TRACE_PLUGIN_PERF", None)
    env["PRISENA_PROBE_ROWS"] = "65536" if args.quick else "262144"
    env["PRISENA_PROBE_ROUNDS"] = "3" if args.quick else "5"
    env["PRISENA_PROBE_ROW_GROUPS"] = "256" if args.quick else "1024"
    env["PRISENA_PROBE_COLUMNS"] = "32"
    sources = ["scripts/probe-plugin-runtime.py", "crates/prisena-default-worker/src/query_engine.rs",
               "crates/prisena-default-worker/src/query_runtime_probes.rs", "crates/prisena-default-worker/src/host_query_tests.rs",
               "crates/prisena-default-worker/src/host_runtime_probes.rs", "src-tauri/src/job_events.rs", "src-tauri/src/test_worker.rs",
               "crates/prisena-format-plugin-host/src/operation/job_channel/tests.rs",
               "crates/prisena-default-worker/src/host_metadata_probes.rs", "crates/prisena-parquet/src/metadata_probes.rs",
               "crates/prisena-format-worker-runtime/src/job.rs"]
    digest = hashlib.sha256()
    for source in sorted(sources):
        digest.update(source.encode())
        digest.update((ROOT / source).read_bytes())
    git = lambda *command: subprocess.check_output(["git", *command], cwd=ROOT, text=True).strip()
    output = {"schemaVersion": 2, "startedAtUtc": datetime.now(timezone.utc).isoformat(),
              "baseCommit": git("rev-parse", "HEAD"), "workingTreeDirty": bool(git("status", "--porcelain")),
              "harnessSha256": digest.hexdigest(), "machine": {"os": platform.system(), "release": platform.release(),
              "architecture": platform.machine(), "logicalCpuCount": os.cpu_count(),
              "cpu": sysctl("machdep.cpu.brand_string"), "memoryBytes": sysctl("hw.memsize"),
              "loadAverageAtStart": os.getloadavg()},
              "rustc": subprocess.check_output(["rustc", "--version"], cwd=ROOT, text=True).strip(),
              "profile": {"label": args.profile, "cargoEnvironment": cargo_profile_env(args.profile),
                          "targetDirectory": os.path.relpath(target_dir.resolve(), ROOT) if target_dir.resolve().is_relative_to(ROOT) else "outside the checkout",
                          "buildJobs": 2},
              "quick": args.quick,
              "limitations": ["in-process tests, not spawned Worker or WKWebView measurements", "RSS only as the test process peak where stated",
                              "OS page cache not flushed", "background machine load not controlled; load average recorded at start and end"],
              "probes": []}
    if "metadata" in args.stages:
        args.fixture_dir.mkdir(parents=True, exist_ok=True)
        fixtures = dict(env, PRISENA_PROBE_FIXTURE_DIR=str(args.fixture_dir.resolve()))
        output["probes"].append(run_probe("prisena-parquet", "metadata_probes::runtime_probe_metadata_builds", fixtures))
        output["fixtureFiles"] = {path.name: {"bytes": path.stat().st_size, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
                                  for path in sorted(args.fixture_dir.glob("*.parquet"))}
        output["probes"].append(run_probe("prisena-default-worker", "host_query_tests::metadata_probes::runtime_probe_metadata_queries",
                                          fixtures, FEATURES))
    if "pressure" in args.stages:
        output["probes"].append(run_probe("prisena-format-plugin-host", "operation::job_channel::tests::runtime_probe_job_channel_pressure",
                                          dict(env, PRISENA_TRACE_PLUGIN_PERF="1")))
    if "lock" in args.stages:
        output["probes"].append(run_probe("prisena-format-worker-runtime", "job::tests::runtime_probes::runtime_probe_state_lock", env))
    if "hub" in args.stages:
        if not (ROOT / "src-tauri/icons/AppIcon.png").is_file():
            print("Preparing ignored Tauri icon resources from the tracked icon source", flush=True)
            subprocess.run(["bun", "run", "icon"], cwd=ROOT, env=env, check=True)
        output["probes"].append(run_probe("prisena", "job_events::tests::runtime_probe_job_event_hub_contention", env))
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
        # The Job channel's latency and bytes; wire counting needs the trace flag.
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
    output["machine"]["loadAverageAtEnd"] = os.getloadavg()
    attach_summaries(output)
    for probe in output["probes"]:
        if probe["kind"] == "watch_lag":
            probe["adapter_return_to_channel_ms_summary"] = summarize([sample["adapter_return_to_channel_ms"] for sample in probe["samples"]])
        if probe["kind"] == "job_channel":
            probe["summaries"] = {transport: {
                "adapter_return_to_observation_ms": summarize([sample["adapter_return_to_observation_ms"] for sample in probe["samples"] if sample["transport"] == transport]),
                "control_bytes": summarize([sample["control_bytes"] for sample in probe["samples"] if sample["transport"] == transport]),
            } for transport in ("channel",)}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2, ensure_ascii=False) + "\n")
    print(f"Saved {len(output['probes'])} measured probe records", flush=True)


if __name__ == "__main__":
    main()
