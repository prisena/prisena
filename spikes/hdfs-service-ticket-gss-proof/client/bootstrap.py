#!/usr/bin/env python3
"""Reconstruct the finite proof vendor from an explicit, immutable public archive.

No download, Cargo resolution, application dependency adoption or service startup.
The extraction/inventory helpers are also used by the adjacent MIT build entry.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import stat
import subprocess
import tarfile

ARCHIVE_SHA256 = "8fd181084003308224efddf737417832186839ce2882d2468ddad0114cfb3551"
ROOT = "hdfs-native-0.14.6"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(chunk)
    return value.hexdigest()


def safe_relative(name):
    path = PurePosixPath(name)
    require(name and not path.is_absolute() and path.as_posix() == name
            and all(part not in ("", ".", "..") for part in path.parts)
            and "\\" not in name and all(ord(c) >= 32 and ord(c) != 127 for c in name),
            "noncanonical archive/inventory path refused")
    return path


def new_output(value):
    path = Path(value)
    require(path.is_absolute(), "output must be an explicit absolute path")
    require(path.parent.resolve(strict=True) == path.parent, "output parent must be canonical")
    parent = path.parent.stat()
    require(parent.st_uid == os.getuid() or bool(parent.st_mode & stat.S_ISVTX),
            "output parent must be owned or a sticky temporary directory")
    require(path.name not in ("", ".", ".."), "invalid output name")
    path.mkdir(mode=0o700)  # Exclusive creation also refuses dangling symlinks.
    require(path.stat().st_uid == os.getuid(), "output must be owned")
    path.chmod(0o700)
    return path


def inventory(root):
    require(root.is_dir() and not root.is_symlink(), "source root must be a regular directory")
    result = {}
    for directory, directories, files in os.walk(root, followlinks=False):
        for name in directories + files:
            path = Path(directory) / name
            info = path.lstat()
            require(not stat.S_ISLNK(info.st_mode), "source symlink refused")
            if stat.S_ISDIR(info.st_mode):
                continue
            require(stat.S_ISREG(info.st_mode), "nonregular source file refused")
            relative = path.relative_to(root).as_posix()
            result[relative] = {"sha256": digest(path), "bytes": info.st_size,
                                "mode": oct(stat.S_IMODE(info.st_mode))}
    return dict(sorted(result.items()))


def extract_archive(archive, destination, root_name, *, max_members, max_bytes,
                    max_file_bytes, expected=None, allowed_modes=(0o644, 0o755),
                    archive_sha256=None, max_archive_bytes=16 * 1024 * 1024):
    """Manual, bounded extraction; no links/devices/path normalization or overwrite."""
    destination.mkdir(mode=0o700)
    names = set()
    total = 0
    descriptor = os.open(archive, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
    stream = os.fdopen(descriptor, "rb")
    with stream:
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and info.st_size <= max_archive_bytes,
                "archive descriptor is not a bounded regular file")
        if archive_sha256 is not None:
            value = hashlib.sha256()
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                value.update(chunk)
            require(value.hexdigest() == archive_sha256, "opened archive SHA256 mismatch")
            stream.seek(0)
        with tarfile.open(fileobj=stream, mode="r:gz") as source:
            _extract_members(source, destination, root_name, max_members=max_members,
                             max_bytes=max_bytes, max_file_bytes=max_file_bytes,
                             expected=expected, allowed_modes=allowed_modes,
                             names=names, total=total)
    actual = inventory(destination)
    if expected is not None:
        require(actual == dict(sorted(expected.items())), "complete upstream inventory mismatch")
    return actual


def _extract_members(source, destination, root_name, *, max_members, max_bytes,
                     max_file_bytes, expected, allowed_modes, names, total):
    for index, member in enumerate(source):
        require(index < max_members, "archive member bound exceeded")
        name = member.name.rstrip("/") if member.isdir() else member.name
        relative = safe_relative(name)
        require(relative.parts[0] == root_name, "unexpected archive root")
        require(name not in names, "duplicate archive member refused")
        names.add(name)
        require(not member.pax_headers and not member.sparse,
                "extended/sparse archive member refused")
        require(member.isfile() or member.isdir(), "archive links/special files refused")
        tail = PurePosixPath(*relative.parts[1:])
        if not relative.parts[1:]:
            require(member.isdir(), "archive root must be a directory")
            continue
        target = destination.joinpath(*tail.parts)
        if member.isdir():
            target.mkdir(parents=True, exist_ok=True, mode=0o755)
            continue
        require(0 <= member.size <= max_file_bytes, "archive file bound exceeded")
        total += member.size
        require(total <= max_bytes, "expanded archive bound exceeded")
        mode = stat.S_IMODE(member.mode)
        require(mode in allowed_modes, "unexpected archive file mode")
        if expected is not None:
            entry = expected.get(tail.as_posix())
            require(entry is not None and entry["bytes"] == member.size
                    and entry["mode"] == oct(mode), "archive member differs from inventory")
        target.parent.mkdir(parents=True, exist_ok=True)
        stream = source.extractfile(member)
        require(stream is not None, "missing archive file body")
        remaining = member.size
        with stream, target.open("xb") as output:
            while remaining:
                chunk = stream.read(min(65536, remaining))
                require(bool(chunk), "truncated archive file")
                output.write(chunk)
                remaining -= len(chunk)
            require(not stream.read(1), "oversized archive file")
        target.chmod(mode)


def apply_patch(source, patch, log):
    executable = shutil.which("patch")
    require(executable is not None, "public patch executable required")
    with log.open("xb") as output:
        completed = subprocess.run([executable, "--batch", "--forward", "-p1", "-i", str(patch)],
                                   cwd=source, stdout=output, stderr=subprocess.STDOUT,
                                   timeout=30, check=False)
    require(completed.returncode == 0, "exact patch application failed; see owned patch.log")
    return executable


def write_json(path, value):
    with path.open("x") as output:
        json.dump(value, output, indent=2)
        output.write("\n")


def reconstruct(archive, output, compare=None):
    here = Path(__file__).resolve().parent
    upstream_path, patch_manifest_path = here / "upstream-inventory.json", here / "patch-manifest.json"
    upstream = json.loads(upstream_path.read_text())
    patch_manifest = json.loads(patch_manifest_path.read_text())
    patch = here / "hdfs-native-proof.patch"
    require(upstream["archiveSha256"] == patch_manifest["archiveSha256"] == ARCHIVE_SHA256,
            "unexpected immutable archive identity")
    require(archive.is_file() and not archive.is_symlink() and archive.stat().st_size <= 2 * 1024 * 1024,
            "archive must be a bounded regular explicit file")
    require(digest(archive) == ARCHIVE_SHA256, "archive SHA256 mismatch")
    require(digest(patch) == patch_manifest["patchSha256"], "patch SHA256 mismatch")
    expected = {}
    for entry in upstream["files"]:
        path = safe_relative(entry["path"]).as_posix()
        require(path not in expected, "duplicate inventory entry")
        expected[path] = {key: entry[key] for key in ("sha256", "bytes", "mode")}
    require(len(expected) == 85, "expected complete 85-file upstream cohort")
    source = output / "hdfs-native"
    original = extract_archive(archive, source, ROOT, max_members=256,
                               max_bytes=2 * 1024 * 1024, max_file_bytes=512 * 1024,
                               expected=expected, archive_sha256=ARCHIVE_SHA256,
                               max_archive_bytes=2 * 1024 * 1024)
    changed = patch_manifest["changedFiles"]
    require(len(changed) == 8 and len({item["path"] for item in changed}) == 8,
            "expected exact eight-file patch")
    for entry in changed:
        name = safe_relative(entry["path"]).as_posix()
        require(original.get(name, {}).get("sha256") == entry["originalSha256"],
                "patch original identity mismatch")
    patch_tool = apply_patch(source, patch, output / "patch.log")
    modified = inventory(source)
    expected_hashes = {name: entry["sha256"] for name, entry in original.items()}
    for entry in changed:
        expected_hashes[entry["path"]] = entry["modifiedSha256"]
    require({name: entry["sha256"] for name, entry in modified.items()} == expected_hashes,
            "complete patched source inventory mismatch")
    changes = {entry["path"] for entry in changed}
    require(all(modified[name] == entry for name, entry in original.items() if name not in changes),
            "unpatched file/mode changed")
    require(all(modified[name]["mode"] == entry["mode"] for name, entry in original.items()),
            "upstream file modes changed")
    require(all(entry["mode"] == "0o644" for name, entry in modified.items() if name not in original),
            "unexpected new-file mode")
    # Original Cargo manifests/license declarations and every unpatched archive file survive unchanged.
    for name in ("Cargo.toml", "Cargo.toml.orig", "Cargo.lock", "README.md"):
        require(modified[name] == original[name], "original manifest/license declaration changed")
    compared = None
    if compare is not None:
        compared = inventory(compare)
        require(modified == compared, "reconstruction differs from comparison source tree")
    record = {"scope": "finite proof source reconstruction only; no application adoption",
              "appAcceptance": False, "archiveSha256": ARCHIVE_SHA256,
              "patchSha256": digest(patch), "upstreamInventorySha256": digest(upstream_path),
              "patchManifestSha256": digest(patch_manifest_path), "bootstrapSha256": digest(Path(__file__)),
              "upstreamFiles": len(original), "patchedFiles": len(modified),
              "changedFiles": 8, "fullSourceInventoryVerified": True,
              "originalPublishedFilesAndManifestsPreserved": True,
              "comparisonPerformed": compared is not None, "comparisonMatched": True if compared is not None else None,
              "patchExecutable": patch_tool, "files": modified}
    write_json(output / "reconstruction-record.json", record)
    return {key: value for key, value in record.items() if key != "files"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=Path,
                        help="explicit hdfs-native-0.14.6.crate; no downloads")
    parser.add_argument("--output", required=True, help="new absolute owner-controlled directory; must not exist")
    parser.add_argument("--compare", type=Path, help="optional existing vendor tree to compare in full")
    args = parser.parse_args()
    require(args.archive.is_absolute(), "archive must be an explicit absolute path")
    output = new_output(args.output)
    try:
        print(json.dumps(reconstruct(args.archive, output, args.compare)))
    except Exception as error:
        write_json(output / "failure.json", {"state": "failed", "errorType": type(error).__name__,
                                             "message": str(error), "appAcceptance": False})
        raise


if __name__ == "__main__":
    main()
