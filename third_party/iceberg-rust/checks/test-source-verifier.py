#!/usr/bin/env python3
"""Real inventory refusals over disposable copies; never edits selected sources."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

SOURCE = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core-archive", type=Path, required=True)
    parser.add_argument("--provider-archive", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    results = []
    with tempfile.TemporaryDirectory(prefix="prisena-iceberg-source-refusals-") as temporary:
        root = Path(temporary)
        for name in ("iceberg-rust", "datafusion-iceberg"):
            shutil.copytree(SOURCE / name, root / name, symlinks=True,
                            ignore=shutil.ignore_patterns("checks"))
        command = ["python3", str(root / "iceberg-rust/verify-source.py"),
                   "--core-archive", str(args.core_archive.resolve()),
                   "--provider-archive", str(args.provider_archive.resolve())]

        def run(name, accepted):
            result = subprocess.run(command, capture_output=True, text=True)
            results.append({"name": name, "exitCode": result.returncode,
                            "stdout": result.stdout, "stderr": result.stderr})
            if (result.returncode == 0) != accepted:
                args.output.write_text(json.dumps(results, indent=2) + "\n")
                raise AssertionError(f"{name}: unexpected exit {result.returncode}")

        run("exact-source", True)
        # A fresh Git checkout may have different group-write bits. Git records
        # executable/kind modes; normal umask changes are not source mutation.
        for name in ("iceberg-rust", "datafusion-iceberg"):
            for path in (root / name).rglob("*"):
                if path.is_file() and not path.is_symlink():
                    path.chmod(0o755 if path.stat().st_mode & 0o111 else 0o644)
        run("git-checkout-permissions", True)
        path = root / "iceberg-rust/crates/iceberg/src/spec/manifest/checked_records.rs"
        original = path.read_bytes()
        path.write_bytes(original + b"\n// forged source\n")
        run("changed-checked-source", False)
        path.write_bytes(original)
        path = root / "datafusion-iceberg/Cargo.toml"
        original = path.read_bytes()
        path.unlink()
        run("missing-upstream-manifest", False)
        path.write_bytes(original)
        path.chmod(0o755)
        run("changed-git-executable-mode", False)
        path.chmod(0o644)
        path = root / "iceberg-rust/crates/iceberg/src/uninventoried.rs"
        path.write_text("// uninventoried source\n")
        run("extra-source", False)
        path.unlink()
        path = root / "iceberg-rust/bindings/python/LICENSE"
        original_target = path.readlink()
        path.unlink()
        path.symlink_to("/etc/passwd")
        run("outward-symlink", False)
        path.unlink()
        path.symlink_to(original_target)
        path = root / "datafusion-iceberg/checked-records.patch"
        original = path.read_bytes()
        path.write_bytes(original + b"\n")
        run("changed-exact-patch", False)
        path.write_bytes(original)
        run("restored-source", True)
    args.output.write_text(json.dumps(results, indent=2) + "\n")
    print(f"Iceberg source verifier: {len(results)} real acceptance/refusal cases passed")


if __name__ == "__main__":
    main()
