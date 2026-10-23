#!/usr/bin/env python3
"""Read-only lock proof: exact P1 graph plus the inventoried local sources."""
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[3]
CHECKS = Path(__file__).resolve().parent
P1 = ROOT / "spikes/iceberg-plugin-reintroduction"


def packages(path):
    return tomllib.loads(path.read_text())["package"]


def main():
    old = packages(P1 / "Cargo.lock")
    actual = packages(CHECKS / "Cargo.lock")
    expected = []
    for package in old:
        package = dict(package)
        if package["name"] in {"iceberg", "iceberg-property-macro", "iceberg-datafusion"}:
            package.pop("source")
        elif package["name"] == "iceberg-plugin-reintroduction-spike":
            package["name"] = "prisena-iceberg-checked-source-checks"
            package["dependencies"] = ["apache-avro", *package["dependencies"]]
        expected.append(package)
    key = lambda p: (p["name"], p["version"], p.get("source", ""))
    if sorted(actual, key=key) != sorted(expected, key=key):
        raise SystemExit("complete lock graph differs from exact P1 identities/edges plus explicit source patches")
    application = {key(p): p for p in packages(ROOT / "Cargo.lock")}
    engine = [p for p in actual if p["name"].startswith(("datafusion", "arrow")) or p["name"] == "parquet"]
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
    print(f"Iceberg checked-source proof: complete P1 graph preserved; {len(engine)} exact application engine packages; only core/property-macro/provider sources replaced")


if __name__ == "__main__":
    main()
