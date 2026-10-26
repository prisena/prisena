#!/usr/bin/env python3
"""Build the exact, proof-only MIT artifact in a fresh owned temporary tree."""
import datetime
import hashlib
import json
import os
from pathlib import Path
import resource
import subprocess
import tarfile
import tempfile


def main():
    proof = Path(__file__).resolve().parents[1]
    manifest_path = proof / "native/mit-patch/source-manifest.json"
    manifest = json.loads(manifest_path.read_text())
    archive = Path(manifest["origin"]["localArchive"])
    patch = proof / "native/mit-patch/explicit-profile-cache-only.patch"
    digest = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
    assert digest(archive) == manifest["origin"]["sha256"]
    assert digest(patch) == manifest["patchSha256"]
    runtime = Path(tempfile.mkdtemp(prefix="prisena-mit-service-ticket-build-20261026.", dir="/private/tmp"))
    runtime.chmod(0o700)
    source, build, install = [runtime / name for name in ["source", "build", "install"]]
    source.mkdir()
    build.mkdir()
    (runtime / "config").mkdir()
    record = {
        "scope": "proof-only controlled MIT build; no application dependency adoption",
        "startedAtUtc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "runtime": str(runtime), "pid": os.getpid(),
        "archiveSha256": digest(archive), "patchSha256": digest(patch),
        "commands": [], "state": "extracting",
    }
    def save():
        (runtime / "build-record.json").write_text(json.dumps(record, indent=2) + "\n")
    save()
    print(json.dumps({"runtime": str(runtime), "record": str(runtime / "build-record.json")}), flush=True)
    try:
        with tarfile.open(archive) as tar:
            for member in tar.getmembers():
                path = Path(member.name)
                assert path.parts[0] == "krb5-1.22.2" and not path.is_absolute() and ".." not in path.parts
                destination = source.joinpath(*path.parts[1:])
                if member.isdir():
                    destination.mkdir(parents=True, exist_ok=True)
                    continue
                assert member.isfile(), (member.name, "nonregular archive member refused")
                destination.parent.mkdir(parents=True, exist_ok=True)
                destination.write_bytes(tar.extractfile(member).read())
                destination.chmod(member.mode & 0o777)
        for entry in manifest["files"]:
            assert digest(source / entry["path"]) == entry["originalSha256"]
        def command(phase, args, cwd, seconds):
            record["state"] = phase
            record["commands"].append({"phase": phase, "args": args, "cwd": str(cwd), "timeoutSeconds": seconds})
            save()
            with (runtime / (phase + ".log")).open("wb") as log:
                result = subprocess.run(args, cwd=cwd, stdout=log, stderr=subprocess.STDOUT, timeout=seconds)
            record["commands"][-1]["exitCode"] = result.returncode
            save()
            if result.returncode:
                raise RuntimeError(phase + " failed; see owned log")
        resource.setrlimit(resource.RLIMIT_FSIZE, (32 * 1024 * 1024, 32 * 1024 * 1024))
        command("patch", ["/usr/bin/patch", "--batch", "--forward", "-p1", "-i", str(patch)], source, 30)
        for entry in manifest["files"]:
            assert digest(source / entry["path"]) == entry["modifiedSha256"]
        configure = [str(source / "src/configure"), "--prefix=" + str(install),
                     "--sysconfdir=" + str(runtime / "config"), "--enable-shared", "--disable-static",
                     "--without-tcl", "--without-system-verto", "--without-libedit", "--disable-nls",
                     "CFLAGS=-O2 -DPRISENA_GSS_EXPLICIT_PROFILE_PROOF"]
        command("configure", configure, build, 180)
        command("make", ["/usr/bin/make", "-j3"], build, 900)
        command("install", ["/usr/bin/make", "install"], build, 180)
        record["librarySha256"] = {str(path.relative_to(install)): digest(path)
                                    for path in sorted((install / "lib").glob("*.dylib")) if path.is_file()}
        record["state"] = "complete"
    except Exception as error:
        record["state"] = "failed"
        record["errorType"] = type(error).__name__
        record["error"] = str(error)
        raise
    finally:
        record["finishedAtUtc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        save()
    print(json.dumps({"state": record["state"], "prefix": str(install), "libraries": len(record["librarySha256"])}), flush=True)


if __name__ == "__main__":
    main()
