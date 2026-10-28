#!/usr/bin/env python3
"""Verify an opaque published archive and this complete maintained source tree."""
from __future__ import annotations

import argparse
import difflib
import hashlib
import json
from pathlib import Path, PurePosixPath
import stat
import tarfile

ARCHIVE_BYTES = 516135
ARCHIVE_SHA = "88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09"
CONTROL_FILES = {"source-inventory.json", "checked-client.patch"}


def fail(code: str) -> None:
    raise SystemExit(code)


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def entry(data: bytes, mode: int) -> dict[str, object]:
    return {"sha256": digest(data), "bytes": len(data), "mode": f"{mode:04o}"}


def read_archive(path: Path) -> dict[str, tuple[bytes, int]]:
    raw = path.read_bytes()
    if len(raw) != ARCHIVE_BYTES or digest(raw) != ARCHIVE_SHA:
        fail("archive-identity")
    original: dict[str, tuple[bytes, int]] = {}
    total = 0
    with tarfile.open(path, "r:gz") as archive:
        for member in archive.getmembers():
            if not member.isfile() or not member.name.startswith("krb5-1.0.0/"):
                fail("archive-entry-kind")
            relative = PurePosixPath(member.name).relative_to("krb5-1.0.0")
            if not relative.parts or ".." in relative.parts or relative.is_absolute():
                fail("archive-entry-path")
            key = relative.as_posix()
            if key in original or member.size > 16 * 1024 * 1024:
                fail("archive-entry-bound")
            total += member.size
            if total > 32 * 1024 * 1024:
                fail("archive-total-bound")
            source = archive.extractfile(member)
            if source is None:
                fail("archive-entry-read")
            data = source.read()
            if len(data) != member.size:
                fail("archive-entry-length")
            original[key] = (data, member.mode & 0o777)
    if len(original) != 143:
        fail("archive-entry-count")
    return original


def make_patch(original: dict[str, tuple[bytes, int]], maintained: dict[str, bytes]) -> bytes:
    chunks: list[str] = []
    for name in sorted(set(original) | set(maintained)):
        if name in CONTROL_FILES:
            continue
        old = original.get(name, (b"", 0))[0]
        new = maintained.get(name, b"")
        if old == new:
            continue
        # All changed/added files are text; opaque original binary files must
        # remain byte-identical. No archived test or fixture is executed.
        try:
            old_lines = old.decode("utf-8").splitlines(keepends=True)
            new_lines = new.decode("utf-8").splitlines(keepends=True)
        except UnicodeDecodeError:
            fail("patch-binary-change")
        if any(line and not line.endswith("\n") for line in old_lines + new_lines):
            fail("patch-missing-final-newline")
        chunks.extend(difflib.unified_diff(
            old_lines, new_lines,
            fromfile=f"a/{name}" if name in original else "/dev/null",
            tofile=f"b/{name}" if name in maintained else "/dev/null",
        ))
    return "".join(chunks).encode("utf-8")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--archive", required=True, type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    inventory_path = root / "source-inventory.json"
    if inventory_path.stat().st_size > 1024 * 1024:
        fail("inventory-bound")
    inventory = json.loads(inventory_path.read_text())
    if inventory["schema"] != "prisena-krb5-source-inventory-v1":
        fail("inventory-schema")
    original = read_archive(args.archive)
    if set(inventory["published"]) != set(original):
        fail("inventory-original-paths")
    expected = set(original) | set(inventory["added"]) | CONTROL_FILES
    actual: dict[str, bytes] = {}
    for path in root.rglob("*"):
        if path.is_symlink():
            fail("current-symlink")
        if path.is_dir():
            continue
        if not path.is_file():
            fail("current-entry-kind")
        name = path.relative_to(root).as_posix()
        if name not in expected or path.stat().st_size > 16 * 1024 * 1024:
            fail("current-entry-bound-or-path")
        data = path.read_bytes()
        actual[name] = data
        if name in CONTROL_FILES:
            continue
        checked = entry(data, stat.S_IMODE(path.stat().st_mode))
        if name in original:
            upstream = entry(*original[name])
            if inventory["published"][name] != {"original": upstream, "maintained": checked}:
                fail("published-entry-identity")
        elif inventory["added"][name] != checked:
            fail("added-entry-identity")
    if set(actual) != expected:
        fail("current-complete-paths")
    if actual["Cargo.toml.upstream"] != original["Cargo.toml"][0]:
        fail("published-manifest-copy")
    if actual["Cargo.toml.orig"] != original["Cargo.toml.orig"][0]:
        fail("original-manifest-preservation")
    expected_patch = make_patch(original, actual)
    if actual["checked-client.patch"] != expected_patch:
        fail("exact-patch")
    if inventory["patch"] != entry(expected_patch, 0o644):
        fail("patch-identity")
    print(json.dumps({
        "schema": "prisena-krb5-source-check-v1", "passed": True,
        "archiveSha256": ARCHIVE_SHA, "publishedFiles": len(original),
        "addedFiles": len(inventory["added"]),
        "changedPublishedFiles": sum(value["original"] != value["maintained"]
                                     for value in inventory["published"].values()),
        "patchSha256": digest(expected_patch),
    }, sort_keys=True))


if __name__ == "__main__":
    main()
