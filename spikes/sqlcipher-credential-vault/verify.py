#!/usr/bin/env python3
"""Run the synthetic matrix, retaining only safe reports and ignored build logs."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import signal
import subprocess
import sys
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(command, env, timeout, cwd):
    child = subprocess.Popen(command, cwd=cwd, env=env, text=True,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             start_new_session=True)
    try:
        stdout, stderr = child.communicate(timeout=timeout)
        return child.returncode, stdout, stderr
    except subprocess.TimeoutExpired:
        # This helper is macOS-only; also reap any parked crash-test descendants.
        os.killpg(child.pid, signal.SIGKILL)
        child.communicate()
        raise RuntimeError("verification subprocess exceeded its deadline")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lane", choices=["bundled", "upstream"])
    args = parser.parse_args()
    if platform.system() != "Darwin":
        raise RuntimeError("This runner records macOS evidence only")
    root = Path(__file__).resolve().parent
    artifacts = root / "artifacts"
    results = root / "results"
    artifacts.mkdir(exist_ok=True)
    results.mkdir(exist_ok=True)
    env = os.environ.copy()
    # Use one selected Xcode toolchain; an ambient CLT SDK can be newer than
    # its linker understands. This does not alter xcode-select or user settings.
    env.pop("SDKROOT", None)
    env["SDKROOT"] = subprocess.check_output(
        ["/usr/bin/xcrun", "--sdk", "macosx", "--show-sdk-path"], env=env, text=True).strip()
    # Avoid accidental replacement of the selected engine/provider/build graph.
    for key in list(env):
        if (key.startswith(("SQLCIPHER_", "SQLITE3_", "LIBSQLITE3_", "OPENSSL_"))
                or key == "CARGO_TARGET_DIR"):
            env.pop(key)
    if args.lane == "upstream":
        receipt = json.loads((root / "target/upstream/build-receipt.json").read_text())
        env.update(receipt["cargo_environment"])
        expected = "4.19.0"
    else:
        receipt = None
        expected = "4.14.0"
    started = time.monotonic()
    code, stdout, stderr = run(
        ["cargo", "build", "--release", "--locked", "--offline"], env, 300, root)
    build_seconds = time.monotonic() - started
    (artifacts / f"{args.lane}.build.log").write_text(stdout + stderr)
    if code:
        raise RuntimeError("isolated build failed; inspect the lane build log")
    binary = root / "target/release/prisena-sqlcipher-credential-spike"
    code, stdout, stderr = run([str(binary), expected], env, 60, root)
    (artifacts / f"{args.lane}.runtime.log").write_text(stderr)
    try:
        matrix = json.loads(stdout)
    except json.JSONDecodeError:
        raise RuntimeError("matrix did not produce a report; inspect runtime log") from None
    unit_code, unit_stdout, unit_stderr = run(
        ["cargo", "test", "--release", "--locked", "--offline"], env, 300, root)
    (artifacts / f"{args.lane}.tests.log").write_text(unit_stdout + unit_stderr)
    _, _, signing = run(["codesign", "-dv", "--verbose=4", str(binary)], env, 15, root)
    _, libraries, _ = run(["otool", "-L", str(binary)], env, 15, root)
    _, rust_version, _ = run(["rustc", "--version"], env, 15, root)
    _, cpu, _ = run(["sysctl", "-n", "machdep.cpu.brand_string"], env, 15, root)
    report = {
        "recorded_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "lane": args.lane, "matrix_exit_code": code, "unit_tests_exit_code": unit_code,
        "machine": {"os": platform.system(), "os_version": platform.mac_ver()[0],
                    "arch": platform.machine(), "cpu": cpu.strip(), "rust": rust_version.strip()},
        "build_wall_seconds_with_existing_cache": build_seconds,
        "executable_bytes": binary.stat().st_size,
        "executable_sha256": digest(binary),
        "signing": [line for line in signing.splitlines()
                    if line.startswith(("Signature=", "TeamIdentifier=", "Info.plist="))],
        "dynamic_libraries": [line.strip() for line in libraries.splitlines()[1:]],
        "source_sha256": {name: digest(root / name) for name in
                          ["Cargo.toml", "Cargo.lock", "src/main.rs", "src/lib.rs", "verify.py", "build_upstream.py"]},
        "matrix": matrix,
    }
    if receipt:
        report["upstream_source"] = {key: receipt[key] for key in
            ["source_url", "source_tag", "source_git_commit", "archive_sha256", "sqlite_baseline",
             "sqlite_source_manifest", "amalgamation_sha256", "library_sha256", "openssl_version",
             "openssl_library_sha256", "macos_deployment_target"]}
    destination = results / f"{args.lane}-macos-arm64.json"
    destination.write_text(json.dumps(report, indent=2) + "\n")
    failed = [case["case"] for case in matrix["cases"] if not case["passed"]]
    print(json.dumps({"report": str(destination), "matrix_passed": matrix["passed"],
                      "case_count": len(matrix["cases"]), "failed_cases": failed,
                      "unit_tests_exit_code": unit_code}, indent=2))
    return 0 if code == 0 and unit_code == 0 and matrix["passed"] else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, OSError, ValueError) as error:
        print(str(error), file=sys.stderr)
        sys.exit(2)
