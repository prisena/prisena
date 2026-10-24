#!/usr/bin/env python3
"""Verify the complete published core snapshot and its exact read-context patch.

This checker performs no network access, extraction, builds or source changes.
It excludes the independent checks/ workspace from the snapshot inventory.
"""
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import tarfile

PACKAGE = "deltalake-core-1.1.2"
ARCHIVE_SHA256 = "dbbe04f5de2041c60621db9c6ea1d12dcfe836f61d4c23c19c8dffc9e1d34d5c"
PUBLISHED_FILES = 4036
PUBLISHED_BYTES = 18019405
PATCHED = {
    "src/delta_datafusion/mod.rs",
    "src/delta_datafusion/table_provider.rs",
    "src/delta_datafusion/table_provider/next/mod.rs",
    "src/delta_datafusion/table_provider/next/scan/exec.rs",
    "src/delta_datafusion/table_provider/next/scan/mod.rs",
    "src/delta_datafusion/table_provider/next/scan/plan.rs",
    "src/delta_datafusion/table_provider/next/scan/replay.rs",
    "src/delta_datafusion/table_provider/next/scan/runtime_filter.rs",
    "src/kernel/mod.rs",
    "src/kernel/models/actions.rs",
    "src/kernel/snapshot/iterators.rs",
    "src/kernel/snapshot/iterators/scan_row.rs",
    "src/kernel/snapshot/mod.rs",
    "src/kernel/snapshot/scan.rs",
    "src/kernel/snapshot/serde.rs",
    "src/kernel/snapshot/stream.rs",
}
ADDED = {
    "src/delta_datafusion/native_layout.rs",
    "src/delta_datafusion/native_layout_datafusion.rs",
    "src/delta_datafusion/native_layout_foreign.rs",
    "src/delta_datafusion/native_layout_transport.rs",
    "src/delta_datafusion/read_context.rs",
    "src/kernel/snapshot/reconciled.rs",
}
EXTRA = {"README.prisena.md", "source-inventory.json", "read-context.patch", "verify-source.py"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def snapshot_paths(root):
    paths = set()
    for top in root.iterdir():
        if top.name == "checks":
            if top.is_symlink() or not top.is_dir():
                raise ValueError("checks must be an independent ordinary directory")
            continue
        entries = [top] if not top.is_dir() else [top, *top.rglob("*")]
        for entry in entries:
            if entry.is_symlink():
                raise ValueError(f"snapshot symlink: {entry.relative_to(root)}")
            if entry.is_file():
                paths.add(entry.relative_to(root).as_posix())
            elif not entry.is_dir():
                raise ValueError(f"non-regular snapshot entry: {entry.relative_to(root)}")
    return paths


def verify(archive, root):
    if digest(archive.read_bytes()) != ARCHIVE_SHA256:
        raise ValueError("published archive SHA-256 mismatch")
    with tarfile.open(archive, "r:gz") as tar:
        upstream = {}
        for entry in tar:
            path = Path(entry.name)
            if not (entry.isfile() or entry.isdir()) or path.parts[0] != PACKAGE or ".." in path.parts:
                raise ValueError("unexpected archive entry")
            if not entry.isfile():
                continue
            name = path.relative_to(PACKAGE).as_posix()
            if name in upstream:
                raise ValueError("duplicate archive file")
            upstream[name] = tar.extractfile(entry).read()
    if len(upstream) != PUBLISHED_FILES or sum(map(len, upstream.values())) != PUBLISHED_BYTES:
        raise ValueError("published inventory extent mismatch")
    actual = snapshot_paths(root)
    if actual != set(upstream) | ADDED | EXTRA:
        raise ValueError(f"unexpected snapshot files: {sorted(actual ^ (set(upstream) | ADDED | EXTRA))}")
    inventory = json.loads((root / "source-inventory.json").read_text())
    if set(inventory) != set(upstream) | ADDED:
        raise ValueError("inventory file set differs")
    changed, patch = set(), []
    for name in sorted(set(upstream) | ADDED):
        original = upstream.get(name)
        current = (root / name).read_bytes()
        expected = {"upstream": digest(original) if original is not None else None, "checked": digest(current)}
        if inventory[name] != expected:
            raise ValueError(f"inventory checksum mismatch: {name}")
        if original != current:
            changed.add(name)
            patch.extend(difflib.unified_diff(
                (original or b"").decode().splitlines(keepends=True),
                current.decode().splitlines(keepends=True),
                fromfile=f"a/{name}", tofile=f"b/{name}",
            ))
    if changed != PATCHED | ADDED:
        raise ValueError(f"unexpected patch surface: {sorted(changed)}")
    if "".join(patch) != (root / "read-context.patch").read_text():
        raise ValueError("read-context.patch differs from exact source delta")
    print(f"Verified {PACKAGE}: {len(upstream)} published files/{PUBLISHED_BYTES} bytes; {len(PATCHED)} patched files and {len(ADDED)} new source file")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path)
    args = parser.parse_args()
    archive = args.archive
    if archive is None:
        candidates = sorted((Path.home() / ".cargo/registry/cache").glob(f"*/{PACKAGE}.crate"))
        if not candidates:
            parser.error("provide --archive PATH to the exact published .crate")
        archive = candidates[0]
    try:
        verify(archive, Path(__file__).resolve().parent)
    except (ValueError, OSError, tarfile.TarError, UnicodeError) as error:
        parser.exit(1, f"source verification failed: {error}\n")


if __name__ == "__main__":
    main()
