#!/usr/bin/env python3
"""Check the preserved stock-suite source/output identities without rerunning it."""
from pathlib import Path
import hashlib
import json

root = Path(__file__).resolve().parents[1]
combined = json.loads((root / "runtime/probe-results.json").read_text())
report = {"cohorts": [], "sameClassControl": False, "documentationReferences": "passed"}
for name in ["observed-cohort.json", "control-observed-cohort.json"]:
    cohort = json.loads((root / "runtime" / name).read_text())
    row = {"record": name, "javaSources": 0, "runtimeSources": 0, "outputs": 0, "jsonCases": 0}
    for relative, expected in cohort.get("sourceSha256", {}).items():
        path = root / "java" / relative
        actual = hashlib.sha256(path.read_bytes()).hexdigest()
        assert actual == expected, (name, relative, expected, actual)
        row["javaSources"] += 1
    for relative, expected in cohort.get("runtimeSourceSha256", {}).items():
        captured_runner = "recorded-suite-runner.py" if name == "observed-cohort.json" else "recorded-control-runner.py"
        actual_name = captured_runner if relative == "run_container.py" else relative
        path = root / "runtime" / actual_name
        actual = hashlib.sha256(path.read_bytes()).hexdigest()
        assert actual == expected, (name, relative, expected, actual)
        row["runtimeSources"] += 1
    output = None
    for argument in cohort["dockerCreateArguments"]:
        if "target=/owned-output" in argument:
            output = Path(argument.split("source=", 1)[1].split(",target=", 1)[0])
    assert output is not None
    for relative, expected in cohort["outputSha256"].items():
        path = output / relative
        actual = hashlib.sha256(path.read_bytes()).hexdigest()
        assert actual == expected, (name, relative, expected, actual)
        row["outputs"] += 1
        if relative.endswith(".jsonl"):
            parsed = [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
            assert parsed == combined["records"][relative], (name, relative, "combined JSON mismatch")
            row["jsonCases"] += 1
    report["cohorts"].append(row)
suite = json.loads((root / "runtime/observed-cohort.json").read_text())
class_hash = suite["outputSha256"]["classes/ProvidersProbe.class"]
assert class_hash == combined["ntlmControlClassSha256"]
report["sameClassControl"] = True
report["classSha256"] = class_hash
results_doc = (root / "java/RESULTS.md").read_text()
for expected in [
    suite["sourceSha256"]["ProvidersProbe.java"],
    suite["sourceSha256"]["run.sh"],
    class_hash,
]:
    assert expected in results_doc, ("Java RESULTS missing full SHA", expected)
for name in ["probe-results.json", "observed-cohort.json", "control-observed-cohort.json", "cleanup-receipt.json"]:
    assert (root / "runtime" / name).is_file(), name
print(json.dumps(report, indent=2))
