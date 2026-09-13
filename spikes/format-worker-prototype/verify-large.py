"""Read actual large-run artifacts; no modeled I/O or synthetic Query results."""
import json
import sys
from pathlib import Path

out = Path(sys.argv[1])
fixture = json.loads((out / "fixture.json").read_text())
fixture_path = Path(sys.argv[2]) if len(sys.argv) > 2 else out / "scan.parquet"
assert fixture_path.stat().st_size == fixture["bytes"]
assert fixture["bytes"] >= 2 * 1024**3
reports = {mode: json.loads((out / f"{mode}.json").read_text()) for mode in ["descriptor", "proxy"]}
expected_hello = reports["descriptor"]["hello"]
for mode, report in reports.items():
    assert report["hello"] == expected_hello
    assert report["limits"]["max_file_bytes"] >= fixture["bytes"]
    assert report["limits"]["socket_timeout_secs"] > 30
    assert report["queries"][0]["response"]["result"]["rows"] == fixture["aggregateRows"]
    assert report["retainedProjection"]["reads"] == report["opened"]["reads"]
    assert report["shutdownReaped"]
    assert report["queries"][0]["sourceReads"] == reports["descriptor"]["queries"][0]["sourceReads"]
assert reports["descriptor"]["opened"]["reads"]["bytes"] < fixture["bytes"] / 20
assert reports["descriptor"]["opened"]["local_io"]["readCalls"] > 0
assert reports["descriptor"]["opened"]["local_io"]["openLifecycle"]["joined"]

cancellations = {}
for kind in ["cancel", "cancel-held"]:
    for mode in ["descriptor", "proxy"]:
        report = json.loads((out / f"{kind}-{mode}.json").read_text())
        assert report["hello"] == expected_hello
        evidence, = report["cancellations"]
        accepted = evidence["accepted"]
        terminal = evidence["terminal"]
        assert accepted["ownership"]["work"]["active"] > 0
        assert accepted["reads"]["bytes"] > report["opened"]["reads"]["bytes"]
        assert terminal["runtime_dropped"] and terminal["joined"]
        assert terminal["ownership"]["work"]["active"] == 0
        assert terminal["ownership"]["reads"]["active"] == 0
        assert terminal["ownership"]["heldReads"] == 0
        assert report["queries"][0]["response"]["result"]["totalRows"] == 1
        assert report["shutdownReaped"]
        if kind == "cancel-held":
            assert accepted["ownership"]["reads"]["active"] > 0
            assert accepted["ownership"]["heldReads"] == 1
        cancellations[f"{kind}-{mode}"] = {
            "accepted": accepted,
            "terminal": terminal,
            "postDrainNativeQueryRows": 1,
            "probe": "holds one completion after real source I/O" if kind == "cancel-held" else "no hold or artificial read delay",
        }

for mode in ["descriptor", "proxy"]:
    warmup = json.loads((out / f"warmup-{mode}.json").read_text())
    assert warmup["hello"] == expected_hello

summary = {
    "passed": True,
    "fixture": fixture,
    "runs": {mode: {
        "openAlgorithm": r["opened"]["algorithm"],
        "openReadUnit": r["opened"]["read_unit"],
        "openWallMicros": r["openWallMicros"],
        "openReads": r["opened"]["reads"],
        "localFileIO": r["opened"]["local_io"],
        "queryWallMicros": r["queries"][0]["wallMicros"],
        "queryReads": r["queries"][0]["sourceReads"],
    } for mode, r in reports.items()},
    "cancellations": cancellations,
    "note": "One Open-only warmup per mode, then one complete Query sample. Different Open algorithms; Query shares the native scan path. Cancellation terminal requires private Runtime drop plus actual thread join and drained read/runner guards.",
}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2))
print(out)
