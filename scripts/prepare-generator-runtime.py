#!/usr/bin/env python3
"""Build the offline Generator resources from pinned, checksum-verified inputs."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import shutil
import stat
import subprocess
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tools/generator-runtime"
CACHE = ROOT / ".scratch/generator-runtime"
BUILD = CACHE / "maven-build"
OUTPUT = ROOT / "src-tauri/resources/generator-runtime"
JDK_VERSION = "17.0.20.1+1"
JDK_ARCHIVES = {
    "arm64": ("aarch64", "196d13ba5f10414bef7f6a05a9b3f00edacb18ebacef2b99485db9e2ee18f0e8"),
    "x86_64": ("x64", "c01975da12ed4235250ff891fe8bba73a9e73037d444b269c9d0922b5dbc8e0a"),
}
MAVEN_VERSION = "3.9.11"
MAVEN_SHA512 = "bcfe4fe305c962ace56ac7b5fc7a08b87d5abd8b7e89027ab251069faebee516b0ded8961445d6d91ec1985dfe30f8153268843c89aa392733d1a3ec956c9978"
MODULES = "java.se,jdk.unsupported,jdk.crypto.ec,jdk.security.auth,jdk.naming.dns,jdk.zipfs"
EXCLUDED_JARS = {"org.slf4j:slf4j-log4j12", "org.slf4j:slf4j-reload4j"}
MAX_MANIFEST_BYTES = 4 * 1024 * 1024
MAX_MANIFEST_ENTRIES = 10_000
REQUIRED_FILES = {"runtime/bin/java", "runtime/lib/modules", "generator-writers.jar",
                  "dependencies.lock.json", "THIRD_PARTY_NOTICES.md"}


class InvalidResources(ValueError):
    """Prepared resources do not match their complete, bounded manifest."""


def digest(path: Path, algorithm: str = "sha256") -> str:
    value = hashlib.new(algorithm)
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def download(url: str, path: Path, expected: str, algorithm: str = "sha256") -> Path:
    if path.is_file() and digest(path, algorithm) == expected:
        return path
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".download")
    print(f"Downloading verified build input: {path.name}", flush=True)
    try:
        subprocess.run(["/usr/bin/curl", "--fail", "--location", "--silent", "--show-error",
                        "--proto", "=https", "--tlsv1.2", "--connect-timeout", "20", "--max-time", "300",
                        "--output", str(temporary), url], check=True)
        if digest(temporary, algorithm) != expected:
            raise RuntimeError(f"Checksum mismatch: {path.name}")
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)
    return path


def extract(archive: Path, target: Path) -> None:
    target.mkdir(parents=True, exist_ok=True)
    # Archives reach this point only after comparison to the checked-in release checksum.
    with tarfile.open(archive) as source:
        for member in source.getmembers():
            if member.name.startswith("/") or ".." in Path(member.name).parts:
                raise RuntimeError("Unsafe path in verified toolchain archive")
        source.extractall(target, filter="data")


def _relative_path(value: object) -> str:
    if not isinstance(value, str) or not value or len(value) > 1024 or "\\" in value or "\x00" in value:
        raise InvalidResources("Invalid manifest path")
    path = PurePosixPath(value)
    if path == PurePosixPath(".") or path.is_absolute() or any(part in {".", ".."} for part in path.parts) or path.as_posix() != value:
        raise InvalidResources("Manifest paths must be canonical relative paths")
    return value


def resource_inventory(directory: Path) -> tuple[list[dict[str, str]], list[str]]:
    """Inventory every entry without following directory links or accepting external links."""
    if directory.is_symlink() or not directory.is_dir():
        raise InvalidResources("Runtime resource directory must be a real directory")
    boundary = directory.resolve(strict=True)
    files, directories = [], []
    pending = [directory]
    while pending:
        parent = pending.pop()
        for path in sorted(parent.iterdir()):
            relative = _relative_path(path.relative_to(directory).as_posix())
            mode = path.lstat().st_mode
            if relative == "manifest.json":
                if not stat.S_ISREG(mode):
                    raise InvalidResources("Manifest must be a regular file")
                continue
            if stat.S_ISDIR(mode):
                directories.append(relative)
                pending.append(path)
            elif stat.S_ISREG(mode):
                files.append({"path": relative, "kind": "file", "sha256": digest(path)})
            elif stat.S_ISLNK(mode):
                target = os.readlink(path)
                try:
                    resolved = path.resolve(strict=True)
                except (OSError, RuntimeError) as error:
                    raise InvalidResources("Resource link is dangling or cyclic") from error
                if os.path.isabs(target) or not resolved.is_relative_to(boundary) or not resolved.is_file():
                    raise InvalidResources("Resource links must resolve to files inside the runtime directory")
                files.append({"path": relative, "kind": "symlink", "target": target, "sha256": digest(path)})
            else:
                raise InvalidResources("Runtime resources contain a special file")
            if len(files) + len(directories) > MAX_MANIFEST_ENTRIES:
                raise InvalidResources("Runtime inventory exceeds its entry bound")
    return sorted(files, key=lambda item: item["path"]), sorted(directories)


def expected_identity(architecture: str, fingerprint: str) -> dict[str, object]:
    java_architecture, java_checksum = JDK_ARCHIVES[architecture]
    java_archive = f"OpenJDK17U-jdk_{java_architecture}_mac_hotspot_17.0.20.1_1.tar.gz"
    return {"version": 2, "protocolVersion": 2, "architecture": architecture,
            "inputFingerprint": fingerprint, "javaVersion": JDK_VERSION,
            "javaSource": "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20.1%2B1/" + java_archive,
            "javaSourceSha256": java_checksum, "mavenVersion": MAVEN_VERSION,
            "mavenSourceSha512": MAVEN_SHA512, "runtimeModules": MODULES.split(",")}


def _unique_json_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise InvalidResources("Duplicate JSON object key in runtime manifest")
        result[key] = value
    return result


def verify_resources(directory: Path, architecture: str, fingerprint: str, *, materialized_links: bool = False) -> None:
    manifest_path = directory / "manifest.json"
    if manifest_path.is_symlink() or not manifest_path.is_file() or manifest_path.stat().st_size > MAX_MANIFEST_BYTES:
        raise InvalidResources("Runtime manifest is absent, not a regular file, or too large")
    if not manifest_path.stat().st_mode & stat.S_IWUSR:
        raise InvalidResources("Runtime manifest must remain owner-writable for repeated build copies")
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"), object_pairs_hook=_unique_json_object)
    except (UnicodeError, json.JSONDecodeError) as error:
        raise InvalidResources("Runtime manifest is not valid UTF-8 JSON") from error
    identity = expected_identity(architecture, fingerprint)
    if not isinstance(manifest, dict) or set(manifest) != set(identity) | {"files", "directories"}:
        raise InvalidResources("Runtime manifest fields do not match the versioned contract")
    for key, value in identity.items():
        if type(manifest[key]) is not type(value) or manifest[key] != value:
            raise InvalidResources(f"Runtime manifest has stale or invalid {key}")
    files, directories = manifest["files"], manifest["directories"]
    if not isinstance(files, list) or not isinstance(directories, list) or not files or not directories:
        raise InvalidResources("Runtime manifest inventories must be nonempty arrays")
    if len(files) + len(directories) > MAX_MANIFEST_ENTRIES:
        raise InvalidResources("Runtime manifest exceeds its entry bound")
    seen = set()
    for item in files:
        if not isinstance(item, dict) or not isinstance(item.get("kind"), str) or item["kind"] not in {"file", "symlink"}:
            raise InvalidResources("Invalid runtime file entry")
        keys = {"path", "kind", "sha256"} | ({"target"} if item["kind"] == "symlink" else set())
        if set(item) != keys or not isinstance(item["sha256"], str) or not re.fullmatch("[0-9a-f]{64}", item["sha256"]):
            raise InvalidResources("Invalid runtime file digest or fields")
        path = _relative_path(item["path"])
        if path == "manifest.json" or path in seen:
            raise InvalidResources("Duplicate or reserved runtime file entry")
        if item["kind"] == "symlink" and (not isinstance(item["target"], str) or not item["target"] or len(item["target"]) > 1024):
            raise InvalidResources("Invalid runtime link target")
        seen.add(path)
    if not REQUIRED_FILES.issubset({item["path"] for item in files if item["kind"] == "file"}):
        raise InvalidResources("Runtime manifest omits a required executable, JAR, module image, or notice")
    for item in directories:
        path = _relative_path(item)
        if path in seen:
            raise InvalidResources("Duplicate runtime directory entry")
        seen.add(path)
    actual_files, actual_directories = resource_inventory(directory)
    expected_files = sorted(files, key=lambda item: item["path"])
    if materialized_links:
        actual_kinds = {item["path"]: item["kind"] for item in actual_files}
        expected_files = [{"path": item["path"], "kind": "file", "sha256": item["sha256"]}
                          if item["kind"] == "symlink" and actual_kinds.get(item["path"]) == "file" else item
                          for item in expected_files]
    if expected_files != actual_files or sorted(directories) != actual_directories:
        raise InvalidResources("Runtime contents differ from the complete recorded inventory")
    if any(not (directory / item["path"]).stat().st_mode & stat.S_IWUSR for item in actual_files if item["kind"] == "file"):
        raise InvalidResources("Runtime files must remain owner-writable for repeated build copies")
    if not os.access(directory / "runtime/bin/java", os.X_OK):
        raise InvalidResources("Bundled Java launcher is not executable")


def input_fingerprint() -> str:
    value = hashlib.sha256()
    inputs = [Path(__file__).resolve(), SOURCE / "pom.xml", SOURCE / "dependencies.lock.json", SOURCE / "THIRD_PARTY_NOTICES.md"]
    inputs.extend(sorted((SOURCE / "src/main").rglob("*")))
    for path in inputs:
        if path.is_file():
            value.update(str(path.relative_to(ROOT)).encode())
            value.update(path.read_bytes())
    return value.hexdigest()


def run(command: list[str], environment: dict[str, str]) -> None:
    subprocess.run(command, cwd=ROOT, env=environment, check=True)


def build_environment(java_home: Path) -> dict[str, str]:
    injected = {"JAVA_HOME", "JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS",
                "MAVEN_OPTS", "MAVEN_ARGS", "MAVEN_HOME", "M2_HOME", "MAVEN_CONFIG",
                "MAVEN_BASEDIR", "MAVEN_PROJECTBASEDIR", "MAVEN_USER_HOME"}
    return {**{key: value for key, value in os.environ.items() if key not in injected},
            "JAVA_HOME": str(java_home), "MAVEN_SKIP_RC": "1"}


def maven_command(maven_home: Path) -> list[str]:
    CACHE.mkdir(parents=True, exist_ok=True)
    settings = CACHE / "maven-settings.xml"
    global_settings = CACHE / "maven-global-settings.xml"
    settings.write_text('<settings xmlns="http://maven.apache.org/SETTINGS/1.2.0">'
                        '<mirrors><mirror><id>prisena-central</id><mirrorOf>*</mirrorOf>'
                        '<url>https://repo.maven.apache.org/maven2/</url></mirror></mirrors></settings>\n')
    global_settings.write_text('<settings xmlns="http://maven.apache.org/SETTINGS/1.2.0"/>\n')
    return [str(maven_home / "bin/mvn"), "-B", "--no-transfer-progress", "--settings", str(settings),
            "--global-settings", str(global_settings), "-Dmaven.repo.local=" + str(CACHE / "maven-repository"),
            "-f", str(SOURCE / "pom.xml"), "-DskipTests"]


def replace_resources(prepared: Path, output: Path) -> None:
    """Build-time replacement with rollback, not an atomic swap for concurrent readers."""
    previous = output.with_name(output.name + "-previous")
    if output.is_symlink() or previous.exists() or previous.is_symlink():
        raise InvalidResources("Resource output is a link or a previous replacement requires inspection")
    if not output.exists():
        prepared.rename(output)
        return
    output.rename(previous)
    try:
        prepared.rename(output)
    except BaseException:
        previous.rename(output)
        raise
    shutil.rmtree(previous)


def normalize_resource_modes(directory: Path) -> None:
    # Validate link containment before changing any mode; never chmod through a link.
    files, _ = resource_inventory(directory)
    paths = [directory / item["path"] for item in files if item["kind"] == "file"]
    manifest = directory / "manifest.json"
    if manifest.exists():
        paths.append(manifest)
    for path in paths:
        path.chmod(stat.S_IMODE(path.stat().st_mode) | stat.S_IRUSR | stat.S_IWUSR)


def finalize_prepared_resources(prepared: Path, architecture: str, fingerprint: str) -> None:
    normalize_resource_modes(prepared)
    files, directories = resource_inventory(prepared)
    manifest = {**expected_identity(architecture, fingerprint), "files": files, "directories": directories}
    (prepared / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    verify_resources(prepared, architecture, fingerprint)


def resolved_dependencies(listing: Path) -> list[dict[str, str]]:
    dependencies = []
    for line in listing.read_text().splitlines():
        text = line.strip().split(" -- module", 1)[0]
        if ":jar:" not in text or ":/" not in text:
            continue
        coordinates, filename = text.rsplit(":/", 1)
        fields = coordinates.split(":")
        if fields[-1] not in {"compile", "runtime"}:
            continue
        identity = ":".join(fields[:-1])
        path = Path("/" + filename)
        group, artifact = fields[:2]
        version = fields[-2]
        relative = f"{group.replace('.', '/')}/{artifact}/{version}/{path.name}"
        dependencies.append({"coordinates": identity, "sha256": digest(path),
                             "url": "https://repo.maven.apache.org/maven2/" + relative,
                             "bundled": f"{group}:{artifact}" not in EXCLUDED_JARS,
                             "path": str(path)})
    return sorted(dependencies, key=lambda item: item["coordinates"])


def orc_class_inventory(dependencies: list[dict[str, str]]) -> dict[str, tuple[str, str]]:
    """Match the POM's one-owner ORC/protobuf packaging rule, including its format filter."""
    owners = {}
    for dependency in dependencies:
        if not dependency["bundled"]:
            continue
        with zipfile.ZipFile(dependency["path"]) as archive:
            for name in archive.namelist():
                if name.startswith("org/apache/orc/") and name.endswith(".class"):
                    if dependency["coordinates"].startswith("org.apache.orc:orc-format:") and name.startswith("org/apache/orc/protobuf/"):
                        continue
                    previous = owners.get(name)
                    if previous is not None:
                        raise RuntimeError(f"Duplicate ORC class {name}: {previous[0]} and {dependency['coordinates']}")
                    owners[name] = (dependency["coordinates"], hashlib.sha256(archive.read(name)).hexdigest())
    return owners


