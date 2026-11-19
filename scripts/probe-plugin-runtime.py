#!/usr/bin/env python3
"""Run ignored runtime experiments, each build in a Cargo target of its own.

Uses only Python's standard library and existing Rust dependencies. Each
profile builds the test harness in its own Cargo target, isolated from normal
Cargo output: `unoptimized` (opt-level 0, the 2026-10-02 baseline's) and
`optimized` (opt-level 3 without debug assertions, overflow checks or
incremental compilation). Both apply to dependencies too, and both are test
profiles, not the release profile. Only the opt-in `spawned` stage builds a
product binary: the Worker, as `scripts/build-worker.ts --release` builds it
for the default configuration, in a third target, recording the rustc flags
the Worker and the harness were actually compiled with (this workspace sets
no release profile, so the Worker gets Cargo's default one). Result files
contain measurements and public build facts, never source paths or user
SQL/data.
"""

import argparse
import hashlib
import json
import os
import pathlib
import platform
import shlex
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
# The follow-up phase 5 stage builds the release Worker and spawns it, so it
# runs only when named; it reuses the metadata stage's fixtures.
SPAWNED_STAGES = ["spawned", "resources"]
WORKER = "prisena-default-worker"
# Environment that would change how the release Worker is compiled.
BUILD_OVERRIDES = ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "PRISENA_BUILD_CONFIG",
                   "TAURI_ENV_TARGET_TRIPLE")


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
        if package == WORKER:
            features += ",test-support"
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


def summarize_runs(runs):
    """Per workload, the measured rounds' numeric fields. Warm-up rounds, and
    rounds whose cancel or contention did not form, are counted, not summarized."""
    summaries = {}
    for workload in dict.fromkeys(run["workload"] for run in runs):
        measured = [run for run in runs if run["workload"] == workload and not run["warmup"]]
        formed = [run for run in measured if run.get("cancel_formed", True) and run.get("contention_formed", True)]
        fields = {}
        for name in dict.fromkeys(name for run in formed for name in run):
            values = [run[name] for run in formed
                      if isinstance(run.get(name), (int, float)) and not isinstance(run.get(name), bool)]
            if values and name != "round":
                fields[name] = summarize(values)
        summaries[workload] = {"measured_rounds": len(measured), "formed_rounds": len(formed), "fields": fields}
    return summaries


def rustc_flags(log, unit):
    """The codegen options and features of the rustc call that compiled
    `unit` ("bin" or "test" of the Worker crate) in a verbose Cargo log,
    without paths or hashes."""
    for line in log.splitlines():
        if "Running `" not in line or f"--crate-name {WORKER.replace('-', '_')} " not in line:
            continue
        arguments = shlex.split(line[line.index("`") + 1:line.rindex("`")])
        if (unit == "test") != ("--test" in arguments) or unit == "bin" and "bin" not in arguments:
            continue
        codegen, features = {}, []
        for flag, value in zip(arguments, arguments[1:]):
            if flag == "-C":
                key, _, setting = value.partition("=")
                if key == "incremental":
                    setting = "on"
                if key not in ("metadata", "extra-filename", "linker"):
                    codegen[key] = setting
            elif flag == "--cfg" and value.startswith("feature="):
                features.append(value.split("=", 1)[1].strip('"'))
        return {"codegenOptions": codegen, "features": sorted(features),
                "absentOptionsMeanRustcDefaults": True}
    raise RuntimeError(f"no rustc call for the Worker {unit} in the build log; was it fresh?")


def cargo_configuration():
    """Whether anything besides the command could set the release profile or
    rustc flags: the workspace manifest and Cargo configuration files."""
    cargo_home = pathlib.Path(os.environ.get("CARGO_HOME", pathlib.Path.home() / ".cargo"))
    configs = [directory / ".cargo" / name for directory in (ROOT, *ROOT.parents) for name in ("config.toml", "config")]
    configs += [cargo_home / "config.toml", cargo_home / "config"]
    return {"workspaceReleaseProfile": "[profile.release]" in (ROOT / "Cargo.toml").read_text(),
            "cargoConfigFiles": sum(path.is_file() for path in configs)}


