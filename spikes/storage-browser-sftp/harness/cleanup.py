"""Bounded cleanup of one SFTP harness run; never emits raw Docker output."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess


def cleanup(docker, owner, image, keep_image, work, timeout=30):
    if not re.fullmatch(r"[0-9a-f]{32}", owner):
        raise ValueError("invalid fixture owner token")
    label = f"label=org.prisena.sftp-fixture.owner={owner}"
    containers = ["ps", "-aq", "--no-trunc", "--filter", label]
    errors = []
    remaining = None
    def attempt(phase, args):
        try:
            result = subprocess.run([docker, *args], capture_output=True, text=True, timeout=timeout)
        except (OSError, subprocess.TimeoutExpired) as error:
            errors.append({"phase": phase, "failure": type(error).__name__})
            return None
        if result.returncode:
            errors.append({"phase": phase, "exit": result.returncode})
            return None
        return result
    try:
        result = attempt("find-containers", containers)
        if result is not None:
            for identity in result.stdout.split():
                if re.fullmatch(r"[0-9a-f]{64}", identity):
                    attempt("remove-container", ["rm", "-f", "-v", identity])
                else:
                    errors.append({"phase": "find-containers", "failure": "invalidIdentity"})
        if not keep_image:
            result = attempt("find-images", ["image", "ls", "--filter", label,
                                            "--format", "{{.Repository}}:{{.Tag}}"])
            if result is not None and image in result.stdout.split():
                attempt("remove-image", ["image", "rm", image])
        result = attempt("verify-containers", containers)
        if result is not None:
            remaining = result.stdout.strip().splitlines()
    finally:
        try:
            if work.is_symlink() or work.is_file():
                work.unlink()
            elif work.exists():
                shutil.rmtree(work)
            if os.path.lexists(work):
                errors.append({"phase": "remove-local", "failure": "stillExists"})
        except OSError as error:
            errors.append({"phase": "remove-local", "failure": type(error).__name__})
    return {"released": not errors and remaining == [], "remaining_containers": remaining, "errors": errors}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--docker", required=True)
    parser.add_argument("--owner", required=True)
    parser.add_argument("--image", required=True)
    parser.add_argument("--keep-image", choices=["0", "1"], required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    result = cleanup(args.docker, args.owner, args.image, args.keep_image == "1", args.work)
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(result, indent=2) + "\n")
    raise SystemExit(0 if result["released"] else 1)


if __name__ == "__main__":
    main()
