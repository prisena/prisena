#!/usr/bin/env python3
"""Reproduce the isolated Paimon source candidate check; never edit the app graph."""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib


HERE = Path(__file__).resolve().parent
COMMIT = "29727bfe9bffd4a8d775999bc35015547772280c"
TAG_OBJECT = "20dbf417a36ac4f44b7fc3e67eb07fd167422692"
RELEASE = "paimon-rust-0.4.0.tar.gz"
COMMIT_ARCHIVE = f"paimon-rust-{COMMIT}.tar.gz"
SOURCE_ROOT = "paimon-rust-0.4.0"
IDENTITY_FILES = (
    "Cargo.toml", "Cargo.lock", "crates/paimon/Cargo.toml",
    "crates/integrations/datafusion/Cargo.toml", "LICENSE", "NOTICE",
    "DEPENDENCIES.rust.tsv",
)
URLS = {
    RELEASE: f"https://downloads.apache.org/paimon/paimon-rust-0.4.0/{RELEASE}",
    RELEASE + ".sha512": f"https://downloads.apache.org/paimon/paimon-rust-0.4.0/{RELEASE}.sha512",
    RELEASE + ".asc": f"https://downloads.apache.org/paimon/paimon-rust-0.4.0/{RELEASE}.asc",
    COMMIT_ARCHIVE: f"https://codeload.github.com/apache/paimon-rust/tar.gz/{COMMIT}",
    "tag-ref.json": "https://api.github.com/repos/apache/paimon-rust/git/ref/tags/v0.4.0",
    "tag-object.json": f"https://api.github.com/repos/apache/paimon-rust/git/tags/{TAG_OBJECT}",
}
SHA256 = {
    RELEASE: "8c8c606d40bd92440d5a49db8be5f00427a3fbf22c5a22da81174278f856b214",
    COMMIT_ARCHIVE: "25d5577093196f5f14ab5d5223a11a35291ee32b9a75d0ba96089c38610ed158",
}
INVENTORY_SHA256 = "c6e3ae6640011dfb43009363937112d02c360e99923deb2e8bff3483217258a5"
INTERESTING = {
    "paimon", "paimon-datafusion", "datafusion", "arrow", "arrow-array",
    "arrow-schema", "parquet", "orc-rust", "opendal-core",
    "paimon-mosaic-core", "paimon-vindex-core", "datasketches",
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_regular(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    with os.fdopen(descriptor, "rb") as stream:
        identity = os.fstat(stream.fileno())
        if not stat.S_ISREG(identity.st_mode) or identity.st_nlink != 1:
            raise ValueError(f"expected a regular file with one hard link: {path}")
        return stream.read()


def create_file(path):
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    return os.fdopen(descriptor, "wb")


def save(path, value):
    with create_file(path) as stream:
        stream.write((json.dumps(value, sort_keys=True, indent=2) + "\n").encode())


def network_env():
    env = os.environ.copy()
    for name in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"):
        env.pop(name, None)
    return env


def fetch(cache, run):
    downloads = run / "downloads"
    downloads.mkdir(mode=0o700)
    for filename, url in URLS.items():
        target = cache / filename
        if target.exists() or target.is_symlink():
            read_regular(target)
            continue
        partial = downloads / filename
        with create_file(partial):
            pass
        subprocess.run(
            ["curl", "--silent", "--show-error", "--fail", "--location",
             "--retry", "1", "--connect-timeout", "15", "--max-time", "90",
             "--output", str(partial), url],
            check=True, env=network_env(), timeout=110,
        )
        # Link publishes a completed file without replacing an existing cache
        # member. The private staging link is then removed, leaving nlink=1.
        os.link(partial, target, follow_symlinks=False)
        partial.unlink()


def inventory(archive_bytes):
    result = {}
    with tarfile.open(fileobj=io.BytesIO(archive_bytes), mode="r:gz") as source:
        roots = set()
        for entry in source.getmembers():
            name = PurePosixPath(entry.name)
            if name.is_absolute() or ".." in name.parts:
                raise ValueError(f"unsafe archive path: {entry.name}")
            roots.add(name.parts[0])
            if entry.isdir():
                continue
            if not entry.isfile() or len(name.parts) < 2:
                raise ValueError(f"non-regular source entry: {entry.name}")
            relative = str(PurePosixPath(*name.parts[1:]))
            if relative in result:
                raise ValueError(f"duplicate source entry: {relative}")
            result[relative] = {
                "sha256": digest(source.extractfile(entry).read()),
                "mode": entry.mode, "bytes": entry.size,
            }
    if len(roots) != 1:
        raise ValueError("archive has multiple roots")
    return result


def verify_sources(cache, run, require_tag):
    archives = {}
    inventories = []
    for filename, expected in SHA256.items():
        data = read_regular(cache / filename)
        if digest(data) != expected:
            raise ValueError(f"archive SHA256 mismatch: {filename}")
        archives[filename] = {"sha256": digest(data), "bytes": len(data)}
        inventories.append(inventory(data))
    published = read_regular(cache / (RELEASE + ".sha512")).decode().split()[0]
    if hashlib.sha512(read_regular(cache / RELEASE)).hexdigest() != published:
        raise ValueError("release archive differs from Apache published SHA512")
    if inventories[0] != inventories[1]:
        raise ValueError("release and immutable commit source/mode inventories differ")
    canonical = json.dumps(inventories[0], sort_keys=True, separators=(",", ":")).encode()
    if digest(canonical) != INVENTORY_SHA256:
        raise ValueError("normalized source inventory differs from the reviewed candidate")
    tag_checked = False
    if require_tag or (cache / "tag-ref.json").exists():
        tag_ref = json.loads(read_regular(cache / "tag-ref.json"))
        tag_object = json.loads(read_regular(cache / "tag-object.json"))
        if tag_ref["ref"] != "refs/tags/v0.4.0" or tag_ref["object"] != {
            "sha": TAG_OBJECT, "type": "tag",
            "url": f"https://api.github.com/repos/apache/paimon-rust/git/tags/{TAG_OBJECT}",
        }:
            raise ValueError("upstream tag reference differs from the reviewed tag object")
        if tag_object["sha"] != TAG_OBJECT or tag_object["object"]["sha"] != COMMIT:
            raise ValueError("upstream tag object does not identify the reviewed commit")
        tag_checked = True
    evidence = {
        "source_commit": COMMIT, "tag_object": TAG_OBJECT,
        "tag_api_checked": tag_checked, "gpg_signature_verified": False,
        "archives": archives, "published_release_sha512": published,
        "normalized_regular_file_inventory_sha256": digest(canonical),
        "regular_files": len(inventories[0]),
        "regular_file_bytes": sum(x["bytes"] for x in inventories[0].values()),
        "identity_files": {name: inventories[0][name] for name in IDENTITY_FILES},
    }
    evidence["run_directory"] = str(run)
    save(run / "verified-source-evidence.json", evidence)
    return inventories[0], evidence


def materialize(cache, expected):
    root = cache / SOURCE_ROOT
    if not root.exists() and not root.is_symlink():
        archive = read_regular(cache / RELEASE)
        if digest(archive) != SHA256[RELEASE]:
            raise ValueError("release archive changed before materialization")
        root.mkdir(mode=0o700)
        with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as source:
            for entry in source.getmembers():
                parts = PurePosixPath(entry.name).parts[1:]
                if not parts or entry.isdir():
                    continue
                target = root.joinpath(*parts)
                target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
                with create_file(target) as output:
                    output.write(source.extractfile(entry).read())
                    os.fchmod(output.fileno(), entry.mode & 0o755)
    if not stat.S_ISDIR(root.lstat().st_mode):
        raise ValueError(f"source root must be a regular directory: {root}")
    actual_paths = set()
    for directory, directories, files in os.walk(root, followlinks=False):
        for name in directories:
            path = Path(directory) / name
            if not stat.S_ISDIR(path.lstat().st_mode):
                raise ValueError(f"source directory cannot be a link: {path}")
        for name in files:
            path = Path(directory) / name
            actual_paths.add(str(path.relative_to(root)))
    if actual_paths != set(expected):
        raise ValueError("materialized source has missing or additional files")
    for name, identity in expected.items():
        path = root / name
        if digest(read_regular(path)) != identity["sha256"]:
            raise ValueError(f"materialized source content changed: {name}")
    return root


def lock_summary(path):
    content = read_regular(path)
    packages = tomllib.loads(content.decode())["package"]
    return {
        "sha256": digest(content), "packages": len(packages),
        "selected_identities": [
            {key: package[key] for key in ("name", "version", "source", "checksum") if key in package}
            for package in packages if package["name"] in INTERESTING
        ],
    }


def command_evidence(run, name, command, online, timeout):
    stdout, stderr = run / (name + ".json"), run / (name + ".stderr")
    start = time.monotonic()
    env = network_env()
    env.update(CARGO_HTTP_MULTIPLEXING="false", CARGO_HTTP_TIMEOUT="30", CARGO_NET_RETRY="1")
    with create_file(stdout) as out, create_file(stderr) as err:
        try:
            result = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=out,
                                    stderr=err, env=env, timeout=timeout, check=False)
            status = result.returncode
        except subprocess.TimeoutExpired:
            status = 124
    return {"command": command, "online": online, "exit_code": status,
            "elapsed_seconds": round(time.monotonic() - start, 3),
            "stdout_sha256": digest(read_regular(stdout)),
            "stderr_sha256": digest(read_regular(stderr)),
            "stderr": read_regular(stderr).decode(errors="replace")}


def metadata(cache, run, source, application_root, online, full, timeout):
    root_lock = application_root / "Cargo.lock"
    root_before = digest(read_regular(root_lock))
    source_before = digest(read_regular(source / "Cargo.lock"))
    base = ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
            "--manifest-path", str(source / "Cargo.toml")]
    results = {"upstream_no_deps": command_evidence(run, "upstream-no-deps", base + ["--no-deps"], False, timeout)}
    if full:
        results["upstream_full_offline"] = command_evidence(run, "upstream-full-offline", base, False, timeout)
        harness = Path(tempfile.mkdtemp(prefix="original-harness-", dir=cache))
        (harness / "src").mkdir(mode=0o700)
        for origin, target in ((HERE / "source_probe" / "Cargo.toml", harness / "Cargo.toml"),
                               (HERE / "source_probe" / "src" / "lib.rs", harness / "src" / "lib.rs")):
            with create_file(target) as output:
                output.write(read_regular(origin))
        harness_command = ["cargo", "metadata", "--format-version", "1", "--filter-platform",
                           "aarch64-apple-darwin", "--manifest-path", str(harness / "Cargo.toml")]
        if not online:
            harness_command.append("--offline")
        results["isolated_harness_full"] = command_evidence(run, "isolated-harness-full", harness_command, online, timeout)
        if (harness / "Cargo.lock").exists():
            results["isolated_lock"] = lock_summary(harness / "Cargo.lock")
    evidence = {"source_commit": COMMIT, "run_directory": str(run), "upstream_lock": lock_summary(source / "Cargo.lock"),
                "application_lock": lock_summary(root_lock), "commands": results,
                "compiler_invoked": False, "application_native_acceptance": False,
                "root_lock_unchanged": root_before == digest(read_regular(root_lock)),
                "source_lock_unchanged": source_before == digest(read_regular(source / "Cargo.lock"))}
    save(run / "metadata-evidence.json", evidence)
    print(json.dumps(evidence, sort_keys=True, indent=2))
    success = (evidence["root_lock_unchanged"] and evidence["source_lock_unchanged"]
               and all(x["exit_code"] == 0 for x in results.values() if "exit_code" in x))
    return 0 if success else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("verify", "metadata"))
    parser.add_argument("--cache", type=Path, default=Path("/tmp/prisena-paimon-source-probe-20261026"))
    parser.add_argument("--fetch", action="store_true", help="download missing official archives/tag metadata")
    parser.add_argument("--application-root", type=Path, default=HERE.parents[1])
    parser.add_argument("--full", action="store_true", help="attempt full metadata, without compiling")
    parser.add_argument("--online", action="store_true", help="allow isolated harness registry access")
    parser.add_argument("--timeout", type=int, default=90)
    args = parser.parse_args()
    if not 1 <= args.timeout <= 300:
        parser.error("timeout must be between 1 and 300 seconds")
    application_root = args.application_root.resolve(strict=True)
    cache = args.cache.resolve()
    if cache == application_root or cache.is_relative_to(application_root) or application_root.is_relative_to(cache):
        raise ValueError("cache must be outside the application tree and cannot contain it")
    cache.mkdir(parents=True, exist_ok=True, mode=0o700)
    if not stat.S_ISDIR(cache.lstat().st_mode):
        raise ValueError("cache must be a regular directory")
    run = Path(tempfile.mkdtemp(prefix="run-", dir=cache))
    print(f"Probe artifacts: {run}", file=sys.stderr)
    if args.fetch:
        fetch(cache, run)
    expected, evidence = verify_sources(cache, run, require_tag=args.fetch)
    source = materialize(cache, expected)
    if args.action == "verify":
        print(json.dumps(evidence, sort_keys=True, indent=2))
        return 0
    return metadata(cache, run, source, application_root, args.online, args.full, args.timeout)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        raise SystemExit(f"source probe refused: {error}") from error
