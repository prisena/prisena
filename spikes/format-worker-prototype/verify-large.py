"""Read actual large-run artifacts; no modeled I/O or synthetic Query results."""

import json
import sys
from pathlib import Path


def require(condition: bool, message: str) -> None:
    if not condition:
        raise RuntimeError(message)


out = Path(sys.argv[1])
fixture_path = Path(sys.argv[2]) if len(sys.argv) > 2 else out / "scan.parquet"
fixture = json.loads((out / "fixture.json").read_text())
require(fixture_path.stat().st_size == fixture["bytes"], "fixture metadata size mismatch")
require(fixture["bytes"] >= 2 * 1024**3, "fixture is smaller than 2 GiB")

run_names = [
    "warmup-descriptor",
    "warmup-proxy",
    "descriptor",
    "proxy",
    "cancel-descriptor",
    "cancel-proxy",
    "cancel-held-descriptor",
    "cancel-held-proxy",
]
run_reports = {
    name: json.loads((out / f"{name}.json").read_text())
    for name in run_names
}
expected_hello = run_reports["descriptor"]["hello"]
expected_revision = run_reports["descriptor"]["opened"]["overview"]["sourceRevision"]
for name, report in run_reports.items():
    require(report["hello"] == expected_hello, f"{name} used another worker identity")
    require(
        report["opened"]["overview"]["sourceRevision"] == expected_revision,
        f"{name} observed another fixture revision",
    )

reports = {mode: run_reports[mode] for mode in ["descriptor", "proxy"]}
for mode, report in reports.items():
    require(report["limits"]["max_file_bytes"] >= fixture["bytes"], f"{mode} file limit too small")
    require(report["limits"]["socket_timeout_secs"] > 30, f"{mode} timeout preset was not raised")
    require(
        report["queries"][0]["response"]["result"]["rows"] == fixture["aggregateRows"],
        f"{mode} aggregate rows differ from fixture oracle",
    )
    require(
        report["retainedProjection"]["reads"] == report["opened"]["reads"],
        f"{mode} retained projection changed delivered-read counters",
    )
    require(report["shutdownReaped"], f"{mode} worker was not reaped")
    require(
        report["queries"][0]["sourceReads"] == reports["descriptor"]["queries"][0]["sourceReads"],
        f"{mode} Query used a different native scan read shape",
    )
require(
    reports["descriptor"]["opened"]["reads"]["bytes"] < fixture["bytes"] / 20,
    "descriptor Open did not retain the bounded local-read shape",
)
require(
    reports["descriptor"]["opened"]["local_io"]["readCalls"] > 0,
    "descriptor Open reported no actual File reads",
)
require(
    reports["descriptor"]["opened"]["local_io"]["openLifecycle"]["joined"],
    "descriptor Open did not join its owner",
)

cancellations = {}
for kind in ["cancel", "cancel-held"]:
    for mode in ["descriptor", "proxy"]:
        report = run_reports[f"{kind}-{mode}"]
        require(len(report["cancellations"]) == 1, f"{kind}-{mode} has the wrong terminal count")
        evidence = report["cancellations"][0]
        accepted = evidence["accepted"]
        terminal = evidence["terminal"]
        require(accepted["ownership"]["work"]["active"] > 0, f"{kind}-{mode} canceled no active work")
        require(
            accepted["reads"]["bytes"] > report["opened"]["reads"]["bytes"],
            f"{kind}-{mode} canceled before real Query reads",
        )
        require(terminal["runtime_dropped"], f"{kind}-{mode} retained its Runtime")
        require(terminal["joined"], f"{kind}-{mode} did not join its Query thread")
        require(terminal["ownership"]["work"]["active"] == 0, f"{kind}-{mode} left active work")
        require(terminal["ownership"]["reads"]["active"] == 0, f"{kind}-{mode} left active reads")
        require(terminal["ownership"]["heldReads"] == 0, f"{kind}-{mode} left a held read")
        require(
            report["queries"][0]["response"]["result"]["totalRows"] == 1,
            f"{kind}-{mode} failed its same-worker recovery Query",
        )
        require(report["shutdownReaped"], f"{kind}-{mode} worker was not reaped")
        if kind == "cancel-held":
            require(accepted["ownership"]["reads"]["active"] > 0, f"{kind}-{mode} held no active read")
            require(accepted["ownership"]["heldReads"] == 1, f"{kind}-{mode} held the wrong read count")
        cancellations[f"{kind}-{mode}"] = {
            "accepted": accepted,
            "terminal": terminal,
            "postDrainNativeQueryRows": 1,
            "probe": "holds one completion after real source I/O"
            if kind == "cancel-held"
            else "no hold or artificial read delay",
        }

summary = {
    "passed": True,
    "fixture": fixture,
    "sourceRevision": expected_revision,
    "runs": {
        mode: {
            "openAlgorithm": report["opened"]["algorithm"],
            "openReadUnit": report["opened"]["read_unit"],
            "openWallMicros": report["openWallMicros"],
            "openReads": report["opened"]["reads"],
            "localFileIO": report["opened"]["local_io"],
            "queryWallMicros": report["queries"][0]["wallMicros"],
            "queryReads": report["queries"][0]["sourceReads"],
        }
        for mode, report in reports.items()
    },
    "cancellations": cancellations,
    "note": "One Open-only warmup per mode, then one complete Query sample. Different Open algorithms; Query shares the native scan path. Cancellation terminal requires private Runtime drop plus actual thread join and drained read/runner guards.",
}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2))
print(out)
