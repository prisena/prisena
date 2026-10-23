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
# The optional checked-data proof reuses these exact application packages.
# This is an allowlist of identities, not permission to resolve newer versions.
CHECKED_DATA = {
    ("axum", "0.8.9"), ("axum-core", "0.5.6"), ("dyn-clone", "1.0.20"),
    ("httpdate", "1.0.3"), ("hyper-timeout", "0.5.2"), ("matchit", "0.8.4"),
    ("multimap", "0.10.1"), ("polars-parquet-format", "0.1.0"),
    ("prettyplease", "0.2.37"), ("prost-build", "0.14.4"),
    ("prost-types", "0.14.4"), ("schemars", "0.8.22"),
    ("schemars_derive", "0.8.22"), ("serde_derive_internals", "0.29.1"),
    ("tonic", "0.14.6"), ("tonic-build", "0.14.6"),
    ("tonic-prost", "0.14.6"), ("tonic-prost-build", "0.14.6"),
} | {(name, "0.1.0") for name in (
    "prisena-capture", "prisena-format-plugin-contract",
    "prisena-format-worker-runtime", "prisena-model", "prisena-parquet-admission",
    "prisena-plugin-sdk", "prisena-query", "prisena-worker-diagnostics",
    # Direct bounded-leaf/official typed-seed differential; no registry addition.
    "prisena-delta", "prisena-json",
)}
FEATURE_EDGES = {
    ("hyper", "1.11.0"): {"httpdate"},
    ("tokio-util", "0.7.19"): {"futures-util"},
    ("tower", "0.5.3"): {"indexmap", "slab", "tokio-util", "tracing"},
}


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
    application = packages(ROOT / "Cargo.lock")
    if set(actual) != set(baseline) | {HARNESS} | CHECKED_DATA:
        raise ValueError("independent package/version set differs from its exact proof allowlist")
    for key in CHECKED_DATA:
        if identity(actual[key]) != identity(application[key]):
            raise ValueError(f"checked-data package differs from root source/checksum: {key}")
    delta_leaf = ("prisena-delta", "0.1.0")
    if actual[delta_leaf] != application[delta_leaf]:
        raise ValueError("typed-seed Delta leaf package/source/dependencies differ from root")
    json_leaf = ("prisena-json", "0.1.0")
    # The root lock includes this package's serde_json dev dependency because it
    # is a workspace test target. Here it is only a normal dependency: exactly
    # that one dev-only edge is absent, with no registry/source change.
    json_manifest = tomllib.loads((ROOT / "crates/prisena-json/Cargo.toml").read_text())
    if json_manifest.get("dependencies", {}) or json_manifest.get("dev-dependencies") != {"serde_json": "1"}:
        raise ValueError("JSON leaf dependency policy changed; revalidate the exact dev-only omission")
    expected_json = dict(application[json_leaf])
    if expected_json.pop("dependencies", []) != ["serde_json"] or actual[json_leaf] != expected_json:
        raise ValueError("typed-seed JSON leaf differs beyond its exact serde_json dev-only omission")
    for key, original in baseline.items():
        selected = actual[key]
        if key == CORE:
            if identity(selected) != (None, None):
                raise ValueError("core must select the exact local snapshot")
            if selected.get("dependencies") != original.get("dependencies"):
                raise ValueError("patched core dependency list differs")
        elif key in FEATURE_EDGES:
            expected = dict(original)
            expected["dependencies"] = sorted(set(original.get("dependencies", [])) | FEATURE_EDGES[key])
            if selected != expected:
                raise ValueError(f"unexpected checked-data feature edges/source/checksum: {key}")
        elif selected != original:
            raise ValueError(f"P1 package/source/checksum/dependencies differ: {key}")
    expected_locals = {CORE, HARNESS, ("prisena-delta-plugin-route-spike", "0.0.0")} | {
        key for key in CHECKED_DATA if application[key].get("source") is None
    }
    if {key for key, package in actual.items() if package.get("source") is None} != expected_locals:
        raise ValueError("unexpected local or unclassified source")
    manifest = tomllib.loads((CHECKS / "Cargo.toml").read_text())
    if manifest["patch"] != {"crates-io": {"deltalake-core": {"path": ".."}}}:
        raise ValueError("only the independent core source patch is permitted")
    if manifest["features"] != {
        "checked-data": ["dep:prisena-plugin-sdk", "dep:prisena-parquet-admission"]
    }:
        raise ValueError("checked-data must remain an explicitly optional proof")
    for name, expected in {
        "prisena-delta": {"path": "../../../crates/prisena-delta", "features": ["checkpoints"]},
        "prisena-plugin-sdk": {"path": "../../../crates/prisena-plugin-sdk", "optional": True},
        "prisena-parquet-admission": {
            "path": "../../../crates/prisena-parquet-admission", "features": ["physical"], "optional": True,
        },
    }.items():
        if manifest["dependencies"].get(name) != expected:
            raise ValueError(f"unexpected checked-data dependency selection: {name}")
    subprocess.run([sys.executable, str(P1 / "check_cohort.py")], check=True)
    registry_count = sum(key != CORE and package.get("source") is not None for key, package in baseline.items())
    print(f"Checked core proof: {registry_count} P1 registry identities unchanged; "
          f"{len(CHECKED_DATA)} exact root proof identities (including Delta/JSON leaf), three fixed feature-edge additions; "
          "local core plus harness/spike; root cohort gate passes")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"cohort verification failed: {error}") from error
