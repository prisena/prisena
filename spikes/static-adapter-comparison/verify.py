"""Compare native outcomes without rewriting retained raw evidence."""
import json
import re
import sys
from pathlib import Path

def normalized(value):
    # Only process-local native arena/session prefixes are substituted.
    # Sequence suffixes, reference equality and payload order survive.
    identities = {}
    pattern = re.compile(r"\b(?:arena|session)-[0-9a-f]+-[0-9a-f]+")
    def walk(item):
        if isinstance(item, str):
            def replace(match):
                key = match.group(0)
                return identities.setdefault(key, f"OPAQUE-{len(identities)}")
            return pattern.sub(replace, item)
        if isinstance(item, list):
            return [walk(child) for child in item]
        if isinstance(item, dict):
            return {key: walk(child) for key, child in item.items()}
        return item
    return walk(value)

def evidence(report):
    value = dict(report)
    for name in ["query", "rows"]:
        run = report[name]
        plan = run["planEvidence"]
        assert plan["producer"]["engineVersion"] == "54.1.0"
        assert [a["phase"]["nativeId"] for a in plan["artifacts"]] == [
            "logical.unoptimized", "logical.optimized", "physical.planned", "physical.executed"]
        # Native metrics vary; raw JSON retains them. Compare values and counts.
        value[name] = {k: v for k, v in run.items() if k != "planEvidence"}
    assert report["query"]["runId"] != report["rows"]["runId"]
    assert report["closed"] == {"closed": True}
    assert len(report["rejectedWrites"]) == 3
    assert report["target"]["coverage"]["kind"] == "complete"
    return normalized(value)

def verify(directory, previous=None):
    for fixture in ["partitioned_buckets", "showcase_pk_dv"]:
        reports = {
            mode: json.loads((directory / f"{mode}-{fixture}.json").read_text())
            for mode in ["direct", "injected"]
        }
        left, right = [evidence(reports[mode]) for mode in ["direct", "injected"]]
        assert left == right, f"composition changed native evidence for {fixture}"
        if fixture == "showcase_pk_dv":
            # Production core's showcase DV Query test expects these survivors.
            for report in reports.values():
                assert report["rows"]["rows"] == [["1", "a1"], ["2", "b2"], ["3", "c1"]]
                assert report["query"]["rows"] == [["3", "6"]]
                assert report["current"]["targetRevision"]["snapshotId"] == "5"
        if previous:
            for mode in reports:
                old = json.loads((previous / f"{mode}-{fixture}.json").read_text())
                assert evidence(old) == evidence(reports[mode]), (
                    "implementation-only refactor changed evidence", fixture, mode)
    return {"passed": True, "compositions": ["direct", "injected"],
            "fixtures": ["partitioned_buckets", "showcase_pk_dv"],
            "tauri": "generated command over MockRuntime; no native Window acceptance"}

if __name__ == "__main__":
    result = verify(Path(sys.argv[1]), Path(sys.argv[2]) if len(sys.argv) > 2 else None)
    print(json.dumps(result, indent=2))
