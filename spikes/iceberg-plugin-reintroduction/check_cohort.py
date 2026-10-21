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
        "rev=5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3#"
        "5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3",
    ),
    "iceberg-datafusion": (
        "0.12.0",
        "git+https://github.com/apache/datafusion-iceberg?"
        "rev=b641e5ebe9e92967499ae7e440ba10d7797712df#"
        "b641e5ebe9e92967499ae7e440ba10d7797712df",
    ),
}


def packages(path: Path) -> list[dict]:
    return tomllib.loads(path.read_text())["package"]


def engine(name: str) -> bool:
    return (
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
            expected = "55.1.0" if name.startswith("datafusion") else "59.3.0"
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
