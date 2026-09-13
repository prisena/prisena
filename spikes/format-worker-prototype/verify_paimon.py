"""Native worker oracle against checked-in Java-reference Paimon fixtures."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import shutil
import tempfile
import tomllib

root = Path(__file__).resolve().parents[2]
out = Path(__file__).resolve().parent / "results" / "paimon-v4"
out.mkdir(parents=True, exist_ok=True)
host, worker = map(Path, sys.argv[1:3])
def external_identities(path):
    packages = tomllib.loads(path.read_text())["package"]
    return {(p["name"], p["version"], p["source"], p.get("checksum", "")) for p in packages if "source" in p}
spike_identities = external_identities(Path(__file__).resolve().parent / "Cargo.lock")
root_identities = external_identities(root / "Cargo.lock")
assert not spike_identities - root_identities, sorted(spike_identities - root_identities)
expected = {
    "append_only": [[str(i), chr(96 + i)] for i in range(1, 6)],
    "partitioned_buckets": [["east", str(i), "e2-new" if i == 2 else f"e{i}"] for i in range(1, 7)]
        + [["west", str(i), f"w{i}"] for i in range(2, 8)],
    "orc_append": [[str(i), chr(96 + i)] for i in range(1, 4)],
    "avro_append": [[str(i), chr(96 + i)] for i in range(1, 5)],
}
summaries = {}
failures = {}
for scenario in ["missing_latest", "invalid_latest", "maximum_latest", "stale_latest_with_n_plus_one"]:
    with tempfile.TemporaryDirectory(prefix="prisena-worker-authority-") as temp:
        fixture = Path(temp) / "table"
        shutil.copytree(root / "test-data/paimon/append_only", fixture)
        latest = fixture / "snapshot/LATEST"
        if scenario == "missing_latest":
            latest.unlink()
        elif scenario == "invalid_latest":
            latest.write_text("not-a-snapshot\n")
        elif scenario == "maximum_latest":
            latest.write_text("9223372036854775807\n")
        else:
            number = int(latest.read_text().strip())
            snapshot = json.loads((fixture / f"snapshot/snapshot-{number}").read_text())
            snapshot["id"] = number + 1
            (fixture / f"snapshot/snapshot-{number + 1}").write_text(json.dumps(snapshot))
        process = subprocess.run([str(host), str(worker), str(fixture), "descriptor", "--paimon"], text=True, capture_output=True, timeout=100)
        assert process.returncode != 0, (scenario, process.stdout)
        assert not process.stdout.strip(), (scenario, "unexpected published Session JSON")
        assert str(fixture) not in process.stderr and temp not in process.stderr and str(root) not in process.stderr
        failures[scenario] = {"exitCode":process.returncode, "publishedSession":False, "stderr":process.stderr.strip()}
for name, rows in expected.items():
    fixture = root / "test-data" / "paimon" / name
    process = subprocess.run([str(host), str(worker), str(fixture), "descriptor", "--paimon"], text=True, capture_output=True, timeout=100)
    (out / f"{name}.stderr").write_text(process.stderr)
    assert process.returncode == 0, (name, process.stderr)
    report = json.loads(process.stdout)
    (out / f"{name}.json").write_text(json.dumps(report, indent=2) + "\n")
    assert report["hello"]["version"] == 4
    assert report["hello"]["formats"] == ["parquet", "csv", "paimon"]
    assert report["shutdownReaped"]
    assert report["opened"]["local_io"]["captureMetadataBytes"] == report["opened"]["reads"]["bytes"]
    assert report["opened"]["counts"]["sourceOwner"]["opaqueHandles"] == 1
    assert report["opened"]["counts"]["opaqueHandles"] >= 1
    assert report["opened"]["counts"]["sourceOwner"]["retainedBytes"] > 0
    assert len(report["rejectedWrites"]) == 3
    count, complete = [query["response"]["result"] for query in report["queries"]]
    assert count["rows"] == [[str(len(rows))]], (name, count["rows"])
    assert complete["totalRows"] == len(rows)
    assert sorted(complete["rows"]) == sorted(rows), (name, complete["rows"])
    for projection in report["retainedProjections"]:
        assert projection["reads"] == report["opened"]["reads"]
    child_view = "orc_stripes" if name == "orc_append" else "avro_blocks" if name == "avro_append" else "parquet_row_groups"
    children = [p for p in report["retainedProjections"] if p["view"] == child_view]
    assert children, name
    assert all(p["evidence"]["total"] > 0 for p in children)
    resources = report["opened"]["counts"]["paimonResources"]
    if name == "orc_append":
        assert resources["physicalStructureRetainedBytes"] > 0 and resources["orcNormalizedRecords"] > 0
    if name == "avro_append":
        assert resources["physicalStructureRetainedBytes"] > 0 and resources["avroBlocks"] > 0
    wire = json.dumps(report)
    assert str(root) not in wire and str(fixture) not in wire and "/Users/" not in wire
    summaries[name] = {"rows":len(rows), "childViews":len(children), "openReads":report["opened"]["reads"], "workerReads":report["workerReads"], "brokerReads":report["brokerReads"], "closure":report["opened"]["counts"]["closure"], "wallMicros":report["totalWallMicros"]}

process = subprocess.run([str(host), str(worker), str(root / "test-data/paimon/append_only"), "descriptor", "--paimon", "--cancel-held"], text=True, capture_output=True, timeout=100)
assert process.returncode == 0, process.stderr
cancel = json.loads(process.stdout)
(out / "cancellation.json").write_text(json.dumps(cancel, indent=2) + "\n")
terminal = cancel["cancellations"][0]["terminal"]
accepted = cancel["cancellations"][0]["accepted"]
assert accepted["ownership"]["reads"]["active"] > 0
assert terminal["joined"] and terminal["runtime_dropped"]
assert terminal["ownership"]["reads"]["active"] == 0
assert terminal["ownership"]["work"]["active"] == 0
assert cancel["queries"][0]["response"]["result"]["rows"] == [["5"]]

summary = {"passed":True, "protocolVersion":4, "hostSha256":hashlib.sha256(host.read_bytes()).hexdigest(), "workerSha256":hashlib.sha256(worker.read_bytes()).hexdigest(), "fixtures":summaries, "failClosed":failures, "cancellation":cancel["cancellations"][0]}
summary["lockIdentitySubset"] = {"externalPackages":len(spike_identities), "missingFromRoot":0, "fields":["name", "version", "source/revision", "checksum"]}
(out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
print(json.dumps(summary, indent=2))
