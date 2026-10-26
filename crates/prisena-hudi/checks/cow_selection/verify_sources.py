#!/usr/bin/env python3
"""Hash every current Hudi/JSON crate input; never consult historical Git source."""
import argparse
import hashlib
import json
from pathlib import Path

ROOTS = ("crates/prisena-hudi", "crates/prisena-json")
ROOT_FILES = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml")
RECORD = "crates/prisena-hudi/checks/cow_selection/SOURCE_PROVENANCE.json"


def verify(repo):
    record = json.loads((repo / RECORD).read_text())
    assert record["schema"] == "prisena-hudi-cow-current-source-v1"
    assert record["sourceRoots"] == list(ROOTS)
    assert record["rootFiles"] == list(ROOT_FILES)
    paths = set(ROOT_FILES)
    for directory in ROOTS:
        for path in (repo / directory).rglob("*"):
            assert not path.is_symlink(), f"source symlink: {path}"
            if path.is_file() and path.relative_to(repo).as_posix() != RECORD:
                paths.add(path.relative_to(repo).as_posix())
    expected = {entry["path"]: entry["sha256"] for entry in record["sourceFiles"]}
    assert len(expected) == len(record["sourceFiles"]), "duplicate source record"
    assert paths == set(expected), f"current source inventory drift: {sorted(paths ^ set(expected))}"
    for name in sorted(paths):
        actual = hashlib.sha256((repo / name).read_bytes()).hexdigest()
        assert actual == expected[name], f"current source hash mismatch: {name}"
    return len(paths)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quiet", action="store_true")
    args = parser.parse_args()
    repo = Path(__file__).resolve().parents[4]
    count = verify(repo)
    if not args.quiet:
        print(f"PASS CURRENT: {count} exact current Hudi/JSON source, fixture, verifier and build inputs; no historical fallback")


if __name__ == "__main__":
    main()
