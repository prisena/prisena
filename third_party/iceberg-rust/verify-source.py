#!/usr/bin/env python3
"""Verify both complete official Git archives and the exact checked-source patches.

Read-only: no network, Git writes, extraction, builds, or cache modification.
Archives are ordinary `git archive --format=tar <exact revision>` outputs.
Only the separate checks/ workspace is outside the upstream source inventory.
"""
import argparse
import difflib
import hashlib
import json
import os
from pathlib import Path
import tarfile

ROOT = Path(__file__).resolve().parent
SOURCES = {
    "iceberg-rust": {
        "revision": "90e454aa51863afd0ad70dd92cf0a2aed1995e07",
        "archive": "21a68ef95b8fa5845b394558ffba454cd36bcb038c1fddb0046da990640dd169",
        "files": 475, "bytes": 8606866,
        "patched": {
            "crates/iceberg/src/error.rs",
            "crates/iceberg/src/io/file_io.rs",
            "crates/iceberg/src/io/object_cache.rs",
            "crates/iceberg/src/arrow/reader/file_reader.rs",
            "crates/iceberg/src/arrow/record_batch_transformer.rs",
            "crates/iceberg/src/arrow/caching_delete_file_loader.rs",
            "crates/iceberg/src/arrow/delete_file_loader.rs",
            "crates/iceberg/src/arrow/delete_filter.rs",
            "crates/iceberg/src/arrow/reader/mod.rs",
            "crates/iceberg/src/arrow/reader/pipeline.rs",
            "crates/iceberg/src/delete_file_index.rs",
            "crates/iceberg/src/delete_vector.rs",
            "crates/iceberg/src/arrow/scan_metrics.rs",
            "crates/iceberg/src/scan/context.rs",
            "crates/iceberg/src/scan/cache.rs",
            "crates/iceberg/src/scan/mod.rs",
            "crates/iceberg/src/expr/accessor.rs",
            "crates/iceberg/src/expr/visitors/expression_evaluator.rs",
            "crates/iceberg/src/spec/datatypes.rs",
            "crates/iceberg/src/spec/geospatial.rs",
            "crates/iceberg/src/spec/manifest/_serde.rs",
            "crates/iceberg/src/spec/manifest/mod.rs",
            "crates/iceberg/src/spec/manifest/data_file.rs",
            "crates/iceberg/src/spec/manifest/reader.rs",
            "crates/iceberg/src/spec/manifest_list/mod.rs",
            "crates/iceberg/src/spec/manifest_list/_serde.rs",
            "crates/iceberg/src/spec/partition.rs",
            "crates/iceberg/src/spec/schema/mod.rs",
            "crates/iceberg/src/spec/table_metadata.rs",
            "crates/iceberg/src/table.rs",
            "crates/iceberg/src/spec/values/map.rs",
            "crates/iceberg/src/spec/values/serde.rs",
            "crates/iceberg/src/spec/values/struct_value.rs",
        },
        "added": {
            "crates/iceberg/src/arrow/reader/checked.rs",
            "crates/iceberg/src/scan/metadata_reader.rs",
            "crates/iceberg/src/spec/manifest/checked_records.rs",
            "crates/iceberg/src/spec/manifest/checked_records/requested_layouts.rs",
            "crates/iceberg/src/spec/manifest/checked_records/retained_storage.rs",
        },
    },
    "datafusion-iceberg": {
        "revision": "ef8b51f958f66cd62ca939cb9fe4328e6abdbfac",
        "archive": "bdb0c94411deb8f815d1abbc6f35cf50c819bbbc0d77247dd398fca603799494",
        "files": 115, "bytes": 848896,
        "patched": {
            "crates/datafusion/src/read/file_scan_task_provider/lazy.rs",
            "crates/datafusion/src/read/mod.rs",
            "crates/datafusion/src/read/scan.rs",
            "crates/datafusion/src/table_provider/static_table_provider.rs",
        },
        "added": {"crates/datafusion/src/read/metadata_reader.rs", "crates/datafusion/src/read/scan_stream.rs"},
    },
}
EXTRA = {"source-inventory.json", "source-origin.json", "README.prisena.md", "checked-records.patch"}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def source_paths(root):
    found = set()
    for top in root.iterdir():
        if top.name == "checks":
            if not top.is_dir() or top.is_symlink():
                raise ValueError("checks is not an ordinary independent directory")
            continue
        entries = [top] if not top.is_dir() or top.is_symlink() else [top, *top.rglob("*")]
        for entry in entries:
            if entry.is_symlink() or entry.is_file():
                found.add(entry.relative_to(root).as_posix())
            elif not entry.is_dir():
                raise ValueError(f"special source file: {entry}")
    return found


