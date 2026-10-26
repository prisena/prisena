#!/usr/bin/env python3
"""Capture a finite native-service-ticket matrix against one owned fixture."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import time


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runtime", required=True)
    parser.add_argument("--binary", required=True)
    args = parser.parse_args()
    runtime = Path(args.runtime).resolve()
    if runtime.parent != Path("/private/tmp") or not runtime.name.startswith("prisena-hdfs-service-ticket-proof-"):
        raise SystemExit("owned runtime required")
    contract = json.loads((runtime / "contract.json").read_text())
    output = runtime / ("native-cases-" + datetime.datetime.now(datetime.timezone.utc).strftime("%H%M%S"))
    output.mkdir(mode=0o700)
    binary = output / "native-proof"
    shutil.copy2(Path(args.binary).resolve(), binary)
    digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
    source = Path(__file__).resolve().parents[1]
    files = list((source / "client/src").rglob("*.rs")) + [source / "client/build.rs", source / "client/Cargo.toml", source / "client/Cargo.lock"]
    files += list((source / "client/vendor/hdfs-native").rglob("*.rs"))
    record = {"scope": "finite native GSS service-ticket experiment; no application acceptance",
              "binarySha256": digest(binary), "output": str(output),
              "sourceSha256": {str(p.relative_to(source)): digest(p) for p in sorted(files)}, "cases": []}
    for path in files:
        snapshot = output / "source-snapshot" / path.relative_to(source)
        snapshot.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(path, snapshot)
    cases = [("reader-positive", "reader", "ranges"), ("permission-denied", "denied", "ranges"),
             ("tamper-nn", "reader", "tamper-nn"), ("tamper-dn", "reader", "tamper-dn"),
             ("replay-nn", "reader", "replay-nn"), ("replay-dn", "reader", "replay-dn"),
             ("invalid-block-token", "reader", "invalid-token"), ("expired-service-ticket", "shortreader", "expired")]
    for name, identity, operation in cases:
        principal = identity + "@" + contract["realm"]
        command = [str(binary), "host", contract["hostProfile"], contract["hostKeytabs"][identity],
                   principal, contract["workerProfile"], str(runtime / "worker-input/expected.parquet"), operation, "true"]
        started = time.time()
        result = subprocess.run(command, capture_output=True, timeout=80, check=False)
        if len(result.stdout) + len(result.stderr) > 1048576:
            raise RuntimeError("finite console budget exceeded")
        # Native code emits only fixed tags, principal/algorithm metadata and counts.
        events = [json.loads(line) for line in result.stdout.decode().splitlines() if line.strip()]
        row = {"name": name, "identity": identity, "operation": operation, "confined": True,
               "startedUnix": started, "finishedUnix": time.time(), "exitCode": result.returncode,
               "events": events, "stderrBytes": len(result.stderr),
               "stderrSha256": hashlib.sha256(result.stderr).hexdigest()}
        (output / (name + ".json")).write_text(json.dumps(row, indent=2) + "\n")
        record["cases"].append(row)
        (output / "matrix.json").write_text(json.dumps(record, indent=2) + "\n")
        print(json.dumps({"case": name, "exitCode": result.returncode, "eventCount": len(events), "output": str(output)}), flush=True)
    print(json.dumps({"matrix": str(output / "matrix.json"), "caseCount": len(record["cases"])}), flush=True)


if __name__ == "__main__":
    main()
