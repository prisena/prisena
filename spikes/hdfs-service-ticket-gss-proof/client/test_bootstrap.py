"""Finite archive-admission controls; no network or application dependencies."""
import hashlib
import io
from pathlib import Path
import tarfile
import tempfile
import unittest

import bootstrap


class ArchiveControls(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="prisena-proof-bootstrap-test-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()

    def archive(self, entries):
        path = self.root / "input.tar.gz"
        with tarfile.open(path, "w:gz") as output:
            for name, kind, content in entries:
                entry = tarfile.TarInfo(name)
                entry.mode = 0o644
                entry.type = kind
                if kind == tarfile.REGTYPE:
                    entry.size = len(content)
                    output.addfile(entry, io.BytesIO(content))
                else:
                    entry.linkname = "../outside"
                    output.addfile(entry)
        return path

    def extract(self, archive, **kwargs):
        limits = dict(max_members=16, max_bytes=64, max_file_bytes=32)
        limits.update(kwargs)
        return bootstrap.extract_archive(archive, self.root / "source", "root", **limits)

    def test_safe_regular_file_inventory(self):
        data = b"public fixture"
        archive = self.archive([("root/a", tarfile.REGTYPE, data)])
        expected = {"a": {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data), "mode": "0o644"}}
        self.assertEqual(self.extract(archive, expected=expected,
                                     archive_sha256=bootstrap.digest(archive)), expected)

    def test_path_escape_and_noncanonical_paths_refused(self):
        for name in ("../outside", "/absolute", "root/../outside", "root//a", "root/./a", "root\\a"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                bootstrap.safe_relative(name)

    def test_symbolic_and_hard_links_refused(self):
        for kind in (tarfile.SYMTYPE, tarfile.LNKTYPE):
            with self.subTest(kind=kind):
                archive = self.archive([("root/link", kind, b"")])
                with self.assertRaisesRegex(ValueError, "links/special"):
                    self.extract(archive)
                (self.root / "source").rmdir()
        self.assertFalse((self.root / "outside").exists())

    def test_duplicate_members_refused_before_overwrite(self):
        archive = self.archive([("root/a", tarfile.REGTYPE, b"first"), ("root/a", tarfile.REGTYPE, b"second")])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.extract(archive)
        self.assertEqual((self.root / "source/a").read_bytes(), b"first")

    def test_file_size_bound_refused(self):
        archive = self.archive([("root/a", tarfile.REGTYPE, b"oversize")])
        with self.assertRaisesRegex(ValueError, "file bound"):
            self.extract(archive, max_file_bytes=4)
        self.assertFalse((self.root / "source/a").exists())

    def test_archive_identity_mismatch_refused_before_extract(self):
        archive = self.archive([("root/a", tarfile.REGTYPE, b"data")])
        with self.assertRaisesRegex(ValueError, "SHA256"):
            self.extract(archive, archive_sha256="0" * 64)
        self.assertEqual(list((self.root / "source").iterdir()), [])

    def test_full_inventory_mismatch_refused(self):
        archive = self.archive([("root/a", tarfile.REGTYPE, b"data")])
        expected = {"a": {"sha256": "0" * 64, "bytes": 4, "mode": "0o644"}}
        with self.assertRaisesRegex(ValueError, "inventory mismatch"):
            self.extract(archive, expected=expected)

    def test_existing_output_refused_without_changes(self):
        output = self.root / "existing"
        output.mkdir()
        sentinel = output / "sentinel"
        sentinel.write_bytes(b"preserved")
        with self.assertRaises(FileExistsError):
            bootstrap.new_output(str(output))
        self.assertEqual(sentinel.read_bytes(), b"preserved")


if __name__ == "__main__":
    unittest.main()