def verify(name, spec, archive):
    root = ROOT.parent / name
    if sha(archive.read_bytes()) != spec["archive"]:
        raise ValueError(f"{name}: exact Git archive checksum differs")
    upstream = {}
    with tarfile.open(archive, "r:") as tar:
        for item in tar:
            path = Path(item.name)
            if path.is_absolute() or ".." in path.parts or not (item.isfile() or item.isdir() or item.issym()):
                raise ValueError(f"unexpected archive member {item.name}")
            if item.isdir():
                continue
            if item.name in upstream:
                raise ValueError("duplicate archive source")
            data = item.linkname.encode() if item.issym() else tar.extractfile(item).read()
            upstream[item.name] = (data, "120000" if item.issym() else ("100755" if item.mode & 0o111 else "100644"), "symlink" if item.issym() else "file")
    if len(upstream) != spec["files"] or sum(len(x[0]) for x in upstream.values()) != spec["bytes"]:
        raise ValueError("Git archive extent differs")
    extras = EXTRA | ({"verify-source.py"} if name == "iceberg-rust" else set())
    if source_paths(root) != set(upstream) | spec["added"] | extras:
        raise ValueError(f"{name}: complete source set differs: {source_paths(root) ^ (set(upstream) | spec['added'] | extras)}")
    inventory = json.loads((root / "source-inventory.json").read_text())
    if set(inventory) != set(upstream) | spec["added"]:
        raise ValueError("source inventory set differs")
    changed = set()
    patch = []
    for name_in_tree in sorted(inventory):
        path = root / name_in_tree
        old = upstream.get(name_in_tree)
        if path.is_symlink():
            if old is None or old[2] != "symlink" or not path.resolve().is_relative_to(root.resolve()):
                raise ValueError("unadmitted source symlink")
            current = os.readlink(path).encode()
            kind, mode = "symlink", "120000"
        else:
            if not path.is_file():
                raise ValueError("source is not a regular file")
            current = path.read_bytes()
            kind, mode = "file", "100755" if path.stat().st_mode & 0o111 else "100644"
        expected = {"upstream": sha(old[0]) if old else None, "checked": sha(current),
                    "mode": mode, "bytes": len(current), "kind": kind}
        if inventory[name_in_tree] != expected:
            raise ValueError(f"inventory hash/layout differs: {name_in_tree}")
        if old is not None and (mode, kind) != (old[1], old[2]):
            raise ValueError("upstream mode/kind changed")
        if old is None or current != old[0]:
            changed.add(name_in_tree)
            patch.extend(difflib.unified_diff(
                (old[0] if old else b"").decode().splitlines(keepends=True),
                current.decode().splitlines(keepends=True),
                fromfile=f"a/{name_in_tree}", tofile=f"b/{name_in_tree}",
            ))
    if changed != spec["patched"] | spec["added"]:
        raise ValueError(f"exact patch surface differs: {changed}")
    if "".join(patch) != (root / "checked-records.patch").read_text():
        raise ValueError("exact patch text differs")
    origin = json.loads((root / "source-origin.json").read_text())
    if origin != {"url": f"https://github.com/apache/{name}", "revision": spec["revision"],
                  "gitArchiveTarSha256": spec["archive"], "files": spec["files"], "bytes": spec["bytes"]}:
        raise ValueError("source archive identity differs")
    print(f"Verified {name}@{spec['revision']}: {len(upstream)} original entries/{spec['bytes']} bytes; exact patch {len(changed)} files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core-archive", type=Path, required=True)
    parser.add_argument("--provider-archive", type=Path, required=True)
    args = parser.parse_args()
    verify("iceberg-rust", SOURCES["iceberg-rust"], args.core_archive)
    verify("datafusion-iceberg", SOURCES["datafusion-iceberg"], args.provider_archive)


if __name__ == "__main__":
    main()
