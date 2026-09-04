#!/usr/bin/env python3
"""Prepare the offline ORC helper from pinned Apache C++ sources, without Java."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import stat
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tools/orc-generator"
CACHE = ROOT / ".scratch/orc-generator"
OUTPUT = ROOT / "src-tauri/resources/orc-generator"
EXECUTABLE = "prisena-orc-writer"
MAX_MANIFEST_BYTES = 1024 * 1024
MAX_FILES = 128


def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def fingerprint() -> str:
    value = hashlib.sha256()
    for path in [Path(__file__).resolve(), SOURCE / "writer.cc", SOURCE / "CMakeLists.txt",
                 SOURCE / "sources.lock.json", SOURCE / "THIRD_PARTY_NOTICES.md"]:
        value.update(str(path.relative_to(ROOT)).encode())
        value.update(path.read_bytes())
    return value.hexdigest()


def inventory(directory: Path) -> dict[str, object]:
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError("ORC resources must be a real directory")
    files = {}
    retained_directories = []
    for parent, directories, names in os.walk(directory, followlinks=False):
        for name in directories:
            path = Path(parent) / name
            if path.is_symlink():
                raise ValueError("ORC resource directories cannot be links")
            retained_directories.append(path.relative_to(directory).as_posix())
            if len(files) + len(retained_directories) > MAX_FILES:
                raise ValueError("ORC resource inventory exceeds its bound")
        for name in names:
            path = Path(parent) / name
            mode = path.lstat().st_mode
            if not stat.S_ISREG(mode) or not mode & stat.S_IWUSR:
                raise ValueError("ORC resources must be owner-writable regular files")
            relative = path.relative_to(directory).as_posix()
            if relative != "manifest.json":
                files[relative] = digest(path)
            if len(files) + len(retained_directories) > MAX_FILES:
                raise ValueError("ORC resource inventory exceeds its bound")
    return {"files": dict(sorted(files.items())), "directories": sorted(retained_directories)}


def identity() -> dict[str, object]:
    return {"version": 1, "protocolVersion": 2, "orcVersion": "2.3.1",
            "architecture": platform.machine(), "inputFingerprint": fingerprint()}


def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate ORC manifest field")
        result[key] = value
    return result


def verify(directory: Path) -> None:
    manifest_path = directory / "manifest.json"
    if manifest_path.is_symlink() or not manifest_path.is_file() or manifest_path.stat().st_size > MAX_MANIFEST_BYTES:
        raise ValueError("ORC resource manifest is missing or invalid")
    manifest = json.loads(manifest_path.read_text(), object_pairs_hook=unique_object)
    expected = identity()
    if not isinstance(manifest, dict) or set(manifest) != set(expected) | {"files", "directories"}:
        raise ValueError("ORC resource manifest fields are invalid")
    for key, value in expected.items():
        if type(manifest[key]) is not type(value) or manifest[key] != value:
            raise ValueError(f"ORC resources have a stale or invalid {key}")
    actual = inventory(directory)
    if (manifest["files"] != actual["files"] or manifest["directories"] != actual["directories"]
            or not {EXECUTABLE, "sources.lock.json", "THIRD_PARTY_NOTICES.md"}.issubset(actual["files"])):
        raise ValueError("ORC resource contents differ from the complete inventory")
    if not any(name.startswith("licenses/") for name in actual["files"]) or not os.access(directory / EXECUTABLE, os.X_OK):
        raise ValueError("ORC executable or license inventory is incomplete")


def download(item: dict[str, str]) -> Path:
    path = CACHE / "downloads" / item["file"]
    if path.is_file() and digest(path) == item["sha256"]:
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".download")
    print(f"Downloading verified ORC input: {path.name}", flush=True)
    try:
        subprocess.run(["/usr/bin/curl", "--fail", "--location", "--silent", "--show-error",
                        "--proto", "=https", "--tlsv1.2", "--connect-timeout", "20", "--max-time", "300",
                        "--output", str(temporary), item["url"]], check=True)
        if digest(temporary) != item["sha256"]:
            raise ValueError(f"ORC source checksum mismatch: {path.name}")
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)
    return path


def extract(archive: Path, target: Path) -> Path:
    target.mkdir()
    with tarfile.open(archive) as package:
        package.extractall(target, filter="data")
    children = list(target.iterdir())
    if len(children) != 1 or not children[0].is_dir() or children[0].is_symlink():
        raise ValueError("ORC source archive must contain one real directory")
    return children[0]


def retain_licenses(sources: dict[str, Path], downloads: dict[str, Path], destination: Path) -> None:
    destination.mkdir()
    for name, source in sources.items():
        candidates = set(source.glob("LICENSE*")) | set(source.glob("COPYING*")) | set(source.glob("NOTICE*"))
        candidates |= {source / "lib/LICENSE"}
        candidates = {path for path in candidates if path.is_file() and not path.is_symlink()}
        if not candidates:
            raise ValueError(f"Missing source license: {name}")
        for path in sorted(candidates):
            shutil.copyfile(path, destination / (name + "-" + path.relative_to(source).as_posix().replace("/", "_")))
    shutil.copyfile(downloads["json-license"], destination / "nlohmann-LICENSE.MIT")


def build() -> None:
    build_identity = identity()
    cmake = shutil.which("cmake")
    if cmake is None:
        raise ValueError("ORC resource preparation requires CMake 3.25+ and the native Xcode compiler")
    locks = json.loads((SOURCE / "sources.lock.json").read_text())
    downloads = {item["name"]: download(item) for item in locks}
    CACHE.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="build-", dir=CACHE) as temporary:
        work = Path(temporary)
        sources = {item["name"]: extract(downloads[item["name"]], work / item["name"])
                   for item in locks if item["kind"] == "tar"}
        include = work / "include/nlohmann"
        include.mkdir(parents=True)
        shutil.copyfile(downloads["json-header"], include / "json.hpp")
        # CMake receives exact local sources; no HOME-based dependency discovery,
        # ambient compiler flags or dependency download is part of configuration.
        injected = {"SNAPPY_HOME", "ZLIB_HOME", "LZ4_HOME", "PROTOBUF_HOME", "ZSTD_HOME", "GTEST_HOME",
                    "CC", "CXX", "CFLAGS", "CXXFLAGS", "LDFLAGS", "CPPFLAGS", "CPATH", "LIBRARY_PATH",
                    "CMAKE_PREFIX_PATH", "CMAKE_TOOLCHAIN_FILE", "CMAKE_PROJECT_TOP_LEVEL_INCLUDES"}
        environment = {key: value for key, value in os.environ.items() if key not in injected}
        environment["ORC_FORMAT_URL"] = str(downloads["orc-format"])
        build_directory = work / "compiled"
        configure = [cmake, "-S", str(SOURCE), "-B", str(build_directory), "-G", "Unix Makefiles",
                     "-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_C_COMPILER=/usr/bin/clang",
                     "-DCMAKE_CXX_COMPILER=/usr/bin/clang++", "-DCMAKE_OSX_DEPLOYMENT_TARGET=26.0",
                     "-DPRISENA_ORC_SOURCE=" + str(sources["orc"]),
                     "-DPRISENA_JSON_INCLUDE=" + str(include.parent)]
        for name in ["protobuf", "snappy", "zlib", "zstd", "lz4"]:
            configure.append(f"-DFETCHCONTENT_SOURCE_DIR_{name.upper()}={sources[name]}")
        subprocess.run(configure, env=environment, check=True)
        subprocess.run([cmake, "--build", str(build_directory), "--target", EXECUTABLE,
                        "--parallel", "4"], env=environment, check=True)
        executable = build_directory / EXECUTABLE
        linked = subprocess.check_output(["/usr/bin/otool", "-L", str(executable)], text=True)
        for line in linked.splitlines()[1:]:
            library = line.strip().split(" ", 1)[0]
            if library not in {"/usr/lib/libc++.1.dylib", "/usr/lib/libSystem.B.dylib"}:
                raise ValueError(f"ORC helper links an unexpected library: {library}")
        architecture = subprocess.check_output(["/usr/bin/lipo", "-archs", str(executable)], text=True).strip()
        if architecture != platform.machine():
            raise ValueError("ORC helper has the wrong architecture")
        subprocess.run([str(executable), "--version"], env={"PATH": "/nonexistent"}, check=True)
        OUTPUT.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="orc-generator-", dir=OUTPUT.parent) as prepared_path:
            prepared = Path(prepared_path)
            shutil.copy2(executable, prepared / EXECUTABLE)
            for name in ["sources.lock.json", "THIRD_PARTY_NOTICES.md"]:
                shutil.copyfile(SOURCE / name, prepared / name)
            retain_licenses(sources, downloads, prepared / "licenses")
            if identity() != build_identity:
                raise ValueError("ORC build inputs changed during preparation; run preparation again")
            (prepared / "manifest.json").write_text(json.dumps({**build_identity, **inventory(prepared)}, indent=2) + "\n")
            verify(prepared)
            previous = OUTPUT.with_name(OUTPUT.name + "-previous")
            if OUTPUT.is_symlink() or previous.exists() or previous.is_symlink():
                raise ValueError("ORC resource destination requires inspection before replacement")
            if OUTPUT.exists():
                OUTPUT.rename(previous)
            try:
                prepared.rename(OUTPUT)
            except BaseException:
                if previous.exists():
                    previous.rename(OUTPUT)
                raise
            if previous.exists():
                shutil.rmtree(previous)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify", action="store_true", help="verify resources offline without compiling")
    parser.add_argument("--verify-copy", type=Path, help="verify the exact copied application resources")
    arguments = parser.parse_args()
    if not hasattr(tarfile, "data_filter"):
        raise ValueError("ORC preparation requires Python 3.12+")
    architecture = platform.machine()
    if platform.system() != "Darwin" or architecture not in {"arm64", "x86_64"}:
        raise ValueError("The ORC helper currently targets native macOS arm64/x86_64 builds")
    target = os.environ.get("TAURI_ENV_TARGET_TRIPLE", "")
    prefix = "aarch64" if architecture == "arm64" else "x86_64"
    if target and not target.startswith(prefix + "-apple-darwin"):
        raise ValueError("Build ORC resources on the same architecture as the application")
    if arguments.verify_copy:
        if arguments.verify:
            parser.error("--verify and --verify-copy cannot be combined")
        verify(arguments.verify_copy)
        print("Copied ORC Generator resources verified.", flush=True)
        return
    try:
        verify(OUTPUT)
    except (ValueError, OSError) as error:
        if arguments.verify:
            raise ValueError(f"ORC resource verification failed: {error}") from error
    else:
        print("Offline ORC Generator resources verified.", flush=True)
        return
    build()
    print("Prepared offline ORC Generator resources.", flush=True)


if __name__ == "__main__":
    main()