def validate_orc_class_owners(dependencies: list[dict[str, str]]) -> None:
    """Do not let a transitive unclassified ORC jar shadow the selected writer."""
    orc_class_inventory(dependencies)


def verify_orc_class_provenance(jar: Path, dependencies: list[dict[str, str]]) -> None:
    expected = orc_class_inventory(dependencies)
    with zipfile.ZipFile(jar) as archive:
        actual = [name for name in archive.namelist() if name.startswith("org/apache/orc/") and name.endswith(".class")]
        if len(actual) != len(set(actual)) or set(actual) != set(expected):
            raise RuntimeError("Packaged ORC classes do not match the selected artifact inventory")
        for name in actual:
            if hashlib.sha256(archive.read(name)).hexdigest() != expected[name][1]:
                raise RuntimeError(f"Packaged ORC class {name} does not come from {expected[name][0]}")


def license_notices(dependencies: list[dict[str, str]], output: Path) -> None:
    for dependency in dependencies:
        if not dependency["bundled"]:
            continue
        directory = output / dependency["coordinates"].replace(":", "_")
        directory.mkdir(parents=True)
        path = Path(dependency["path"])
        # Retain the Maven license/source declaration in addition to every embedded notice.
        pom = path.parent / (path.parent.parent.name + "-" + path.parent.name + ".pom")
        if pom.is_file():
            shutil.copy2(pom, directory / "pom.xml")
        with zipfile.ZipFile(path) as archive:
            for name in archive.namelist():
                leaf = Path(name).name.lower()
                if not name.endswith("/") and any(word in leaf for word in ("license", "notice", "copying")):
                    if Path(name).suffix in {".class", ".java"}:
                        continue
                    destination = directory / name.replace("/", "_")
                    destination.write_bytes(archive.read(name))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--refresh-lock", action="store_true", help="record deliberately reviewed dependency changes")
    parser.add_argument("--verify", action="store_true", help="verify prepared resources without network or a build")
    parser.add_argument("--verify-copy", type=Path, help="verify a Tauri copy, allowing contained legal links to become files")
    arguments = parser.parse_args()
    if not hasattr(tarfile, "data_filter"):
        raise RuntimeError("Generator preparation requires Python 3.12+ with tarfile's data extraction filter")
    architecture = platform.machine()
    if platform.system() != "Darwin" or architecture not in JDK_ARCHIVES:
        raise RuntimeError("The bundled generator currently builds only for macOS arm64 or x86_64")
    target = os.environ.get("TAURI_ENV_TARGET_TRIPLE", "")
    expected_target = "aarch64" if architecture == "arm64" else "x86_64"
    if target and not target.startswith(expected_target + "-apple-darwin"):
        raise RuntimeError("Build the generator runtime on the same architecture as the app; cross/universal bundles need separately verified resources")
    if arguments.verify_copy is not None:
        if arguments.verify or arguments.refresh_lock:
            parser.error("--verify-copy cannot be combined with --verify or --refresh-lock")
        verify_resources(arguments.verify_copy, architecture, input_fingerprint(), materialized_links=True)
        print("Copied Generator runtime verified.", flush=True)
        return
    failure = None
    if not arguments.refresh_lock:
        try:
            verify_resources(OUTPUT, architecture, input_fingerprint())
        except (InvalidResources, OSError) as error:
            failure = str(error)
        else:
            print("Offline Generator runtime verified.", flush=True)
            return
    if arguments.verify:
        raise RuntimeError(f"Generator resource verification failed: {failure}")
    java_architecture, java_checksum = JDK_ARCHIVES[architecture]
    java_archive = f"OpenJDK17U-jdk_{java_architecture}_mac_hotspot_17.0.20.1_1.tar.gz"
    java_url = "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.20.1%2B1/" + java_archive
    java_archive_path = download(java_url, CACHE / java_archive, java_checksum)
    java_home = CACHE / "jdk" / f"jdk-{JDK_VERSION}" / "Contents/Home"
    if not (java_home / "bin/jlink").is_file():
        extract(java_archive_path, CACHE / "jdk")
    maven_url = f"https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/{MAVEN_VERSION}/apache-maven-{MAVEN_VERSION}-bin.tar.gz"
    maven_archive = download(maven_url, CACHE / f"apache-maven-{MAVEN_VERSION}-bin.tar.gz", MAVEN_SHA512, "sha512")
    maven_home = CACHE / f"apache-maven-{MAVEN_VERSION}"
    if not (maven_home / "bin/mvn").is_file():
        extract(maven_archive, CACHE)
    environment = build_environment(java_home)
    maven = maven_command(maven_home)
    # A changed artifact/classifier can keep method signatures in stale javac output.
    run(maven + ["clean"], environment)
    listing = BUILD / "resolved-dependencies.txt"
    run(maven + ["dependency:list", "-DoutputAbsoluteArtifactFilename=true", "-DoutputFile=" + str(listing)], environment)
    dependencies = resolved_dependencies(listing)
    if not dependencies:
        raise RuntimeError("Maven returned an empty dependency inventory")
    validate_orc_class_owners(dependencies)
    lock = [{key: value for key, value in entry.items() if key != "path"} for entry in dependencies]
    lock_path = SOURCE / "dependencies.lock.json"
    if arguments.refresh_lock:
        lock_path.write_text(json.dumps(lock, indent=2) + "\n")
    elif not lock_path.is_file() or json.loads(lock_path.read_text()) != lock:
        raise RuntimeError("Resolved Java dependencies differ from the reviewed checksum lock")
    run(maven + ["package"], environment)
    verify_orc_class_provenance(BUILD / "generator-writers.jar", dependencies)
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="generator-runtime-", dir=OUTPUT.parent) as temporary:
        prepared = Path(temporary)
        run([str(java_home / "bin/jlink"), "--add-modules", MODULES, "--strip-debug", "--no-header-files",
             "--no-man-pages", "--compress=2", "--output", str(prepared / "runtime")], environment)
        shutil.copy2(BUILD / "generator-writers.jar", prepared / "generator-writers.jar")
        license_notices(dependencies, prepared / "licenses")
        shutil.copy2(SOURCE / "THIRD_PARTY_NOTICES.md", prepared / "THIRD_PARTY_NOTICES.md")
        shutil.copy2(lock_path, prepared / "dependencies.lock.json")
        run([str(prepared / "runtime/bin/java"), "-jar", str(prepared / "generator-writers.jar"), "--version"], environment)
        finalize_prepared_resources(prepared, architecture, input_fingerprint())
        replace_resources(prepared, OUTPUT)
    print(f"Prepared offline Generator resources: {OUTPUT}", flush=True)


if __name__ == "__main__":
    main()
