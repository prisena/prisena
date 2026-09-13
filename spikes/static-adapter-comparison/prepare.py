"""Copy the real source cohort into a disposable, independent build fixture."""
import hashlib
import json
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

CRATES = ["prisena-capture", "prisena-model", "prisena-parquet", "prisena-paimon", "prisena-query"]
DEPENDENCIES = ["datafusion", "paimon", "paimon-datafusion", "arrow-array", "arrow-schema", "parquet", "opendal"]
FIXTURES = ["partitioned_buckets", "showcase_pk_dv", "orc_append"]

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
        copied[str(source.relative_to(repo))] = hashlib.sha256(source.read_bytes()).hexdigest()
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
    (destination / "Cargo.toml").write_text(workspace + "\n")
    copy(repo / "Cargo.lock", destination / "Cargo.lock")
    copy(repo / "rust-toolchain.toml", destination / "rust-toolchain.toml")
    copy(repo / "scripts/measure-dev-build.mjs", destination / "scripts/measure-dev-build.mjs")
    source_commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
    manifest = {"sourceRepository": str(repo), "sourceCommit":source_commit, "filesSha256":copied,
                "note":"Real copied sources and fixtures; reduced workspace membership only. Production crates unchanged."}
    (destination / "source-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    return destination

if __name__ == "__main__":
    if len(sys.argv) != 2: raise SystemExit("usage: prepare.py NEW_DISPOSABLE_DIRECTORY")
    print(prepare(sys.argv[1]))
