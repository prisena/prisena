#!/usr/bin/env python3
"""Check exact published pins and the probe's shared application cohort."""

import json
from pathlib import Path
import tomllib


ROOT = Path(__file__).resolve().parents[2]
PROBE = Path(__file__).resolve().parent
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
NEW_ENGINE_HELPERS = {
    "datafusion-proto", "datafusion-proto-common", "datafusion-proto-models"
}


def engine(name: str) -> bool:
    return (
        name == "datafusion" or name.startswith("datafusion-")
        or name == "arrow" or name.startswith("arrow-")
        or name in {"parquet", "object_store"}
    )


def identity(package: dict) -> tuple:
    return tuple(package.get(key) for key in ("version", "source", "checksum"))


def main() -> None:
    application = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
    proof = tomllib.loads((PROBE / "Cargo.lock").read_text())["package"]
    current = {}
    for package in application:
        if engine(package["name"]):
            if package["name"] in current:
                raise SystemExit(f"duplicate application engine: {package['name']}")
            current[package["name"]] = identity(package)
    seen = set()
    new_helpers = set()
    for package in proof:
        name = package["name"]
        if package.get("source", REGISTRY) != REGISTRY:
            raise SystemExit(f"non-registry package in published proof: {name}")
        if not engine(name):
            continue
        if name in seen:
            raise SystemExit(f"duplicate engine package: {name}")
        seen.add(name)
        version = "55.1.0" if name.startswith("datafusion") else "0.13.2" if name == "object_store" else "59.3.0"
        if package["version"] != version or package.get("source") != REGISTRY:
            raise SystemExit(f"engine version/source mismatch: {name}")
        if name in current:
            if identity(package) != current[name]:
                raise SystemExit(f"application engine checksum/source differs: {name}")
        elif name in NEW_ENGINE_HELPERS:
            new_helpers.add(name)
        else:
            raise SystemExit(f"unexpected new engine package: {name}")
    if new_helpers != NEW_ENGINE_HELPERS or not {
        "datafusion", "arrow", "arrow-array", "arrow-schema", "parquet", "object_store"
    }.issubset(seen):
        raise SystemExit("missing required engine anchor/helper package")
    expected = json.loads((PROBE / "dependency-identity.json").read_text())
    if set(expected) != NEW_ENGINE_HELPERS | {
        "deltalake", "deltalake-core", "deltalake-derive", "buoyant_kernel",
        "buoyant_kernel_engine", "buoyant_kernel_derive"
    }:
        raise SystemExit("published dependency identity set differs")
    for name, pin in expected.items():
        found = [package for package in proof if package["name"] == name]
        if len(found) != 1 or identity(found[0]) != identity(pin):
            raise SystemExit(f"published dependency identity differs: {name}")
    print(f"Delta proof: {len(seen - new_helpers)} shared packages retain application source/checksum; 3 exact helpers; published pins exact")


if __name__ == "__main__":
    main()
