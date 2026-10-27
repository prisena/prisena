#!/usr/bin/env python3
"""Prepare/build clean v3 proof MIT from an explicit archive into a new owned tree.

No downloads, global installs, services or application dependency adoption.
Historical v2 failure/v3 incremental records are retained separately in history/.
"""
import argparse
import datetime
import json
import os
from pathlib import Path
import resource
import subprocess
import sys

PROOF = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PROOF / "client"))
import bootstrap as sources  # noqa: E402; adjacent stdlib-only archive helper

ARCHIVE_SHA256 = "3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13"
ARCHIVE_BYTES = 8747729


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=Path, help="explicit MIT krb5-1.22.2.tar.gz")
    parser.add_argument("--output", required=True, help="new absolute owner-controlled directory; must not exist")
    parser.add_argument("--prepare-only", action="store_true", help="validate/extract/patch without compiling")
    parser.add_argument("--compare-source", type=Path, help="compare reconstructed source to a prior source tree")
    parser.add_argument("--jobs", type=int, choices=range(1, 5), default=3, help="parallel make jobs (1-4)")
    args = parser.parse_args()
    manifest_path = PROOF / "native/mit-patch/source-manifest.json"
    manifest = json.loads(manifest_path.read_text())
    archive = args.archive
    patch = PROOF / "native/mit-patch/explicit-profile-cache-only.patch"
    sources.require(archive.is_absolute() and archive.is_file() and not archive.is_symlink(),
                    "archive must be an explicit absolute regular file")
    sources.require(archive.stat().st_size == ARCHIVE_BYTES
                    and manifest["origin"]["sha256"] == ARCHIVE_SHA256
                    and sources.digest(archive) == ARCHIVE_SHA256, "MIT archive identity mismatch")
    sources.require(sources.digest(patch) == manifest["patchSha256"], "MIT patch identity mismatch")
    runtime = sources.new_output(args.output)
    source, build, install = [runtime / name for name in ("source", "build", "install")]
    build.mkdir()
    (runtime / "config").mkdir()
    record = {"scope": "clean v3 finite proof build; no application dependency adoption",
              "appAcceptance": False, "buildKind": "fresh-v3-no-incremental-repair",
              "startedAtUtc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
              "runtime": str(runtime), "pid": os.getpid(), "archive": str(archive),
              "archiveSha256": ARCHIVE_SHA256, "archiveBytes": ARCHIVE_BYTES,
              "patchSha256": sources.digest(patch), "manifestSha256": sources.digest(manifest_path),
              "builderSha256": sources.digest(Path(__file__)),
              "extractionHelperSha256": sources.digest(Path(sources.__file__)),
              "commands": [], "state": "extracting"}

    def save():
        temporary = runtime / "build-record.json.tmp"
        temporary.write_text(json.dumps(record, indent=2) + "\n")
        temporary.replace(runtime / "build-record.json")

    def command(phase, command_args, cwd, seconds):
        record["state"] = phase
        record["commands"].append({"phase": phase, "args": command_args, "cwd": str(cwd),
                                    "timeoutSeconds": seconds})
        save()
        with (runtime / (phase + ".log")).open("xb") as log:
            result = subprocess.run(command_args, cwd=cwd, stdout=log, stderr=subprocess.STDOUT,
                                    timeout=seconds, check=False)
        record["commands"][-1]["exitCode"] = result.returncode
        save()
        sources.require(result.returncode == 0, phase + " failed; see owned log")

    save()
    print(json.dumps({"runtime": str(runtime), "record": str(runtime / "build-record.json")}), flush=True)
    try:
        original = sources.extract_archive(archive, source, "krb5-1.22.2", max_members=6000,
                    max_bytes=64 * 1024 * 1024, max_file_bytes=4 * 1024 * 1024,
                    allowed_modes=(0o664, 0o775), archive_sha256=ARCHIVE_SHA256,
                    max_archive_bytes=ARCHIVE_BYTES)
        sources.write_json(runtime / "original-source-inventory.json", original)
        changes = manifest["files"]
        sources.require(len(changes) == 7 and len({entry["path"] for entry in changes}) == 7,
                        "expected seven-file MIT proof patch")
        for entry in changes:
            name = sources.safe_relative(entry["path"]).as_posix()
            sources.require(original.get(name, {}).get("sha256") == entry["originalSha256"],
                            "MIT original file identity mismatch")
        patch_tool = sources.apply_patch(source, patch, runtime / "patch.log")
        record["patchExecutable"] = patch_tool
        modified = sources.inventory(source)
        expected_hashes = {name: entry["sha256"] for name, entry in original.items()}
        for entry in changes:
            expected_hashes[entry["path"]] = entry["modifiedSha256"]
        sources.require({name: entry["sha256"] for name, entry in modified.items()} == expected_hashes,
                        "complete patched MIT inventory mismatch")
        changed_names = {entry["path"] for entry in changes}
        sources.require(all(modified[name] == entry for name, entry in original.items()
                            if name not in changed_names), "unpatched MIT source/mode changed")
        sources.require(all(modified[name]["mode"] == entry["mode"] for name, entry in original.items()),
                        "original MIT file mode changed")
        sources.write_json(runtime / "patched-source-inventory.json", modified)
        record.update({"sourceFiles": len(modified), "fullSourceInventoryVerified": True,
                       "originalPublishedFilesAndLicensesPreserved": True,
                       "patchedSourceInventorySha256": sources.digest(runtime / "patched-source-inventory.json"),
                       "comparisonPerformed": args.compare_source is not None})
        if args.compare_source is not None:
            sources.require(modified == sources.inventory(args.compare_source),
                            "reconstructed MIT source differs from comparison tree")
            record["comparisonMatched"] = True
        if args.prepare_only:
            record["state"] = "prepared"
        else:
            resource.setrlimit(resource.RLIMIT_FSIZE, (32 * 1024 * 1024, 32 * 1024 * 1024))
            configure = [str(source / "src/configure"), "--prefix=" + str(install),
                         "--sysconfdir=" + str(runtime / "config"), "--enable-shared", "--disable-static",
                         "--without-tcl", "--without-system-verto", "--without-libedit", "--disable-nls",
                         "CFLAGS=-O2 -DPRISENA_GSS_EXPLICIT_PROFILE_PROOF"]
            command("configure", configure, build, 180)
            command("make", ["/usr/bin/make", "-j" + str(args.jobs)], build, 900)
            command("install", ["/usr/bin/make", "install"], build, 180)
            libraries = {}
            for path in sorted((install / "lib").glob("*.dylib")):
                if not path.is_file():
                    continue
                entry = {"sha256": sources.digest(path), "bytes": path.stat().st_size}
                if path.is_symlink():
                    sources.require(path.resolve().is_relative_to(install), "installed library symlink escapes prefix")
                    entry["symlink"] = os.readlink(path)
                libraries[path.relative_to(install).as_posix()] = entry
            sources.require(bool(libraries), "no macOS MIT libraries installed")
            record["libraries"] = libraries
            record["state"] = "complete"
    except Exception as error:
        record["state"] = "failed"
        record["errorType"] = type(error).__name__
        record["error"] = str(error)
        raise
    finally:
        record["finishedAtUtc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        save()
    print(json.dumps({"state": record["state"], "prefix": str(install),
                      "libraries": len(record.get("libraries", {}))}), flush=True)


if __name__ == "__main__":
    main()
