"""Record exact current-source, executable, fixture and raw-report identities."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
from pathlib import Path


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


out, host, worker, fixture = map(Path, sys.argv[1:])
tracked_status = git(
    "status",
    "--porcelain",
    "--untracked-files=no",
    "--",
    ".",
    ":(top,exclude)spikes/format-worker-prototype/MEASUREMENTS.md",
    ":(top,exclude)spikes/format-worker-prototype/MEASUREMENTS.json",
)
if tracked_status:
    raise SystemExit(f"tracked executable or harness source changed during current cohort:\n{tracked_status}")

report_names = [
    "fixture.json",
    "warmup-descriptor.json",
    "warmup-proxy.json",
    "descriptor.json",
    "proxy.json",
    "cancel-descriptor.json",
    "cancel-proxy.json",
    "cancel-held-descriptor.json",
    "cancel-held-proxy.json",
    "summary.json",
]
reports = {name: sha256(out / name) for name in report_names}
run_report_names = report_names[1:-1]
run_reports = {name: json.loads((out / name).read_text()) for name in run_report_names}
descriptor = run_reports["descriptor.json"]
if any(report["hello"] != descriptor["hello"] for report in run_reports.values()):
    raise SystemExit("large-run reports came from different worker identities")

cohort = {
    "cohort": "reviewed current v3 multi-GB Parquet",
    "source": {
        "gitCommit": git("rev-parse", "HEAD"),
        "gitTree": git("rev-parse", "HEAD^{tree}"),
        "trackedExecutableSourceClean": True,
    },
    "hello": descriptor["hello"],
    "artifacts": {
        "host": {"bytes": host.stat().st_size, "sha256": sha256(host)},
        "worker": {"bytes": worker.stat().st_size, "sha256": sha256(worker)},
    },
    "fixture": {
        "bytes": fixture.stat().st_size,
        "sha256": sha256(fixture),
        "reused": fixture.parent != out,
    },
    "rawReports": reports,
}
(out / "cohort.json").write_text(json.dumps(cohort, indent=2) + "\n")
print(json.dumps(cohort, indent=2))
