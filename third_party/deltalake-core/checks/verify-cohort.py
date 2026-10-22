#!/usr/bin/env python3
"""Check the independent patched core graph without changing either lock."""
from pathlib import Path
import subprocess
import sys
import tomllib

CHECKS = Path(__file__).resolve().parent
ROOT = CHECKS.parents[2]
P1 = ROOT / "spikes/delta-plugin-reintroduction"
CORE = ("deltalake-core", "1.1.2")
HARNESS = ("prisena-delta-provider-read-context-checks", "0.0.0")


def packages(path):
    result = {}
    for package in tomllib.loads(path.read_text())["package"]:
        key = package["name"], package["version"]
        if key in result:
            raise ValueError(f"duplicate package identity: {key}")
        result[key] = package
    return result


def identity(package):
    return package.get("source"), package.get("checksum")


def main():
    baseline = packages(P1 / "Cargo.lock")
    actual = packages(CHECKS / "Cargo.lock")
    if set(actual) != set(baseline) | {HARNESS}:
        raise ValueError("independent package/version set differs from P1 plus harness")
    for key, original in baseline.items():
        selected = actual[key]
        if key == CORE:
            if identity(selected) != (None, None):
                raise ValueError("core must select the exact local snapshot")
            if selected.get("dependencies") != original.get("dependencies"):
                raise ValueError("patched core dependency list differs")
        elif selected != original:
            raise ValueError(f"P1 package/source/checksum/dependencies differ: {key}")
    expected_locals = {CORE, HARNESS, ("prisena-delta-plugin-route-spike", "0.0.0")}
    if {key for key, package in actual.items() if package.get("source") is None} != expected_locals:
        raise ValueError("unexpected local or unclassified source")
    manifest = tomllib.loads((CHECKS / "Cargo.toml").read_text())
    if manifest["patch"] != {"crates-io": {"deltalake-core": {"path": ".."}}}:
        raise ValueError("only the independent core source patch is permitted")
    subprocess.run([sys.executable, str(P1 / "check_cohort.py")], check=True)
    registry_count = sum(key != CORE and package.get("source") is not None for key, package in baseline.items())
    print(f"Checked core proof: {registry_count} P1 registry identities unchanged; core path plus one local harness; root cohort gate passes")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"cohort verification failed: {error}") from error
