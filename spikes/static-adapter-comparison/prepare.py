"""Copy the real source cohort into a disposable, independent build fixture."""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

CRATES = ["prisena-capture", "prisena-model", "prisena-parquet", "prisena-paimon", "prisena-query"]
DEPENDENCIES = ["datafusion", "paimon", "paimon-datafusion", "arrow-array", "arrow-schema", "parquet", "opendal"]
FIXTURES = ["partitioned_buckets", "showcase_pk_dv", "orc_append"]
SOURCE_MANIFEST = "source-manifest.json"
GENERATED_DIRECTORIES = {
    ".scratch",
    "target",
    "spikes/static-adapter-comparison/disposable",
    "spikes/static-adapter-comparison/results",
    "spikes/static-adapter-comparison/target",
}


def file_sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_files(root):
    root = Path(root).resolve()
    files = {}
    for directory, names, filenames in os.walk(root):
        directory = Path(directory)
        retained = []
        for name in names:
            path = directory / name
            relative = path.relative_to(root).as_posix()
            if name == "__pycache__" or relative in GENERATED_DIRECTORIES:
                continue
            if path.is_symlink():
                raise RuntimeError(f"source cohort contains a directory symlink: {relative}")
            retained.append(name)
        names[:] = retained
        for name in filenames:
            path = directory / name
            relative = path.relative_to(root).as_posix()
            if relative == SOURCE_MANIFEST:
                continue
            if path.is_symlink() or not path.is_file():
                raise RuntimeError(f"source cohort contains a non-regular file: {relative}")
            files[relative] = file_sha256(path)
    return files


def verify_source_manifest(root, overrides=None, manifest_sha256=None):
    root = Path(root).resolve()
    manifest_path = root / SOURCE_MANIFEST
    if not manifest_path.is_file():
        raise RuntimeError("source manifest is missing")
    observed_manifest_sha256 = file_sha256(manifest_path)
    if manifest_sha256 is not None and observed_manifest_sha256 != manifest_sha256:
        raise RuntimeError("source manifest changed during the benchmark")
    manifest = json.loads(manifest_path.read_text())
    if set(manifest) != {"schemaVersion", "sourceRepository", "sourceCommit", "filesSha256", "note"}:
        raise RuntimeError("source manifest fields do not match schema v1")
    if manifest["schemaVersion"] != 1 or not isinstance(manifest["filesSha256"], dict):
        raise RuntimeError("source manifest is not schema v1")
    expected = dict(manifest["filesSha256"])
    overrides = overrides or {}
    if not set(overrides).issubset(expected):
        raise RuntimeError("source verification override names an unenumerated file")
    expected.update(overrides)
    observed = source_files(root)
    missing = sorted(set(expected) - set(observed))
    unexpected = sorted(set(observed) - set(expected))
    changed = sorted(
        path for path in set(expected) & set(observed) if expected[path] != observed[path]
    )
    if missing or unexpected or changed:
        raise RuntimeError(
            f"source cohort drifted: missing={missing}, unexpected={unexpected}, changed={changed}"
        )
    return {
        "files": len(expected),
        "manifestSha256": observed_manifest_sha256,
        "overrides": sorted(overrides),
    }

def toml(value):
    if isinstance(value, str): return json.dumps(value)
    if isinstance(value, bool): return "true" if value else "false"
    if isinstance(value, list): return "[" + ", ".join(toml(x) for x in value) + "]"
    if isinstance(value, dict): return "{ " + ", ".join(f"{k} = {toml(v)}" for k,v in value.items()) + " }"
    return str(value)

def prepare(destination):
    project = Path(__file__).resolve().parent
    repo = project.parent.parent
    destination = Path(destination).resolve()
    if destination.exists():
        raise RuntimeError("disposable destination already exists; refusing to overwrite")
    destination.mkdir(parents=True)
    copied = {}
    def copy(source, output):
        output.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, output)
        relative = output.relative_to(destination).as_posix()
        if relative in copied:
            raise RuntimeError(f"duplicate source cohort path: {relative}")
        copied[relative] = file_sha256(output)
    for name in CRATES:
        for source in (repo / "crates" / name).rglob("*"):
            if source.is_file():
                copy(source, destination / source.relative_to(repo))
    for fixture in FIXTURES:
        for source in (repo / "test-data/paimon" / fixture).rglob("*"):
            if source.is_file():
                copy(source, destination / source.relative_to(repo))
    for source in project.rglob("*"):
        if source.is_file() and not any(x in {"target", "results", "disposable", "__pycache__"} for x in source.relative_to(project).parts):
            copy(source, destination / "spikes/static-adapter-comparison" / source.relative_to(project))
    config = tomllib.loads((repo / "Cargo.toml").read_text())
    workspace = '[workspace]\nresolver = "2"\nmembers = ' + toml([f"crates/{x}" for x in CRATES])
    workspace += '\nexclude = ["spikes"]\n[workspace.dependencies]\n'
    workspace += "\n".join(f"{name} = {toml(config['workspace']['dependencies'][name])}" for name in DEPENDENCIES)
    root_manifest = destination / "Cargo.toml"
    root_manifest.write_text(workspace + "\n")
    copied["Cargo.toml"] = file_sha256(root_manifest)
    copy(repo / "Cargo.lock", destination / "Cargo.lock")
    copy(repo / "rust-toolchain.toml", destination / "rust-toolchain.toml")
    copy(repo / "scripts/measure-dev-build.mjs", destination / "scripts/measure-dev-build.mjs")
    source_commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
    manifest = {"schemaVersion": 1, "sourceRepository": str(repo), "sourceCommit":source_commit,
                "filesSha256":copied,
                "note":"Exact copied source cohort and generated reduced root manifest. Dynamic build/results directories and this manifest are excluded."}
    (destination / SOURCE_MANIFEST).write_text(json.dumps(manifest, indent=2) + "\n")
    verify_source_manifest(destination)
    return destination

if __name__ == "__main__":
    if len(sys.argv) != 2: raise SystemExit("usage: prepare.py NEW_DISPOSABLE_DIRECTORY")
    print(prepare(sys.argv[1]))
