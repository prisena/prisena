#!/usr/bin/env python3
"""One exact-engine binary; unchanged production profile vs explicit extra FD rule."""
import hashlib
import array
import importlib.util
import json
import os
import socket
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent.parent
# Runner-only relocation support. The measured Rust wrapper is unchanged;
# callers may replay the exact original executable without another C++ build.
BINARY = Path(os.environ.get("PRISENA_DUCKDB_FD_PROBE_BINARY",
                            str(ROOT / "target/debug/prisena-duckdb-fd-feasibility"))).resolve()
SPEC = importlib.util.spec_from_file_location("source_protocol", REPO / "spikes/duckdb-readonly/source_probe.py")
SOURCE = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = SOURCE
SPEC.loader.exec_module(SOURCE)

def invoke(args, fds=()):
    result = subprocess.run([str(BINARY), *map(str, args)], pass_fds=fds, capture_output=True, text=True, timeout=20)
    if result.returncode:
        return {"process_exit": result.returncode, "stdout": result.stdout, "stderr": result.stderr}
    return json.loads(result.stdout)

def invoke_scm(source, witness, scratch, source_fd):
    parent_socket, child_socket = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
    metadata = source.parent.stat()
    args = [str(BINARY), "scm-child", "scm-default", str(child_socket.fileno()), str(source), str(scratch),
            str(witness.device), str(witness.inode), str(metadata.st_dev), str(metadata.st_ino)]
    try:
        process = subprocess.Popen(args, pass_fds=(child_socket.fileno(),), stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, text=True, cwd="/", env={})
        child_socket.close()
        # A real ready record emitted only after sandbox_init succeeds.
        ready_line = process.stdout.readline()
        ready = json.loads(ready_line)
        assert ready["phase"] == "confined_before_receive" and ready["confined"]
        assert not ready["source_inherited"] and not ready["parent_inherited"]
        parent_socket.sendmsg([b"S"], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [source_fd]))])
        stdout, stderr = process.communicate(timeout=20)
        assert process.returncode == 0, (process.returncode, stdout, stderr)
        report = json.loads(stdout)
        report["transfer_handshake"] = ready
        report["only_inherited_authority"] = "AF_UNIX descriptor lane; source transferred after confinement"
        return report
    finally:
        parent_socket.close()
        child_socket.close()

def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()

results = {"scope":"excluded pinned C API probe; not application acceptance", "cases":[],
           "sandbox_source_sha256":digest(REPO / "crates/prisena-format-worker-runtime/src/sandbox.rs"),
           "reader_source_sha256":digest(REPO / "spikes/duckdb-readonly/src/lib.rs"),
           "manifest_sha256":digest(ROOT / "Cargo.toml"),
           "lock_sha256":digest(ROOT / "Cargo.lock"), "binary_sha256":digest(BINARY)}
with tempfile.TemporaryDirectory(dir=ROOT) as temporary:
    root = Path(temporary).resolve()
    source = root / "source.duckdb"
    replacement = root / "replacement.duckdb"
    assert invoke(["fixture", source])["ok"]
    assert invoke(["replacement", replacement])["ok"]
    original_hash = digest(source)
    replacement_hash = digest(replacement)
    for mode, renamed in [("default", False), ("default-reuse", False), ("default", True),
                          ("narrow-fd", False), ("narrow-reuse", False), ("narrow-fd", True),
                          ("scm-default", False), ("scm-default", True)]:
        active_source = source
        with SOURCE.OpenedSource(active_source) as lease:
            lease.admit()
            assert os.fstat(lease.fd).st_nlink == 1
            before = dict(SOURCE.dataclasses.asdict(lease.witness))
            if renamed:
                source.rename(root / "renamed.duckdb")
                # Keep an existing outside-scratch path for the OS denial test;
                # the retained descriptor still points to the original 3 rows.
                source.write_bytes(replacement.read_bytes())
            scratch = root / f"scratch-{len(results['cases'])}"
            scratch.mkdir(mode=0o700)
            other = os.open(replacement, os.O_RDONLY | os.O_CLOEXEC)
            try:
                report = (invoke_scm(source, lease.witness, scratch, lease.fd) if mode == "scm-default"
                          else invoke(["child", mode, lease.fd, other, source, scratch], (lease.fd, other)))
                report.update({"mode":mode,"renamed":renamed,"host_witness":before,
                               "worker_parent_fd_inherited":False,
                               "profile_sha256":hashlib.sha256(report.get("profile", "").encode()).hexdigest()})
                results["cases"].append(report)
            finally:
                os.close(other)
            if renamed:
                source.unlink()
                (root / "renamed.duckdb").rename(source)
            report["original_witness_unchanged"] = SOURCE.Witness.observe(source.stat()) == SOURCE.Witness(**before)
            assert digest(source) == original_hash
            assert digest(replacement) == replacement_hash
    wal_source = root / "wal.duckdb"
    crash = subprocess.run([str(BINARY), "crash-fixture", str(wal_source)], capture_output=True, text=True, timeout=20)
    assert crash.returncode == 17, (crash.returncode, crash.stderr)
    wal_hash = digest(Path(str(wal_source) + ".wal"))
    refusal = None
    try:
        with SOURCE.OpenedSource(wal_source) as lease:
            lease.admit()
    except Exception as error:
        refusal = str(error)
    assert refusal and ".wal" in refusal
    results["original_wal_gate"] = {"refused":True,"detail":refusal,"host_only":True,
                                      "wal_unchanged":digest(Path(str(wal_source) + ".wal")) == wal_hash}
    results["source_unchanged"] = digest(source) == original_hash
    results["replacement_unchanged"] = digest(replacement) == replacement_hash
ROOT.joinpath("exact-results.json").write_text(json.dumps(results, indent=2) + "\n")
print(json.dumps({"source_unchanged":results["source_unchanged"],"original_wal_gate":results["original_wal_gate"],
                  "cases":[{key:case.get(key) for key in ["mode","renamed","confined","native_open","rows","original_path_read","raw_rw_reopen","native_rw_promotion"]} for case in results["cases"]]}, indent=2))