def build_release_worker(env, target_dir):
    """Build the Worker as the product build does: default configuration,
    release profile, no profile or flag overrides. Its package is cleaned
    first, so the log holds the rustc call that produced this binary."""
    build = {key: value for key, value in env.items()
             if not key.startswith("CARGO_PROFILE_") and key not in BUILD_OVERRIDES}
    build.update({"CARGO_TARGET_DIR": str(target_dir), "CARGO_BUILD_JOBS": "2", "CARGO_NET_OFFLINE": "true",
                  "CARGO_TERM_VERBOSE": "true"})
    command = ["bun", "run", "scripts/build-worker.ts", "--config", "build-configs/default.json", "--release"]
    print("Building the release Worker", flush=True)
    clean = subprocess.run(["cargo", "clean", "--release", "-p", WORKER], cwd=ROOT, env=build, text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    completed = subprocess.run(command, cwd=ROOT, env=build, text=True, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    target_dir.mkdir(parents=True, exist_ok=True)
    (target_dir / "prisena-probe-worker-build.log").write_text(clean.stdout + completed.stdout)
    if clean.returncode or completed.returncode:
        raise RuntimeError((clean.stdout + completed.stdout)[-16000:])
    binary = target_dir / "release" / WORKER
    description = subprocess.check_output([str(binary), "--describe"], text=True)
    described = json.loads(description)
    return binary, {"buildCommand": " ".join(command), "cargoEnvironment": {"CARGO_BUILD_JOBS": "2", "CARGO_NET_OFFLINE": "true"},
                    "profile": "release", "configuration": cargo_configuration(),
                    "rustcFlags": rustc_flags(completed.stdout, "bin"), "bytes": binary.stat().st_size,
                    "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "buildId": described["buildId"],
                    "protocolVersion": described["protocolVersion"], "plugins": [plugin["id"] for plugin in described["plugins"]],
                    "describeSha256": hashlib.sha256(description.encode()).hexdigest()}


def build_harness(env):
    """Rebuild the probe's test harness verbosely, for the rustc flags it was
    compiled with; its package is cleaned first, as the Worker's is."""
    verbose = dict(env, CARGO_TERM_VERBOSE="true")
    clean = subprocess.run(["cargo", "clean", "-p", WORKER], cwd=ROOT, env=verbose, text=True,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    print("Building the test harness", flush=True)
    completed = subprocess.run(["cargo", "test", "-p", WORKER, "--lib", "--locked", "--no-default-features", "--features",
                                FEATURES + ",test-support", "--no-run"], cwd=ROOT, env=verbose, text=True, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    if clean.returncode or completed.returncode:
        raise RuntimeError((clean.stdout + completed.stdout)[-16000:])
    return {"rustcFlags": rustc_flags(completed.stdout, "test")}


def file_facts(path):
    return {"bytes": path.stat().st_size, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}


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
    parser.add_argument("--release-target-dir", type=pathlib.Path, default=ROOT / "target/runtime-probes-release",
                        help="the spawned stage's release Worker build, apart from normal release output")
    parser.add_argument("--executor-threads", nargs="+", type=int, choices=[1, 2, 4], default=[1],
                        help="production Query runtimes measured by the spawned stage; one independent probe process per value")
    parser.add_argument("--cancel-after-ms", type=int, choices=[50, 200], default=200,
                        help="dwell after observing Running before real SQL cancellation; recorded separately")
    parser.add_argument("--resource-pressure-fixture", type=pathlib.Path,
                        help="resources stage: separately generated bounded synthetic Parquet fixture")
    parser.add_argument("--stages", nargs="+", choices=OLD_STAGES + NEW_STAGES + SPAWNED_STAGES, default=OLD_STAGES)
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
               "crates/prisena-format-worker-runtime/src/job.rs", "crates/prisena-default-worker/src/host_policy_probes.rs",
               "crates/prisena-default-worker/src/host_query_tests/spawned_worker.rs", "scripts/build-worker.ts",
               "build-configs/default.json", "crates/prisena-plugin-sdk/src/plugin_support.rs",
               "crates/prisena-default-worker/src/host_resource_probes.rs",
               "crates/prisena-default-worker/src/query_memory.rs",
               "crates/prisena-format-worker-runtime/src/query_resources.rs",
               "crates/prisena-format-worker-runtime/src/query_policy.rs"]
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
              "limitations": [("stages other than spawned/resources are " if any(stage in args.stages for stage in SPAWNED_STAGES) else "") + "in-process tests, not spawned Worker or WKWebView measurements",
                              "RSS only as the test process peak where stated", "OS page cache not flushed",
                              "background machine load not controlled; load average recorded at start and end"]
                             + (["spawned: the Worker is the release binary under the Host's supervision and Seatbelt, but the Host is the test "
                                 "harness at this profile, not the release app; no WKWebView, Tauri Channel or JobEventHub takes part"]
                                if any(stage in args.stages for stage in SPAWNED_STAGES) else []),
              "probes": []}
    if "metadata" in args.stages:
        args.fixture_dir.mkdir(parents=True, exist_ok=True)
        fixtures = dict(env, PRISENA_PROBE_FIXTURE_DIR=str(args.fixture_dir.resolve()))
        output["probes"].append(run_probe("prisena-parquet", "metadata_probes::runtime_probe_metadata_builds", fixtures))
        output["fixtureFiles"] = {path.name: {"bytes": path.stat().st_size, "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
                                  for path in sorted(args.fixture_dir.glob("*.parquet"))}
        output["probes"].append(run_probe("prisena-default-worker", "host_query_tests::metadata_probes::runtime_probe_metadata_queries",
                                          fixtures, FEATURES))
    if any(stage in args.stages for stage in SPAWNED_STAGES):
        if not (args.fixture_dir / "manifest.json").is_file():
            raise RuntimeError("the spawned stage reuses the metadata stage's fixtures; run that stage first")
        offline = dict(env, CARGO_NET_OFFLINE="true", PRISENA_PROBE_FIXTURE_DIR=str(args.fixture_dir.resolve()))
        binary, output["spawnedWorker"] = build_release_worker(env, args.release_target_dir.resolve())
        output["harnessBuild"] = build_harness(offline)
        output["rustcVersion"] = subprocess.check_output(["rustc", "-vV"], cwd=ROOT, text=True).strip().splitlines()
        output["cargoVersion"] = subprocess.check_output(["cargo", "--version"], cwd=ROOT, text=True).strip()
        output["spawnedFixtureFiles"] = {name: file_facts(args.fixture_dir / name)
                                         for name in ("manifest.json", "pages_at_cap.parquet", "representative.parquet")}
        output["spawnedFixtureFiles"]["prisena-demo.parquet"] = file_facts(ROOT / "test-data/prisena-demo.parquet")
        output["executorThreads"] = args.executor_threads
        output["cancelAfterMs"] = args.cancel_after_ms
        if "spawned" in args.stages:
            for threads in args.executor_threads:
                output["probes"].append(run_probe("prisena-default-worker", "host_query_tests::policy_probes::runtime_probe_runtime_policy",
                                                  dict(offline, PRISENA_SMOKE_WORKER=str(binary),
                                                       PRISENA_PROBE_EXECUTOR_THREADS=str(threads),
                                                       PRISENA_PROBE_CANCEL_AFTER_MS=str(args.cancel_after_ms)), FEATURES))
        if "resources" in args.stages:
            if not args.resource_pressure_fixture or not args.resource_pressure_fixture.is_file():
                raise RuntimeError("resources stage needs --resource-pressure-fixture; canonical/old fixtures are not rewritten")
            output["resourcePressureFixture"] = file_facts(args.resource_pressure_fixture)
            output["probes"].append(run_probe("prisena-default-worker", "host_query_tests::resource_probes::runtime_probe_query_resources",
                                              dict(offline, PRISENA_SMOKE_WORKER=str(binary),
                                                   PRISENA_RESOURCE_PRESSURE_FIXTURE=str(args.resource_pressure_fixture.resolve())), FEATURES))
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
        if probe["kind"] == "runtime_policy":
            for mode in probe["modes"]:
                mode["summaries"] = summarize_runs(mode["runs"])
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
