#!/usr/bin/env python3
"""Check published source against the historical native matrix, without services."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_path(relative):
    path = Path(relative)
    if path.is_absolute() or ".." in path.parts:
        raise ValueError("non-relative source identity")
    target = ROOT / path
    if not target.is_file() or target.is_symlink():
        raise ValueError("missing source; run the explicit-archive client bootstrap first")
    return target


def main():
    final = json.loads((ROOT / "runtime/evidence/native-matrix.json").read_text())["matrix"]
    first = json.loads((ROOT / "evidence/rejected-first-matrix.json").read_text())
    artifact = json.loads((ROOT / "evidence/native-artifact-cohort.json").read_text())
    stock = json.loads((ROOT / "runtime/evidence/stock-control.json").read_text())["record"]
    for relative, expected in final["sourceSha256"].items():
        if digest(source_path(relative)) != expected:
            raise ValueError("final captured source mismatch: " + relative)
    for relative, expected in artifact["nativeSourceSha256"].items():
        if digest(source_path(relative)) != expected:
            raise ValueError("native captured source mismatch: " + relative)
    if not (final["binarySha256"] == stock["binarySha256"]
            == artifact["artifactSha256"]["final-native-proof"]):
        raise ValueError("final matrix/stock/artifact binary identities disagree")
    changed = [relative for relative, expected in first["sourceSha256"].items()
               if expected != final["sourceSha256"].get(relative)]
    if sorted(changed) != ["client/vendor/hdfs-native/src/security/gssapi.rs",
                           "client/vendor/hdfs-native/src/security/proof.rs"]:
        raise ValueError("unexpected rejected/final source difference")
    with tempfile.TemporaryDirectory(prefix="prisena-hdfs-retry-source-") as temporary:
        destination = Path(temporary)
        for relative in changed:
            path = destination / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(source_path(relative).read_bytes())
        result = subprocess.run(
            ["/usr/bin/patch", "--batch", "--fuzz=0", "-R", "-p1", "-i",
             str(ROOT / "evidence/historical-retry-terminal-fix.patch")],
            cwd=destination, capture_output=True, timeout=10, check=False)
        if result.returncode:
            raise ValueError("historical reverse patch failed")
        for relative in changed:
            if digest(destination / relative) != first["sourceSha256"][relative]:
                raise ValueError("rejected captured source mismatch: " + relative)
    print(json.dumps({"capturedRustSourcesVerified": len(final["sourceSha256"]),
                      "capturedNativeSourcesVerified": len(artifact["nativeSourceSha256"]),
                      "rejectedSourceDeltaVerified": len(changed),
                      "nativeCasesRerun": False, "applicationAcceptance": False}))


if __name__ == "__main__":
    main()
