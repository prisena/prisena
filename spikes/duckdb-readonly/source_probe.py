#!/usr/bin/env python3
"""Excluded DuckDB source-authority probe; Python standard library, macOS only.

Run: python3 spikes/duckdb-readonly/source_probe.py
For a pinned-engine peer test: --holding-reader /absolute/fixture.duckdb
prints an admission record, then keeps the lease until one stdin byte or EOF.
--holding-snapshot /absolute/fixture.duckdb /absolute/scratch additionally
publishes a private snapshot path while retaining its source lease and artifact.

This exercises OS/source mechanics, not DuckDB dependency or native acceptance.
The parent harness must separately test a real pinned DuckDB engine. A source
lease admits only a checkpointed database: all three exact WAL siblings must be
absent. Source locks are advisory and protect against cooperating DuckDB writers;
the descriptor witness, like ADR-0165, is not a content hash.
"""

from __future__ import annotations

import array
import contextlib
import ctypes
import dataclasses
import errno
import fcntl
import json
import os
from pathlib import Path
import platform
import socket
import stat
import subprocess
import sys
import tempfile
import time
import unittest
from collections.abc import Callable, Iterator


WAL_SUFFIXES = (".wal", ".wal.checkpoint", ".wal.recovery")
COPY_CHUNK_BYTES = 64 * 1024
MAX_SOURCE_BYTES = 16 * 1024 * 1024  # Probe policy, not a proposed product limit.
# Darwin's <sys/fcntl.h>; Python's fcntl module does not always export this.
DARWIN_F_OFD_SETLK = 90


class Flock(ctypes.Structure):
    _fields_ = [
        ("l_start", ctypes.c_longlong),
        ("l_len", ctypes.c_longlong),
        ("l_pid", ctypes.c_int),
        ("l_type", ctypes.c_short),
        ("l_whence", ctypes.c_short),
    ]


def set_lock(fd: int, command: int, kind: int) -> None:
    """Use the Darwin ABI, including fixed vararg types on Apple Silicon."""
    if sys.platform != "darwin":
        raise RuntimeError("this probe requires macOS; no fallback lock is allowed")
    libc = ctypes.CDLL(None, use_errno=True)
    libc.fcntl.argtypes = [ctypes.c_int, ctypes.c_int]
    libc.fcntl.restype = ctypes.c_int
    region = Flock(0, 0, 0, kind, os.SEEK_SET)
    if libc.fcntl(fd, command, ctypes.byref(region)) < 0:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error))


@dataclasses.dataclass(frozen=True)
class Witness:
    device: int
    inode: int
    size: int
    modified_ns: int

    @classmethod
    def observe(cls, metadata: os.stat_result) -> Witness:
        if not stat.S_ISREG(metadata.st_mode):
            raise SourceRefused("source is not a regular file")
        return cls(metadata.st_dev, metadata.st_ino, metadata.st_size, metadata.st_mtime_ns)


class SourceRefused(Exception):
    pass


class Cancelled(Exception):
    pass


