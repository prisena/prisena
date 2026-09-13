"""Compare actual native outcomes; no synthetic plans, batches, or counts."""
import json
from pathlib import Path

out = Path(__file__).resolve().parent / "results"
reports = {name: json.loads((out / f"{name}.json").read_text()) for name in
           ["descriptor", "proxy", "rebuilt-descriptor", "rebuilt-proxy"]}
baseline = reports["descriptor"]
for name, report in reports.items():
    assert report["shutdownReaped"]
    # Every real Open mints its own opaque Session id. Compare its evidence,
    # preserving the distinct id in the raw report rather than rewriting it.
    assert {k: v for k, v in report["opened"]["overview"].items() if k not in {"sessionId", "warnings"}} == {
        k: v for k, v in baseline["opened"]["overview"].items() if k not in {"sessionId", "warnings"}
    }
    for key in ["rowGroups", "columnChunks", "pages"]:
        assert report["opened"]["counts"][key] == baseline["opened"]["counts"][key]
    assert report["retainedProjection"]["page"] == baseline["retainedProjection"]["page"]
    assert report["retainedProjection"]["reads"] == report["opened"]["reads"]
    for query, expected in zip(report["queries"], baseline["queries"], strict=True):
        actual = query["response"]["result"]
        reference = expected["response"]["result"]
        for key in ["columns", "rows", "totalRows", "totalBatches", "batches"]:
            assert actual[key] == reference[key], (name, key)
        assert query["sourceReads"] == expected["sourceReads"]
        assert actual["planEvidence"]["producer"]["engineVersion"] == "54.1.0"
    expected_rows = report["opened"]["overview"]["rowCount"]
    assert sum(int(row[1]) for row in report["queries"][0]["response"]["result"]["rows"]) == expected_rows
    drained = report["queries"][1]["response"]["result"]
    assert drained["totalRows"] == expected_rows
    assert len(drained["rows"]) == min(32, expected_rows)
    assert len(report["rejectedWrites"]) == 3
    assert report["hello"]["version"] == 4
    assert report["hello"]["formats"] == ["parquet", "csv", "paimon"]
    assert report["hello"]["build"] == ("rebuild-proof" if name.startswith("rebuilt") else "baseline")

before = [line.split()[0] for line in (out / "baseline-sha256.txt").read_text().splitlines()]
after = [line.split()[0] for line in (out / "rebuilt-sha256.txt").read_text().splitlines()]
assert before[0] == after[0], "worker rebuild changed host executable"
assert before[1] != after[1], "worker rebuild proof did not change worker executable"
graph = (out / "host-dependencies.txt").read_text()
assert all(name not in graph for name in ["datafusion", "arrow", "prisena-core", "prisena-parquet", "tauri"])

summary = {
    "passed": True,
    "fixtureRows": baseline["opened"]["overview"]["rowCount"],
    "hostSha256": before[0],
    "baselineWorkerSha256": before[1],
    "rebuiltWorkerSha256": after[1],
    "runs": {
        name: {
            "startupMicros": report["startupMicros"],
            "openWallMicros": report["openWallMicros"],
            "projectionWorkerMicros": report["retainedProjection"]["elapsed_micros"],
            "queryWallMicros": [q["wallMicros"] for q in report["queries"]],
            "queryReads": [q["sourceReads"] for q in report["queries"]],
            "openReads": report["opened"]["reads"],
            "openAlgorithm": report["opened"]["algorithm"],
            "openReadUnit": report["opened"]["read_unit"],
            "localFileIO": report["opened"]["local_io"],
            "totalReads": report["workerReads"],
            "brokerReads": report["brokerReads"],
        } for name, report in reports.items()
    },
    "note": "Single warm samples. FD Open uses native File seek/prefix64 capture; proxy Open uses random-access column blocks, so Open is not a transport-only comparison. Query uses the same native scan adapter."
}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2))
