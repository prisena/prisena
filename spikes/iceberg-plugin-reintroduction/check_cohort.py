#!/usr/bin/env python3
"""Verify this proof's locked engine family against the current application."""

from pathlib import Path
import tomllib


ROOT = Path(__file__).resolve().parents[2]
PROBE = Path(__file__).resolve().parent
EXPECTED = {
    "iceberg": (
        "0.10.1",
        "git+https://github.com/apache/iceberg-rust?"
        "rev=90e454aa51863afd0ad70dd92cf0a2aed1995e07#"
        "90e454aa51863afd0ad70dd92cf0a2aed1995e07",
    ),
    "iceberg-datafusion": (
        "0.12.0",
        "git+https://github.com/apache/datafusion-iceberg?"
        "rev=ef8b51f958f66cd62ca939cb9fe4328e6abdbfac#"
        "ef8b51f958f66cd62ca939cb9fe4328e6abdbfac",
    ),
    # The official core uses the published reader. The application replaces
    # it with its inventoried checked copy of this version (ADR-0187), so it
    # is pinned here rather than matched against the application lock.
    "arrow-avro": (
        "60.2.0",
        "registry+https://github.com/rust-lang/crates.io-index",
    ),
}


def packages(path: Path) -> list[dict]:
    return tomllib.loads(path.read_text())["package"]


def engine(name: str) -> bool:
    return name != "arrow-avro" and (
        name == "datafusion"
        or name.startswith("datafusion-")
        or name == "arrow"
        or name.startswith("arrow-")
        or name == "parquet"
    )


def main() -> None:
    application = {
        (package["name"], package["version"], package.get("source"))
        for package in packages(ROOT / "Cargo.lock")
        if engine(package["name"])
    }
    proof = packages(PROBE / "Cargo.lock")
    checked = 0
    for package in proof:
        name = package["name"]
        if engine(name):
            expected = "56.0.0" if name.startswith("datafusion") else "60.2.0"
            actual = (name, package["version"], package.get("source"))
            if package["version"] != expected or actual not in application:
                raise SystemExit(f"unadmitted engine cohort: {actual}")
            checked += 1
    for name, expected in EXPECTED.items():
        found = [package for package in proof if package["name"] == name]
        if len(found) != 1 or (found[0]["version"], found[0].get("source")) != expected:
            raise SystemExit(f"immutable official source mismatch: {name}")
    if checked == 0:
        raise SystemExit("engine cohort absent")
    print(f"Iceberg proof: {checked} engine packages match the application cohort; official sources exact")


if __name__ == "__main__":
    main()