class OpenedSource:
    """Host preparation: retained no-follow parent and read-only leaf descriptor.

    Only the leaf descriptor is sent to a receiver. The parent is exclusively
    Host authority for a fixed set of no-follow metadata observations.
    """

    def __init__(self, path: Path, maximum_bytes: int = MAX_SOURCE_BYTES):
        if not path.is_absolute() or any(part in (".", "..") for part in path.parts):
            raise SourceRefused("source path is not absolute and normalized")
        if not path.name or maximum_bytes < 0:
            raise SourceRefused("invalid frozen source policy")
        self.parent_fd = -1
        self.fd = -1
        self.name = os.fsencode(path.name)
        self.maximum_bytes = maximum_bytes
        self.admitted = False
        current = os.open("/", os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
        try:
            for component in path.parts[1:-1]:
                child = os.open(
                    component,
                    os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC,
                    dir_fd=current,
                )
                os.close(current)
                current = child
            # Refuse unrepresentable exact sibling names instead of treating
            # ENAMETOOLONG as proof of absence.
            name_limit = os.fpathconf(current, "PC_NAME_MAX")
            if any(len(self.name + suffix.encode()) > name_limit for suffix in WAL_SUFFIXES):
                raise SourceRefused("a required sibling name exceeds NAME_MAX")
            self.fd = os.open(
                self.name,
                os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW | os.O_CLOEXEC,
                dir_fd=current,
            )
            self.witness = Witness.observe(os.fstat(self.fd))
            if self.witness.size > maximum_bytes:
                raise SourceRefused("source exceeds frozen source-byte limit")
            self.parent_fd = current
            current = -1
        except BaseException:
            self.close()
            raise
        finally:
            if current >= 0:
                os.close(current)

    def ensure_unchanged(self) -> None:
        if Witness.observe(os.fstat(self.fd)) != self.witness:
            raise SourceRefused("source changed in place")

    def _ensure_leaf_identity(self) -> None:
        observed = os.stat(self.name, dir_fd=self.parent_fd, follow_symlinks=False)
        if Witness.observe(observed) != self.witness:
            raise SourceRefused("source path changed before admission")

    def admit(self) -> None:
        self.admitted = False
        # OFD is essential: POSIX process locks are lost when any fd for that
        # inode closes in the process, and are not transferred by SCM_RIGHTS.
        set_lock(self.fd, DARWIN_F_OFD_SETLK, fcntl.F_RDLCK)
        self.ensure_unchanged()
        self._ensure_leaf_identity()
        for suffix in WAL_SUFFIXES:
            try:
                os.stat(
                    self.name + suffix.encode(),
                    dir_fd=self.parent_fd,
                    follow_symlinks=False,
                )
            except FileNotFoundError as error:
                if error.errno != errno.ENOENT:
                    raise
            else:
                # All present objects refuse: empty files, directories,
                # symlinks (including dangling ones), and other special files.
                raise SourceRefused(f"required absent sibling exists: {suffix}")
        self._ensure_leaf_identity()
        self.ensure_unchanged()
        self.admitted = True

    def close(self) -> None:
        self.admitted = False
        for name in ("fd", "parent_fd"):
            value = getattr(self, name, -1)
            if value >= 0:
                os.close(value)
                setattr(self, name, -1)

    def __enter__(self) -> OpenedSource:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


@dataclasses.dataclass(frozen=True)
class Snapshot:
    path: Path
    source: Witness
    actual_read_bytes: int


@contextlib.contextmanager
def snapshot(
    source: OpenedSource,
    scratch: Path,
    check: Callable[[], None] = lambda: None,
    after_chunk: Callable[[int], None] = lambda _: None,
    clock: Callable[[], float] = time.monotonic,
) -> Iterator[Snapshot]:
    """Bounded positional copy; cleanup covers cancellation and partial writes.

    Worker code needs only source.fd/source.witness, never source.parent_fd.
    This probe keeps the original lock until the enclosing source lease ends.
    """
    if not source.admitted:
        raise SourceRefused("source was not admitted")
    deadline = clock() + 10

    def check_live() -> None:
        check()
        if clock() >= deadline:
            raise SourceRefused("snapshot deadline exceeded")
        source.ensure_unchanged()

    with tempfile.TemporaryDirectory(prefix="snapshot-", dir=scratch) as private:
        target = Path(private) / "snapshot.duckdb"
        copied = 0
        with target.open("xb", buffering=0) as output:
            os.chmod(target, 0o600)
            while copied < source.witness.size:
                check_live()
                wanted = min(COPY_CHUNK_BYTES, source.witness.size - copied)
                data = os.pread(source.fd, wanted, copied)
                if not data:
                    raise SourceRefused("source ended before its observed length")
                source.ensure_unchanged()
                # Charge every actual byte, including short reads.
                copied += len(data)
                view = memoryview(data)
                while view:
                    written = output.write(view)
                    if not written:
                        raise SourceRefused("scratch write made no progress")
                    view = view[written:]
                after_chunk(copied)
            check_live()
        os.chmod(target, 0o400)
        check_live()
        yield Snapshot(target, source.witness, copied)


def writer_attempt(path: Path) -> dict[str, object]:
    """A fresh process tries DuckDB's whole-file POSIX write-lock operation."""
    command = [sys.executable, str(Path(__file__).resolve()), "--writer", str(path)]
    result = subprocess.run(command, check=True, capture_output=True, text=True, timeout=10)
    return json.loads(result.stdout)


def writer_main(path: Path, hold: bool = False) -> None:
    fd = os.open(path, os.O_RDWR | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        try:
            set_lock(fd, fcntl.F_SETLK, fcntl.F_WRLCK)
        except OSError as error:
            print(json.dumps({"acquired": False, "errno": error.errno}), flush=True)
        else:
            print(json.dumps({"acquired": True, "errno": None}), flush=True)
            if hold:
                sys.stdin.buffer.read(1)
    finally:
        os.close(fd)


def receiver_main(channel_fd: int) -> None:
    """No source fd is inherited: the original arrives only via SCM_RIGHTS."""
    channel = socket.socket(fileno=channel_fd)
    held = -1
    try:
        channel.send(b"ready")
        data, ancillary, flags, _ = channel.recvmsg(32, socket.CMSG_SPACE(array.array("i").itemsize))
        if data != b"grant" or flags & (socket.MSG_CTRUNC | socket.MSG_TRUNC):
            raise RuntimeError("malformed descriptor grant")
        descriptors = array.array("i")
        for level, kind, payload in ancillary:
            if level != socket.SOL_SOCKET or kind != socket.SCM_RIGHTS:
                raise RuntimeError("unexpected ancillary message")
            descriptors.frombytes(payload)
        if len(descriptors) != 1:
            for fd in descriptors:
                os.close(fd)
            raise RuntimeError("expected exactly one descriptor")
        held = descriptors[0]
        channel.send(b"claimed")
        if channel.recv(32) != b"close":
            raise RuntimeError("expected last-receiver close")
        os.close(held)
        held = -1
        channel.send(b"closed")
    finally:
        if held >= 0:
            os.close(held)
        channel.close()


@unittest.skipUnless(sys.platform == "darwin", "the source policy requires macOS OFD locks")
class SourceProtocolTests(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory(prefix="prisena-duckdb-source-probe-")
        self.base = Path(self.directory.name).resolve()
        self.path = self.base / "source.duckdb"
        self.content = b"source-probe-bytes\n" * 9000
        self.path.write_bytes(self.content)
        self.scratch = self.base / "scratch"
        self.scratch.mkdir(mode=0o700)

    def tearDown(self) -> None:
        self.directory.cleanup()

    def assert_writer_blocked(self, path: Path) -> None:
        result = writer_attempt(path)
        self.assertFalse(result["acquired"], result)
        self.assertIn(result["errno"], (errno.EACCES, errno.EAGAIN), result)

    def test_ofd_interoperability_cross_process_transfer_and_last_close(self) -> None:
        parent, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        parent.settimeout(10)
        process = subprocess.Popen(
            [sys.executable, str(Path(__file__).resolve()), "--receiver", str(child.fileno())],
            pass_fds=(child.fileno(),),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        child.close()
        try:
            self.assertEqual(parent.recv(32), b"ready")
            with OpenedSource(self.path) as source:
                source.admit()
                self.assert_writer_blocked(self.path)
                unrelated = os.open(self.path, os.O_RDONLY)
                os.close(unrelated)
                self.assert_writer_blocked(self.path)
                parent.sendmsg(
                    [b"grant"],
                    [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [source.fd]))],
                )
                self.assertEqual(parent.recv(32), b"claimed")
                source.close()
                self.assert_writer_blocked(self.path)
                parent.send(b"close")
                self.assertEqual(parent.recv(32), b"closed")
                self.assertTrue(writer_attempt(self.path)["acquired"])
            _, diagnostic = process.communicate(timeout=10)
            self.assertEqual(process.returncode, 0, diagnostic.decode())
        finally:
            parent.close()
            if process.poll() is None:
                process.kill()
            process.communicate(timeout=10)

    def test_existing_posix_writer_prevents_source_admission(self) -> None:
        process = subprocess.Popen(
            [sys.executable, str(Path(__file__).resolve()), "--holding-writer", str(self.path)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            assert process.stdout is not None
            self.assertTrue(json.loads(process.stdout.readline())["acquired"])
            with OpenedSource(self.path) as source:
                with self.assertRaises(OSError) as refused:
                    source.admit()
                self.assertIn(refused.exception.errno, (errno.EACCES, errno.EAGAIN))
                self.assertFalse(source.admitted)
            _, diagnostic = process.communicate("x", timeout=10)
            self.assertEqual(process.returncode, 0, diagnostic)
            with OpenedSource(self.path) as source:
                source.admit()
        finally:
            if process.poll() is None:
                process.kill()
            process.communicate(timeout=10)

    def test_unclaimed_queued_right_holds_lock_until_explicit_discard(self) -> None:
        # Refusing SubmitJob before decoding a grant is not sufficient cleanup:
        # an unread SCM_RIGHTS message still owns the locked description.
        sender, receiver = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
        try:
            with OpenedSource(self.path) as source:
                source.admit()
                sender.sendmsg(
                    [b"unclaimed"],
                    [(socket.SOL_SOCKET, socket.SCM_RIGHTS, array.array("i", [source.fd]))],
                )
                source.close()
                self.assert_writer_blocked(self.path)
                receiver.close()
                self.assertTrue(writer_attempt(self.path)["acquired"])
        finally:
            sender.close()
            receiver.close()

    def test_all_exact_wal_siblings_refuse_any_present_object(self) -> None:
        for suffix in WAL_SUFFIXES:
            sidecar = self.base / (self.path.name + suffix)
            for kind in ("empty", "file", "symlink", "directory", "fifo"):
                with self.subTest(suffix=suffix, kind=kind):
                    if kind == "empty":
                        sidecar.touch()
                    elif kind == "file":
                        sidecar.write_bytes(b"committed-or-recovery-state")
                    elif kind == "symlink":
                        sidecar.symlink_to(self.base / "missing-target")
                    elif kind == "directory":
                        sidecar.mkdir()
                    else:
                        os.mkfifo(sidecar)
                    try:
                        with OpenedSource(self.path) as source:
                            with self.assertRaises(SourceRefused):
                                source.admit()
                    finally:
                        sidecar.rmdir() if kind == "directory" else sidecar.unlink()
                self.assertTrue(writer_attempt(self.path)["acquired"])

    def test_only_exact_sibling_names_are_observed(self) -> None:
        (self.base / (self.path.name + ".wal.old")).write_bytes(b"unrelated")
        with OpenedSource(self.path) as source:
            source.admit()

    def test_failed_repeated_admission_cannot_reuse_prior_success(self) -> None:
        with OpenedSource(self.path) as source:
            source.admit()
            (self.base / (self.path.name + ".wal")).touch()
            with self.assertRaises(SourceRefused):
                source.admit()
            self.assertFalse(source.admitted)
            with self.assertRaises(SourceRefused):
                with snapshot(source, self.scratch):
                    self.fail("a refused readmission must not publish a snapshot")

    def test_deadline_reached_by_final_chunk_refuses_and_cleans_scratch(self) -> None:
        now = 0.0

        def finish_late(copied: int) -> None:
            nonlocal now
            if copied == len(self.content):
                now = 10.0

        with OpenedSource(self.path) as source:
            source.admit()
            with self.assertRaisesRegex(SourceRefused, "deadline"):
                with snapshot(source, self.scratch, after_chunk=finish_late, clock=lambda: now):
                    self.fail("expired copy must not publish a snapshot")
        self.assertEqual(list(self.scratch.iterdir()), [])

    def test_leaf_and_intermediate_symlinks_refuse(self) -> None:
        leaf_link = self.base / "leaf-link.duckdb"
        leaf_link.symlink_to(self.path)
        parent_link = self.base / "directory-link"
        parent_link.symlink_to(self.base, target_is_directory=True)
        for path in (leaf_link, parent_link / self.path.name):
            with self.subTest(path=path.name), self.assertRaises(OSError):
                OpenedSource(path)

    def test_fifo_refuses_without_waiting_for_a_writer(self) -> None:
        fifo = self.base / "source-fifo.duckdb"
        os.mkfifo(fifo)
        with self.assertRaises(SourceRefused):
            OpenedSource(fifo)

    def test_frozen_source_byte_limit_and_sibling_name_limit(self) -> None:
        with self.assertRaises(SourceRefused):
            OpenedSource(self.path, maximum_bytes=len(self.content) - 1)
        name_max = os.pathconf(self.base, "PC_NAME_MAX")
        long_path = self.base / ("d" * name_max)
        long_path.write_bytes(b"probe")
        with self.assertRaises(SourceRefused):
            OpenedSource(long_path)

    def test_leaf_replacement_before_admission_refuses(self) -> None:
        with OpenedSource(self.path) as source:
            self.path.rename(self.base / "previous.duckdb")
            self.path.write_bytes(b"replacement")
            with self.assertRaises(SourceRefused):
                source.admit()

    def test_leaf_replacement_after_admission_preserves_opened_object(self) -> None:
        with OpenedSource(self.path) as source:
            source.admit()
            previous = self.base / "previous.duckdb"
            self.path.rename(previous)
            self.path.write_bytes(b"replacement")
            self.assertTrue(writer_attempt(self.path)["acquired"])
            self.assert_writer_blocked(previous)
            with snapshot(source, self.scratch) as captured:
                self.assertEqual(captured.path.read_bytes(), self.content)
                self.assertEqual(captured.source, source.witness)
                self.assertEqual(captured.actual_read_bytes, len(self.content))
            self.assert_writer_blocked(previous)
        self.assertTrue(writer_attempt(previous)["acquired"])

    def test_snapshot_is_bounded_private_and_cleaned_after_use(self) -> None:
        chunks: list[int] = []
        with OpenedSource(self.path) as source:
            source.admit()
            with snapshot(source, self.scratch, after_chunk=chunks.append) as captured:
                copied_path = captured.path
                self.assertEqual(copied_path.read_bytes(), self.content)
                self.assertEqual(stat.S_IMODE(copied_path.stat().st_mode), 0o400)
                self.assertEqual(stat.S_IMODE(copied_path.parent.stat().st_mode), 0o700)
                self.assertEqual(captured.actual_read_bytes, len(self.content))
                previous = 0
                for current in chunks:
                    self.assertLessEqual(current - previous, COPY_CHUNK_BYTES)
                    previous = current
                self.assert_writer_blocked(self.path)
            self.assertFalse(copied_path.exists())
            self.assertEqual(list(self.scratch.iterdir()), [])
            self.assert_writer_blocked(self.path)

    def test_in_place_change_during_copy_refuses_and_cleans_partial_scratch(self) -> None:
        def change(_: int) -> None:
            # Deliberately ignores the advisory lock. The next witness fence
            # must reject the result rather than publish mixed source bytes.
            with self.path.open("ab") as changed:
                changed.write(b"changed")

        with OpenedSource(self.path) as source:
            source.admit()
            with self.assertRaises(SourceRefused):
                with snapshot(source, self.scratch, after_chunk=change):
                    self.fail("changed source must not publish a snapshot")
        self.assertEqual(list(self.scratch.iterdir()), [])

    def test_cancellation_cleans_partial_scratch_and_releases_lock_on_retirement(self) -> None:
        calls = 0

        def check() -> None:
            nonlocal calls
            calls += 1
            if calls == 2:
                raise Cancelled()

        with OpenedSource(self.path) as source:
            source.admit()
            with self.assertRaises(Cancelled):
                with snapshot(source, self.scratch, check=check):
                    self.fail("cancelled source must not publish a snapshot")
            self.assert_writer_blocked(self.path)
        self.assertTrue(writer_attempt(self.path)["acquired"])
        self.assertEqual(list(self.scratch.iterdir()), [])


def main() -> None:
    if len(sys.argv) == 3 and sys.argv[1] == "--writer":
        writer_main(Path(sys.argv[2]))
    elif len(sys.argv) == 3 and sys.argv[1] == "--holding-writer":
        writer_main(Path(sys.argv[2]), hold=True)
    elif len(sys.argv) == 3 and sys.argv[1] == "--holding-reader":
        with OpenedSource(Path(sys.argv[2])) as source:
            source.admit()
            print(
                json.dumps({"admitted": True, "witness": dataclasses.asdict(source.witness)}),
                flush=True,
            )
            sys.stdin.buffer.read(1)
    elif len(sys.argv) == 4 and sys.argv[1] == "--holding-snapshot":
        with OpenedSource(Path(sys.argv[2])) as source:
            source.admit()
            with snapshot(source, Path(sys.argv[3])) as captured:
                print(
                    json.dumps(
                        {
                            "snapshot_path": str(captured.path),
                            "actual_read_bytes": captured.actual_read_bytes,
                            "source": dataclasses.asdict(captured.source),
                        }
                    ),
                    flush=True,
                )
                sys.stdin.buffer.read(1)
    elif len(sys.argv) == 3 and sys.argv[1] == "--receiver":
        receiver_main(int(sys.argv[2]))
    else:
        print(
            json.dumps(
                {
                    "probe": "source-protocol-only",
                    "platform": platform.platform(),
                    "python": platform.python_version(),
                    "ofd_command": DARWIN_F_OFD_SETLK,
                    "source_byte_limit": MAX_SOURCE_BYTES,
                    "copy_chunk_bytes": COPY_CHUNK_BYTES,
                    "required_absent_siblings": WAL_SUFFIXES,
                },
                sort_keys=True,
            ),
            flush=True,
        )
        unittest.main(verbosity=2)


if __name__ == "__main__":
    main()
