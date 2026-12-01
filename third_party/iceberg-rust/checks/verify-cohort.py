#!/usr/bin/env python3
"""Read-only proof: full P1 graph plus three explicit bridge-local records."""
from pathlib import Path
import tomllib
import json

ROOT = Path(__file__).resolve().parents[3]
CHECKS = Path(__file__).resolve().parent
P1 = ROOT / "spikes/iceberg-plugin-reintroduction"


def packages(path):
    return tomllib.loads(path.read_text())["package"]


def main():
    old = packages(P1 / "Cargo.lock")
    actual = packages(CHECKS / "Cargo.lock")
    reader = {"name": "arrow-avro", "version": "60.2.0", "dependencies": [
        "arrow-array", "arrow-buffer", "arrow-schema", "bytes", "crc", "flate2",
        "indexmap 2.14.0", "rand 0.10.2", "serde", "serde_json", "snap",
        "strum_macros 0.28.0", "uuid", "zstd 0.14.5",
    ]}
    expected = []
    for package in old:
        package = dict(package)
        if package["name"] in {"iceberg", "iceberg-property-macro", "iceberg-datafusion"}:
            package.pop("source")
        elif package["name"] == "iceberg-plugin-reintroduction-spike":
            package["name"] = "prisena-iceberg-checked-source-checks"
            package["dependencies"] = sorted([
                "apache-avro", "prisena-json", "prisena-ocf", *package["dependencies"]
            ])
        elif package["name"] == "arrow-avro":
            # The official core selects the published reader; the checked
            # reader patch replaces exactly this record with the bridge record.
            if (package.pop("source", None), package.pop("checksum", None)) != (
                "registry+https://github.com/rust-lang/crates.io-index",
                "ee843c3d6581309f43323ddb6a6e4a3a5e03b7318874128e3ab6eb6fda631ea3",
            ) or package != reader:
                raise SystemExit("official core's ArrowAvro differs from the exact published reader the patch replaces")
            continue
        expected.append(package)
    expected.extend([
        reader,
        {"name": "prisena-json", "version": "0.1.0"},
        {"name": "prisena-ocf", "version": "0.1.0", "dependencies": [
            "arrow-array", "arrow-avro", "arrow-schema", "flate2", "prisena-json", "serde_json",
        ]},
    ])
    manifest = tomllib.loads((CHECKS / "Cargo.toml").read_text())
    if manifest.get("features") != {
        "default": [], "native-deflate": ["prisena-ocf/complete-native-deflate"]
    }:
        raise SystemExit("bridge feature selection differs from the exact null/native-deflate profile")
    for name, dependency in {
        "prisena-json": {"path": "../../../crates/prisena-json"},
        "prisena-ocf": {"path": "../../../crates/prisena-ocf", "features": ["complete-records"]},
    }.items():
        if manifest["dependencies"].get(name) != dependency:
            raise SystemExit(f"bridge direct edge differs: {name}")
    if manifest["patch"].get("crates-io") != {
        "arrow-avro": {"path": "../../arrow-avro"}
    }:
        raise SystemExit("checked ArrowAvro patch differs from its one exact inventoried path")
    key = lambda p: (p["name"], p["version"], p.get("source", ""))
    if sorted(actual, key=key) != sorted(expected, key=key):
        before = {key(p): p for p in expected}
        after = {key(p): p for p in actual}
        differences = {
            "missing": [before[k] for k in sorted(before.keys() - after.keys())],
            "added": [after[k] for k in sorted(after.keys() - before.keys())],
            "changed": [
                {"identity": k, "expected": before[k], "actual": after[k]}
                for k in sorted(before.keys() & after.keys()) if before[k] != after[k]
            ],
        }
        raise SystemExit("complete lock graph differs from exact P1 identities/edges plus explicit source patches and three bridge-local records:\n" + json.dumps(differences, indent=2))
    application = {key(p): p for p in packages(ROOT / "Cargo.lock")}
    # This one named/versioned inventoried checked reader is authenticated by
    # verify-source.py and the real Complete source/artifact gate separately.
    # Every original engine record and dependency edge remains in full equality.
    engine = [p for p in actual if (
        p["name"].startswith(("datafusion", "arrow")) or p["name"] == "parquet"
    ) and p["name"] != "arrow-avro"]
    if len(engine) != 47:
        raise SystemExit("original P1 engine package count differs")
    for p in engine:
        if key(p) not in application or p.get("checksum") != application[key(p)].get("checksum"):
            raise SystemExit(f"engine cohort differs: {key(p)}")
    for name in ("iceberg", "iceberg-property-macro", "iceberg-datafusion"):
        found = [p for p in actual if p["name"] == name]
        if len(found) != 1 or "source" in found[0]:
            raise SystemExit(f"source replacement missing or duplicated: {name}")
    avro = [p for p in actual if p["name"] == "apache-avro"]
    if len(avro) != 1 or (avro[0]["version"], avro[0]["checksum"]) != (
        "0.22.0", "312c1ea69e5fe9966e0029fb95aca8790100b85aff4f0d3b00a9337c74069a9c"
    ):
        raise SystemExit("Apache Avro oracle identity differs")
    print(f"Iceberg checked-source proof: complete P1 graph preserved; {len(engine)} exact application engine packages; only core/property-macro/provider sources and the core's published ArrowAvro replaced; exact checked reader/OCF/JSON bridge records added")


if __name__ == "__main__":
    main()
