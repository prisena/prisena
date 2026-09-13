"""Run the actual Tauri IPC harness; no mocked format/provider implementation."""
import json
import subprocess
import sys
from pathlib import Path
from verify import verify

def smoke(project, targets, output, previous=None):
    project = Path(project).resolve()
    output = Path(output).resolve()
    output.mkdir(parents=True, exist_ok=False)
    repo = project.parent.parent
    for mode, target in targets.items():
        binary = Path(target) / "debug" / f"comparison-{mode}"
        for fixture in ["partitioned_buckets", "showcase_pk_dv"]:
            with (output / f"{mode}-{fixture}.json").open("w") as stdout:
                subprocess.run([str(binary), str(repo / "test-data/paimon" / fixture)],
                               stdout=stdout, check=True, timeout=120)
        denied = subprocess.run([str(binary), str(repo / "test-data/paimon/orc_append")],
                                capture_output=True, text=True, timeout=120)
        assert denied.returncode != 0 and "external ORC/Avro" in denied.stderr, denied.stderr
        (output / f"{mode}-external-child-rejection.txt").write_text(denied.stderr)
    result = verify(output, previous)
    (output / "summary.json").write_text(json.dumps(result, indent=2) + "\n")
    return result

if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("usage: smoke.py DIRECT_TARGET INJECTED_TARGET NEW_OUTPUT")
    print(json.dumps(smoke(Path(__file__).resolve().parent,
          {"direct":Path(sys.argv[1]).resolve(), "injected":Path(sys.argv[2]).resolve()},
          Path(sys.argv[3])), indent=2))
