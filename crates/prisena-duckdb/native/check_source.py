#!/usr/bin/env python3
"""Verify the exact cached published source and our small metadata ABI inputs.

No network, extraction, source mutation, compilation or ambient library lookup.
The application lock and actual native build/cohort remain separate gates.
"""
import argparse
import hashlib
import json
import os
import tarfile
from pathlib import Path

SYS = "libduckdb-sys-1.20000.0"
EXPECTED = {
    "crate": "ac1dcdcfde48e11bbd46112ed3b0423acd8c644413b3891e7be8104edce7fdda",
    "duckdb.tar.gz": "4f156c0bddcbfc9c35aa423c07f1d770ce20cd90c33fdc5da7f1d1d81a22b3f3",
    "LICENSE": "e00a318e49c9ff90254194864b2b695efc04c0384a8682c93ef51518e77ff5ea",
}


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            result.update(chunk)
    return result.hexdigest()


def only(paths, subject):
    paths = list(paths)
    if len(paths) != 1:
        raise ValueError(f"expected one {subject}; found {len(paths)}")
    return paths[0]


def verify_tree(archive, destination, prefix, extra_files=()):
    expected = set()
    with tarfile.open(archive, "r:gz") as packed:
        for member in packed:
            if member.isdir():
                continue
            if not member.isfile() or not member.name.startswith(prefix):
                raise ValueError(f"unexpected published archive entry: {member.name}")
            relative = Path(member.name.removeprefix(prefix))
            if relative.is_absolute() or ".." in relative.parts:
                raise ValueError("unsafe archive-relative source name")
            expected.add(relative.as_posix())
            actual = destination / relative
            if actual.is_symlink() or not actual.is_file():
                raise ValueError(f"missing/nonregular source entry: {relative}")
            with packed.extractfile(member) as stream:
                checksum = hashlib.file_digest(stream, "sha256").hexdigest()
            if digest(actual) != checksum or bool(actual.stat().st_mode & 0o111) != bool(member.mode & 0o111):
                raise ValueError(f"published source bytes/executable mode changed: {relative}")
    actual = {path.relative_to(destination).as_posix() for path in destination.rglob("*") if path.is_file() or path.is_symlink()}
    if actual - expected - set(extra_files) or expected - actual:
        raise ValueError("published source file inventory changed")
    return len(expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cargo-home", type=Path, default=Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")))
    parser.add_argument("--build-root", type=Path, help="optional exact OUT_DIR/duckdb source tree, never a library search path")
    args = parser.parse_args()
    native = Path(__file__).resolve().parent
    leaf = native.parent
    inventory = json.loads((native / "source-inventory.json").read_text())
    for relative, expected in inventory["owned_inputs"].items():
        if digest(leaf / relative) != expected:
            raise ValueError(f"owned metadata bridge input changed: {relative}")
    source = only((args.cargo_home / "registry" / "src").glob(f"*/{SYS}"), "published sys source")
    archive = only((args.cargo_home / "registry" / "cache").glob(f"*/{SYS}.crate"), "published sys archive")
    observed = {"crate": digest(archive)}
    for name in ("duckdb.tar.gz", "LICENSE"):
        observed[name] = digest(source / name)
    if observed != EXPECTED:
        raise ValueError(f"published source identity mismatch: {observed}")
    sys_entries = verify_tree(archive, source, f"{SYS}/", (".cargo-ok", ".cargo-checksum.json"))
    core_entries = None
    if args.build_root:
        core_entries = verify_tree(source / "duckdb.tar.gz", args.build_root, "duckdb/")
    release = (source / ".duckdb-release").read_text().strip()
    marker = dict(line.split("=", 1) for line in release.splitlines() if line.startswith("DUCKDB_RELEASE_"))
    if marker != {"DUCKDB_RELEASE_COMMIT": "d54cbbe3df17e8e5ce68312f483b4155836112aa", "DUCKDB_RELEASE_URL": "https://install.duckdb.org/v2.0.0", "DUCKDB_RELEASE_VERSION": "v2.0.0"}:
        raise ValueError("native release marker changed")
    print(json.dumps({"verified": True, "sys": SYS, "sys_file_entries": sys_entries, "build_core_file_entries": core_entries, "published": observed, "owned_inputs": inventory["owned_inputs"]}, sort_keys=True))


if __name__ == "__main__":
    main()
