#!/usr/bin/env python3
"""Positive-only public zero-key MIT FILE format oracle; no authentication or network."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import stat
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
PREDECESSOR = HERE.parent / "loading/verification.json"
LIBRARIES = (
    "libgssapi_krb5.2.2.dylib", "libkrb5.3.3.dylib", "libk5crypto.3.1.dylib",
    "libkrb5support.1.1.dylib", "libcom_err.3.0.dylib",
)
NAMES = (
    "base", "kvno32", "zero-kvno-word", "padding-1", "padding-3",
    "padding-after-word", "hole-before", "zero-end", "zero-tail", "mixed-duplicates",
)
SYMBOLS = {
    "krb5_init_context_profile", "profile_get_string", "profile_init_vtable",
    "profile_release", "krb5_kt_resolve", "krb5_kt_get_type",
    "krb5_kt_start_seq_get", "krb5_kt_next_entry", "krb5_kt_end_seq_get",
    "krb5_kt_close", "krb5_free_keytab_entry_contents", "krb5_free_context",
}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def fixture_bytes(row):
    path = HERE / row["hex_path"]
    require(path.parent == HERE / "fixtures" and path.name == row["name"] + ".hex",
            "fixture allowlist path mismatch")
    value = bytes.fromhex(path.read_text())
    require(len(value) == row["bytes"] and hashlib.sha256(value).hexdigest() == row["sha256"],
            "positive fixture identity mismatch: " + row["name"])
    return value


def now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def run(command, output, env, directory, processes):
    # Own the Popen object explicitly: cleanup never infers reap from a deadline.
    state = {"name": output, "started": False, "reaped": False,
             "killRequested": False, "startedAtUtc": now()}
    processes.append(state)
    stdout = stderr = b""
    process = None
    failure = None
    try:
        process = subprocess.Popen(command, cwd=directory, env=env,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        state.update(started=True, pid=process.pid)
        try:
            stdout, stderr = process.communicate(timeout=30)
            state["returncode"] = process.wait(timeout=1)
            state["reaped"] = True
        except BaseException as error:
            failure = error
            state["interruption"] = type(error).__name__
            try:
                if process.poll() is None:
                    state["killRequested"] = True
                    process.kill()
                stdout, stderr = process.communicate(timeout=10)
                state["returncode"] = process.wait(timeout=1)
                state["reaped"] = True
            except BaseException as retirement_error:
                state["retirementFailure"] = type(retirement_error).__name__
                # A second bounded kill/wait is still an actual OS wait. If it
                # fails, the finally cleanup keeps files and reports uncertainty.
                try:
                    if process.poll() is None:
                        state["killRequested"] = True
                        process.kill()
                    state["returncode"] = process.wait(timeout=10)
                    state["reaped"] = True
                except BaseException as wait_error:
                    state["waitFailure"] = type(wait_error).__name__
    except BaseException as error:
        if failure is None:
            failure = error
        state["failure"] = type(error).__name__
    finally:
        state["finishedAtUtc"] = now()
        for pipe in (() if process is None else (process.stdout, process.stderr)):
            if pipe is not None:
                pipe.close()
        (directory / (output + ".stdout")).write_bytes(stdout)
        (directory / (output + ".stderr")).write_bytes(stderr)
    if failure is not None:
        raise failure
    require(state["reaped"] and state.get("returncode") == 0,
            output + " failed; fixed-output logs retained")
    return stdout.decode("utf-8")


def copy_snapshot(path, row):
    observation = {"path": str(path), "observedAtUtc": now(),
                   "expectedFixtureSha256": row["sha256"]}
    try:
        metadata = path.lstat()
    except FileNotFoundError:
        return {**observation, "absent": True}
    except OSError as error:
        return {**observation, "absent": None, "inspectionFailure": type(error).__name__}
    observation.update(absent=False, regular=stat.S_ISREG(metadata.st_mode),
                       mode=oct(stat.S_IMODE(metadata.st_mode)), uid=metadata.st_uid,
                       nlink=metadata.st_nlink, bytes=metadata.st_size,
                       device=metadata.st_dev, inode=metadata.st_ino)
    identity = (stat.S_ISREG(metadata.st_mode) and metadata.st_uid == os.getuid() and
                stat.S_IMODE(metadata.st_mode) == 0o600 and metadata.st_nlink == 1 and
                metadata.st_size == row["bytes"])
    observation["ownedRegular0600SingleLinkExpectedSize"] = identity
    if identity:
        try:
            observation["sha256"] = sha(path)
            observation["expectedHashMatches"] = observation["sha256"] == row["sha256"]
        except OSError as error:
            observation["inspectionFailure"] = type(error).__name__
    return observation


def earlier_copy_audit(rows):
    # Discovery and inspection only. Earlier runs are never deleted by this run.
    result = []
    for root in sorted(Path("/private/tmp").glob("prisena-keytab-file-oracle-*")):
        try:
            metadata = root.lstat()
            valid = (stat.S_ISDIR(metadata.st_mode) and metadata.st_uid == os.getuid() and
                     stat.S_IMODE(metadata.st_mode) == 0o700)
        except OSError:
            valid = False
        result.append({"root": str(root), "readOnly": True, "observedAtUtc": now(),
                       "owned0700Directory": valid,
                       "copies": [copy_snapshot(root / "fixtures" / (row["name"] + ".keytab"), row)
                                  for row in rows] if valid else []})
    return result


def cleanup_copies(records, runtime, processes):
    result = {"startedAtUtc": now(), "requiresKnownReap": True,
              "allStartedSubprocessesReaped": all(not p["started"] or p["reaped"] for p in processes),
              "copies": [], "failures": []}
    for record in records:
        row = {"name": record["name"], "bytes": record["bytes"], "sha256": record["sha256"]}
        path = runtime / (record["name"] + ".keytab")
        observation = {"path": str(path), "removed": False,
                       "createdByThisRun": record["created"], "checkedAtUtc": now()}
        try:
            metadata = path.lstat()
        except FileNotFoundError:
            observation.update(absent=True, absenceObservedAtUtc=now())
            result["copies"].append(observation)
            continue
        except OSError as error:
            observation.update(absent=None, failure=type(error).__name__)
            result["failures"].append(record["name"] + ":inspect")
            result["copies"].append(observation)
            continue
        try:
            require(result["allStartedSubprocessesReaped"], "subprocess reap unconfirmed")
            require(record["created"], "not created by this run")
            directory = runtime.lstat()
            require(stat.S_ISDIR(directory.st_mode) and directory.st_uid == os.getuid() and
                    stat.S_IMODE(directory.st_mode) == 0o700, "owned directory changed")
            descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
            with os.fdopen(descriptor, "rb") as stream:
                opened = os.fstat(stream.fileno())
                require(stat.S_ISREG(opened.st_mode) and opened.st_uid == os.getuid() and
                        stat.S_IMODE(opened.st_mode) == 0o600 and opened.st_nlink == 1 and
                        (opened.st_dev, opened.st_ino) == (record["device"], record["inode"]),
                        "owned inode/mode changed")
                require(opened.st_size == record["writtenBytes"], "owned write-prefix size changed")
                data = stream.read(record["writtenBytes"] + 1)
                observed_hash = hashlib.sha256(data).hexdigest()
                require(len(data) == record["writtenBytes"] and observed_hash == record["writtenSha256"],
                        "owned write-prefix hash changed")
                current = path.lstat()
                require((current.st_dev, current.st_ino) == (opened.st_dev, opened.st_ino) and
                        current.st_nlink == 1, "path replaced before unlink")
                observation.update(validatedDevice=opened.st_dev, validatedInode=opened.st_ino,
                                   validatedMode="0o600", validatedUid=opened.st_uid,
                                   validatedNlink=opened.st_nlink, validatedBytes=len(data),
                                   validatedSha256=observed_hash,
                                   fullFixtureWritten=record["writtenBytes"] == record["bytes"],
                                   validationKind="exact-created-inode-and-confirmed-write-prefix")
                os.unlink(path)
                observation.update(removed=True, unlinkedAtUtc=now())
            try:
                path.lstat()
            except FileNotFoundError:
                observation.update(absent=True, absenceObservedAtUtc=now())
            else:
                observation.update(absent=False)
                result["failures"].append(record["name"] + ":replacement-present-after-unlink")
        except BaseException as error:
            observation["failure"] = type(error).__name__
            result["failures"].append(record["name"] + ":validation-or-unlink")
            # This is a current snapshot, never an invented historical absence.
            try:
                path.lstat()
                observation["absent"] = False
            except FileNotFoundError:
                observation.update(absent=True, absenceObservedAtUtc=now())
            except OSError:
                observation["absent"] = None
        result["copies"].append(observation)
    result["finishedAtUtc"] = now()
    result["allExactCopiesCurrentlyAbsent"] = all(row.get("absent") is True for row in result["copies"])
    return result


def runtime_metadata(text, prefix, binary, expected_libraries):
    lines = text.splitlines()
    require(all(line.startswith(("PASS ", "SYMBOL\t", "IMAGE\t")) for line in lines),
            "unexpected oracle output")
    passes = [line for line in lines if line.startswith("PASS ")]
    require(passes == ["PASS explicit immutable profile context"] +
            ["PASS " + name for name in NAMES] +
            ["PASS runtime image and FILE symbol metadata emitted"],
            "positive oracle group mismatch")
    images = [line.removeprefix("IMAGE\t") for line in lines if line.startswith("IMAGE\t")]
    require(0 < len(images) <= 1024, "runtime image count")
    require(not any(forbidden in image for image in images for forbidden in
                    ("Kerberos.framework", "GSS.framework", "Heimdal.framework")),
            "forbidden system authentication framework loaded")
    expected = {name: (prefix / "lib" / name).resolve() for name in LIBRARIES}
    found = {}
    for name in LIBRARIES:
        matches = [Path(image).resolve() for image in images if Path(image).name == name]
        require(matches == [expected[name]], "runtime library mismatch: " + name)
        require(sha(expected[name]) == expected_libraries[name]["sha256"],
                "runtime library changed: " + name)
        found[name] = {"loadedPath": str(expected[name]), "sha256": sha(expected[name])}
    symbol_images = {}
    for line in lines:
        if line.startswith("SYMBOL\t"):
            _, name, path = line.split("\t")
            require(name not in symbol_images and Path(path).resolve() == expected["libkrb5.3.3.dylib"],
                    "FILE/profile symbol image mismatch")
            symbol_images[name] = path
    require(set(symbol_images) == SYMBOLS, "incomplete FILE symbol metadata")
    for image in images:
        path = Path(image).resolve()
        require(path == binary or path in expected.values() or
                str(path).startswith(("/usr/lib/", "/System/Library/")),
                "unexpected non-system runtime image")
    return {"passed": passes, "fixtureGroups": len(NAMES), "fixedOutputGroups": len(passes),
            "loadedLibraries": found, "symbolImages": symbol_images, "images": images}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prefix", type=Path, required=True)
    parser.add_argument("--original-source", type=Path, required=True)
    args = parser.parse_args()
    prefix, original = args.prefix.resolve(), args.original_source.resolve()
    inventory = json.loads((HERE / "source-inventory.json").read_text())
    predecessor = inventory["loading_predecessor"]
    require(sha(PREDECESSOR) == predecessor["verification_sha256"],
            "frozen loading verification identity mismatch")
    loading = json.loads(PREDECESSOR.read_text())
    require(loading["sourceVerified"] == predecessor["source_verified"],
            "frozen full-source verification record mismatch")
    expected_libraries = predecessor["libraries"]
    require(set(expected_libraries) == set(LIBRARIES), "loading library inventory mismatch")
    for name in LIBRARIES:
        path = prefix / "lib" / name
        require(path.resolve() == Path(expected_libraries[name]["loadedPath"]).resolve() and
                sha(path) == expected_libraries[name]["sha256"],
                "frozen loading artifact mismatch: " + name)
    sources = []
    for row in inventory["mit"]["files"]:
        path = original / row["path"]
        require(path.stat().st_size == row["bytes"] and sha(path) == row["sha256"],
                "original MIT format source identity mismatch")
        sources.append({"path": str(path), "bytes": row["bytes"], "sha256": row["sha256"]})
    # This FILE implementation is unchanged in the already-built controlled cohort.
    built_file_source = prefix.parent / "source/src/lib/krb5/keytab/kt_file.c"
    require(sha(built_file_source) == inventory["mit"]["files"][0]["sha256"],
            "built-cohort FILE source differs from the original format reader")
    profile = HERE.parent / "profile"
    require(sha(profile / "immutable_profile.c") == inventory["profile_builder"]["c_sha256"] and
            sha(profile / "immutable_profile.h") == inventory["profile_builder"]["h_sha256"],
            "unchanged immutable profile builder identity mismatch")
    headers = []
    for row in loading["installedInventory"]:
        if row["path"].startswith("include/") and row["type"] == "file":
            path = prefix / row["path"]
            require(path.stat().st_size == row["bytes"] and sha(path) == row["sha256"],
                    "frozen installed header identity mismatch")
            headers.append({"path": row["path"], "sha256": row["sha256"]})
    rows = inventory["fixtures"]
    require(tuple(row["name"] for row in rows) == NAMES, "positive fixture allowlist mismatch")
    prepared = [(row, fixture_bytes(row)) for row in rows]
    previous_runs = earlier_copy_audit(rows)
    root = Path(tempfile.mkdtemp(prefix="prisena-keytab-file-oracle-", dir="/private/tmp")).resolve()
    root.chmod(0o700)
    runtime = root / "fixtures"
    temporary = root / "temporary"
    processes, fixture_records = [], []
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LANG": "C", "LC_ALL": "C",
           "TMPDIR": str(temporary), "PYTHONDONTWRITEBYTECODE": "1"}
    # No inherited HOME, authentication, loader, proxy, default configuration or cache variables.
    result = {
        "schema": "prisena-keytab-positive-file-oracle-v2", "recordedAtUtc": now(),
        "status": "incomplete", "scope": inventory["scope"], "root": str(root),
        "platform": {"machine": platform.machine(), "macOS": platform.mac_ver()[0]},
        "childEnvironment": env,
        "inputSha256": {str(path.relative_to(HERE)): sha(path) for path in sorted(HERE.rglob("*"))
                        if path.is_file() and (path.parent == HERE / "fixtures" or
                        path.name in {"file_oracle.c", "run_file_oracle.py", "source-inventory.json"})},
        "loadingPredecessor": predecessor, "originalFormatSources": sources,
        "builtFileSourceSha256": sha(built_file_source), "installedHeaders": headers,
        "profileBuilder": inventory["profile_builder"], "earlierRunCopiesReadOnlyAudit": previous_runs,
        "malformedInputsPassedToMit": False, "realCredentialMaterialUsed": False,
        "authenticationOrNetworkExecuted": False, "gssOrSaslExecuted": False,
        "defaultProfileOrCacheRequested": False, "memoryKeytabImportExecuted": False,
        "nativeAllocationQualified": False, "completeRuntimeClosureQualified": False,
        "applicationAcceptance": False,
    }
    stage = "create-private-directories"
    try:
        runtime.mkdir(mode=0o700)
        temporary.mkdir(mode=0o700)
        stage = "materialize-positive-fixtures"
        for row, value in prepared:
            path = runtime / (row["name"] + ".keytab")
            record = {**row, "runtimePath": str(path), "mode": "0o600", "created": False,
                      "writtenBytes": 0, "writtenSha256": hashlib.sha256(b"").hexdigest()}
            fixture_records.append(record)
            descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            try:
                metadata = os.fstat(descriptor)
                # Track this exact inode immediately, including a partial-write failure.
                record.update(created=True, device=metadata.st_dev, inode=metadata.st_ino,
                              createdAtUtc=now())
                os.fchmod(descriptor, 0o600)
                written = 0
                while written < len(value):
                    count = os.write(descriptor, value[written:])
                    require(count > 0, "owned fixture write made no progress")
                    written += count
                    record.update(writtenBytes=written,
                                  writtenSha256=hashlib.sha256(value[:written]).hexdigest())
            finally:
                os.close(descriptor)
            snapshot = copy_snapshot(path, row)
            require(snapshot.get("expectedHashMatches") is True, "owned public fixture mismatch")
        binary = root / "file-oracle"
        command = ["/usr/bin/clang", "-std=c11", "-Wall", "-Wextra", "-Werror", "-pedantic",
                   "-pthread", "-O1", "-g", "-I", str(profile), "-I", str(prefix / "include"),
                   str(HERE / "file_oracle.c"), str(profile / "immutable_profile.c"),
                   "-L", str(prefix / "lib"), "-Wl,-rpath," + str(prefix / "lib"),
                   "-lgssapi_krb5", "-lkrb5", "-lk5crypto", "-o", str(binary)]
        result.update(compileCommand=command, executionCommand=[str(binary), str(runtime)])
        stage = "compiler-identity"
        result["compilerVersion"] = run(["/usr/bin/clang", "--version"], "compiler", env, root, processes).strip()
        stage = "compile-positive-helper"
        run(command, "compile", env, root, processes)
        result["binarySha256"] = sha(binary)
        stage = "execute-positive-helper"
        text = run([str(binary), str(runtime)], "oracle", env, root, processes)
        stage = "verify-positive-helper-output"
        result["runtime"] = runtime_metadata(text, prefix, binary, expected_libraries)
        require((root / "oracle.stderr").stat().st_size == 0, "oracle emitted stderr")
        for row in fixture_records:
            require(sha(Path(row["runtimePath"])) == row["sha256"], "FILE fixture changed during read")
        result["status"] = "passed"
    except BaseException as error:
        result.update(status="failed", failure={"stage": stage, "type": type(error).__name__})
    finally:
        result["fixtures"] = fixture_records
        result["subprocesses"] = processes
        result["cleanup"] = cleanup_copies(fixture_records, runtime, processes)
        if result["cleanup"]["failures"] or not result["cleanup"]["allExactCopiesCurrentlyAbsent"]:
            result["status"] = "failed"
        result["publicDummyFilesRetainedForReview"] = not result["cleanup"]["allExactCopiesCurrentlyAbsent"]
        result["logs"] = {path.name: {"path": str(path), "bytes": path.stat().st_size,
                                     "sha256": sha(path)} for path in sorted(root.iterdir())
                          if path.is_file() and path.suffix in {".stdout", ".stderr"}}
        result["finishedAtUtc"] = now()
        receipt = root / "result.json"
        receipt.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"result": str(receipt), "status": result["status"],
                      "fixtureGroups": result.get("runtime", {}).get("fixtureGroups"),
                      "fixedOutputGroups": result.get("runtime", {}).get("fixedOutputGroups"),
                      "currentOwnedCopiesAbsent": result["cleanup"]["allExactCopiesCurrentlyAbsent"],
                      "cleanupFailures": result["cleanup"]["failures"],
                      "binarySha256": result.get("binarySha256"), "resultSha256": sha(receipt)}))
    return 0 if result["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
