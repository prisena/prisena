"""Record exact current-source, executable, fixture and raw-report identities."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path


MEASUREMENT_PATHS = (
    ":(top,exclude)spikes/format-worker-prototype/MEASUREMENTS.md",
    ":(top,exclude)spikes/format-worker-prototype/MEASUREMENTS.json",
)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while chunk := stream.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def git(*args: str) -> str:
    return subprocess.run(
        ["git", *args],
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    ).stdout.strip()


def utc_now() -> str:
    return datetime.now(timezone.utc).isoformat().replace("+00:00", "Z")


def source_identity() -> dict[str, object]:
    tracked_status = git(
        "status",
        "--porcelain",
        "--untracked-files=no",
        "--",
        ":(top)**",
        *MEASUREMENT_PATHS,
    )
    if tracked_status:
        raise RuntimeError(
            "tracked executable or harness source changed during current cohort:\n"
            + tracked_status
        )
    return {
        "gitCommit": git("rev-parse", "HEAD"),
        "gitTree": git("rev-parse", "HEAD^{tree}"),
        "trackedExecutableSourceClean": True,
    }


def file_identity(path: Path) -> dict[str, object]:
    return {"bytes": path.stat().st_size, "sha256": sha256(path)}


mode = sys.argv[1]
out, host, worker, fixture = map(Path, sys.argv[2:6])
before_path = out / "inputs-before.json"

if mode == "begin":
    before = {
        "recordedAtUtc": utc_now(),
        "source": source_identity(),
        "artifacts": {
            "host": file_identity(host),
            "worker": file_identity(worker),
        },
        "fixture": file_identity(fixture),
        "fixtureReused": sys.argv[6] == "true",
    }
    before_path.write_text(json.dumps(before, indent=2) + "\n")
    print(json.dumps(before, indent=2))
    raise SystemExit(0)

if mode != "finish":
    raise SystemExit("usage: record-large-cohort.py begin|finish OUT HOST WORKER FIXTURE [REUSED]")

before = json.loads(before_path.read_text())
if source_identity() != before["source"]:
    raise RuntimeError("source identity changed during current cohort")
artifacts = {
    "host": file_identity(host),
    "worker": file_identity(worker),
}
fixture_identity = file_identity(fixture)
if artifacts != before["artifacts"] or fixture_identity != before["fixture"]:
    raise RuntimeError("snapshotted executable or fixture changed during current cohort")

run_report_names = [
    "warmup-descriptor.json",
    "warmup-proxy.json",
    "descriptor.json",
    "proxy.json",
    "cancel-descriptor.json",
    "cancel-proxy.json",
    "cancel-held-descriptor.json",
    "cancel-held-proxy.json",
]
run_reports = {
    name: json.loads((out / name).read_text())
    for name in run_report_names
}
descriptor = run_reports["descriptor.json"]
if any(report["hello"] != descriptor["hello"] for report in run_reports.values()):
    raise RuntimeError("large-run reports came from different worker identities")
source_revision = descriptor["opened"]["overview"]["sourceRevision"]
if any(
    report["opened"]["overview"]["sourceRevision"] != source_revision
    for report in run_reports.values()
):
    raise RuntimeError("large-run reports came from different fixture revisions")

report_names = [
    "inputs-before.json",
    "fixture.json",
    *run_report_names,
    "summary.json",
]
cohort = {
    "cohort": "reviewed current v3 multi-GB Parquet",
    "recordedAtUtc": before["recordedAtUtc"],
    "completedAtUtc": utc_now(),
    "source": before["source"],
    "hello": descriptor["hello"],
    "artifacts": artifacts,
    "fixture": {
        **fixture_identity,
        "reused": before["fixtureReused"],
        "sourceRevision": source_revision,
    },
    "inputsStable": True,
    "rawReports": {name: sha256(out / name) for name in report_names},
}
(out / "cohort.json").write_text(json.dumps(cohort, indent=2) + "\n")
print(json.dumps(cohort, indent=2))
