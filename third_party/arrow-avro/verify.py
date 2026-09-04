#!/usr/bin/env python3
"""Reconstruct this reviewed Arrow Avro source from its immutable upstream archive."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import tarfile
import tempfile
import tomllib

SNAPSHOT = Path(__file__).resolve().parent
REPOSITORY = SNAPSHOT.parents[1]
ALLOWED_CHANGES = {"Cargo.toml", "src/reader/block.rs", "src/reader/header.rs"}
AUDIT_FILES = {"README.md", "PROVENANCE.toml", "UPSTREAM_SHA256SUMS", "SOURCE_SHA256SUMS",
               "verify.py", "verify.sh", ".gitignore", "patches/0001-fragmented-sync-markers.patch"}


def sha256(path: Path) -> str:
    result = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def relative(value: str) -> str:
    path = PurePosixPath(value)
    if not value or path.is_absolute() or path == PurePosixPath(".") or ".." in path.parts or path.as_posix() != value:
        raise ValueError(f"Noncanonical source path: {value}")
    return value


def hashes(path: Path) -> dict[str, str]:
    result = {}
    for line in path.read_text().splitlines():
        digest, name = line.split("  ", 1)
        relative(name)
        if not re.fullmatch("[0-9a-f]{64}", digest) or name in result:
            raise ValueError(f"Invalid checksum entry: {name}")
        result[name] = digest
    if not result:
        raise ValueError("Empty source checksum inventory")
    return result


def inventory(root: Path) -> dict[str, str]:
    result = {}
    for path in root.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"Vendored source must not contain symlinks: {path}")
        if path.is_file():
            result[path.relative_to(root).as_posix()] = sha256(path)
    return result


def reconstruct(archive: Path, destination: Path, archive_root: str) -> None:
    prefix = archive_root + "/"
    with tarfile.open(archive, "r:gz") as upstream:
        for item in upstream.getmembers():
            if not item.name.startswith(prefix + "arrow-avro/") or item.isdir():
                continue
            name = relative(item.name[len(prefix + "arrow-avro/"):])
            if item.issym():
                if name not in {"LICENSE.txt", "NOTICE.txt"} or item.linkname != "../" + name:
                    raise ValueError(f"Unadmitted upstream source link: {name}")
                data = upstream.extractfile(prefix + name).read()
            elif item.isfile():
                data = upstream.extractfile(item).read()
            else:
                raise ValueError(f"Unadmitted source entry: {name}")
            if name == "README.md":
                name = "UPSTREAM_README.md"
            path = destination / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        (destination / "UPSTREAM_WORKSPACE_CARGO.toml").write_bytes(upstream.extractfile(prefix + "Cargo.toml").read())


def adapted_manifest(original: str, workspace: dict) -> str:
    result = original
    for key in ["version", "homepage", "repository", "authors", "license", "keywords", "include", "edition", "rust-version"]:
        result, count = re.subn(r"^" + re.escape(key) + r" = \{ workspace = true \}$",
                               key + " = " + json.dumps(workspace["package"][key]), result, flags=re.M)
        if count != 1:
            raise ValueError(f"Unexpected inherited package field: {key}")
    replacements = {
        'object_store = { workspace = true, optional = true }': 'object_store = { version = "0.13.2", default-features = false, optional = true }',
        'arrow-data = { workspace = true }': 'arrow-data = "58.4.0"',
        'criterion = { workspace = true, default-features = false }': 'criterion = { version = "0.8.0", default-features = false }',
        'arrow = { workspace = true, features = ["prettyprint"] }': 'arrow = { version = "58.4.0", default-features = false, features = ["prettyprint"] }',
        'object_store = { workspace = true, features = ["fs"] }': 'object_store = { version = "0.13.2", default-features = false, features = ["fs"] }',
    }
    for before, after in replacements.items():
        if result.count(before) != 1:
            raise ValueError(f"Unexpected inherited dependency: {before}")
        result = result.replace(before, after)
    return result + '\n# This vendored leaf is a dependency, not a member of the Prisena workspace.\n[workspace]\nresolver = "2"\n'


def verify_scope(original: dict[str, bytes], patched: Path) -> None:
    changed = {name for name, data in original.items() if (patched / name).read_bytes() != data}
    if changed != ALLOWED_CHANGES:
        raise ValueError(f"Changes exceed the reviewed scope: {sorted(changed)}")
    workspace = tomllib.loads(original["UPSTREAM_WORKSPACE_CARGO.toml"].decode())["workspace"]
    if (patched / "Cargo.toml").read_text() != adapted_manifest(original["Cargo.toml"].decode(), workspace):
        raise ValueError("Cargo adaptation differs from resolved upstream workspace inheritance")
    header = original["src/reader/header.rs"].decode().replace("[16 - to_decode..]", "[16 - self.bytes_remaining..]")
    if (patched / "src/reader/header.rs").read_text() != header:
        raise ValueError("Header production code differs beyond its one marker-offset fix")
    before = original["src/reader/block.rs"].decode().replace("[16 - to_decode..]", "[16 - self.bytes_remaining..]")
    after = (patched / "src/reader/block.rs").read_text()
    start = '#[cfg(test)]\nmod checked_tests {'
    end = '\n#[cfg(feature = "async")]\nimpl BlockDecoder'
    if before.split(start, 1)[0] != after.split(start, 1)[0] or before.split(end, 1)[1] != after.split(end, 1)[1]:
        raise ValueError("Block production code differs beyond its one marker-offset fix")
    tests = after.split(start, 1)[1].split(end, 1)[0]
    for name in ["header_sync_marker_survives_every_split_and_rejects_corruption", "block_sync_marker_survives_every_split_and_rejects_corruption"]:
        if "fn " + name + "()" not in tests:
            raise ValueError(f"Required regression is absent: {name}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path, help="existing pinned archive; avoids network access")
    parser.add_argument("--offline", action="store_true", help="require the supplied or cached archive")
    arguments = parser.parse_args()
    provenance = tomllib.loads((SNAPSHOT / "PROVENANCE.toml").read_text())
    for field, name in [("patch_sha256", "patch_path"), ("upstream_manifest_sha256", "upstream_manifest"), ("source_manifest_sha256", "source_manifest")]:
        if sha256(SNAPSHOT / relative(provenance[name])) != provenance[field]:
            raise ValueError(f"Provenance hash mismatch: {provenance[name]}")
    cache = REPOSITORY / ".scratch/arrow-avro-provenance"
    cache.mkdir(parents=True, exist_ok=True)
    archive = arguments.archive.resolve() if arguments.archive else cache / (provenance["upstream_commit"] + ".tar.gz")
    if not archive.is_file():
        if arguments.offline or arguments.archive:
            raise FileNotFoundError(f"Pinned source archive unavailable: {archive}")
        subprocess.run(["/usr/bin/curl", "--fail", "--location", "--silent", "--show-error", "--proto", "=https",
                        "--connect-timeout", "20", "--max-time", "120", "--output", str(archive), provenance["upstream_archive_url"]], check=True)
    if sha256(archive) != provenance["upstream_archive_sha256"]:
        raise ValueError("Upstream archive SHA-256 mismatch")
    expected_upstream = hashes(SNAPSHOT / provenance["upstream_manifest"])
    expected_source = hashes(SNAPSHOT / provenance["source_manifest"])
    if set(expected_upstream) != set(expected_source):
        raise ValueError("Original and patched source inventories differ")
    patch = SNAPSHOT / provenance["patch_path"]
    paths = set()
    for line in patch.read_text().splitlines():
        if line.startswith("--- ") or line.startswith("+++ "):
            path = line[4:].split("\t", 1)[0]
            if not path.startswith(("a/", "b/")):
                raise ValueError("Noncanonical patch path")
            paths.add(relative(path[2:]))
    if paths != ALLOWED_CHANGES:
        raise ValueError("Patch touches unexpected source files")
    with tempfile.TemporaryDirectory(prefix="reconstruct-", dir=cache) as temporary:
        root = Path(temporary)
        reconstruct(archive, root, provenance["archive_root"])
        if inventory(root) != expected_upstream:
            raise ValueError("Reconstructed upstream bytes differ from their complete inventory")
        original = {name: (root / name).read_bytes() for name in expected_upstream}
        subprocess.run(["/usr/bin/patch", "-p1", "--batch", "--fuzz=0", "-i", str(patch)], cwd=root, check=True)
        verify_scope(original, root)
        if inventory(root) != expected_source:
            raise ValueError("Patched archive differs from the admitted source inventory")
    for name, expected in expected_source.items():
        path = SNAPSHOT / name
        if path.is_symlink() or not path.is_file() or sha256(path) != expected:
            raise ValueError(f"Vendored source drift: {name}")
    for path in SNAPSHOT.rglob("*"):
        name = path.relative_to(SNAPSHOT).as_posix()
        if name == "Cargo.lock" or name.startswith("target/"):
            continue
        if path.is_symlink() or path.is_file() and name not in expected_source and name not in AUDIT_FILES:
            raise ValueError(f"Unlisted vendored source entry: {name}")
    print(f"Arrow Avro provenance OK: {len(expected_source)} source files, exactly 3 reviewed changed files, commit {provenance['upstream_commit']}")
    print("Source reconstruction only; run the separate Rust regression and consumer gates.")


if __name__ == "__main__":
    main()
