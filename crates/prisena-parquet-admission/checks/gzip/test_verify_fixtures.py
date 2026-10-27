"""Unit checks for the fixture tool's prior byte/inventory admission (no native reader)."""
import importlib.util
import contextlib
import copy
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import Mock, patch

SPEC = importlib.util.spec_from_file_location("gzip_fixture_tool", Path(__file__).with_name("verify_fixtures.py"))
TOOL = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(TOOL)


class PriorBounds(unittest.TestCase):
    def test_file_size_refuses_before_read(self):
        with tempfile.TemporaryFile() as stream:
            stream.write(b"1234")
            stream.flush()
            opened = Mock()
            opened.__enter__ = Mock(return_value=opened)
            opened.__exit__ = Mock(return_value=False)
            opened.fileno.return_value = stream.fileno()
            path = Mock()
            path.open.return_value = opened
            with self.assertRaises(AssertionError):
                TOOL.bounded_read(path, 3)
            opened.read.assert_not_called()

    def test_decoded_record_cap_precedes_codec_creation(self):
        with patch.object(TOOL.zlib, "decompressobj") as codec:
            with self.assertRaises(AssertionError):
                TOOL.decode(b"", {"decoded_bytes": TOOL.MAX_DECODED_BYTES + 1})
            codec.assert_not_called()

    def test_eocd_count_and_directory_bytes_precede_zipfile(self):
        for count, size in [(TOOL.MAX_INVENTORY + 1, 0), (0, TOOL.MAX_DIRECTORY_BYTES + 1), (65535, 0)]:
            snapshot = struct.pack("<4s4H2LH", b"PK\x05\x06", 0, 0, count, count, size, 0, 0)
            with self.assertRaises(AssertionError):
                TOOL.zip_inventory_preflight(snapshot)

    def test_member_size_refuses_before_open_or_output(self):
        archive = Mock()
        archive.getinfo.return_value = Mock(file_size=TOOL.MAX_MEMBER_BYTES + 1)
        record = {"compressed": "fixture.gz", "member": "table/file.parquet"}
        with self.assertRaises(AssertionError):
            TOOL.process([record], archive, Path("unused"), False)
        archive.open.assert_not_called()


    def fixture_record(self):
        return json.loads(TOOL.bounded_read(Path(__file__).with_name("FIXTURE_PROVENANCE.json"), TOOL.MAX_RECORD_BYTES))

    def test_local_unknown_archive_empty_directory_cannot_report_success(self):
        record = self.fixture_record()
        for archive in record["archives"]:
            archive["hudi_parquet_members"] = 0
        for fixture in record["files"]:
            fixture["archive"] = "unknown.zip"
        with tempfile.TemporaryDirectory() as directory:
            here = Path(directory)
            (here / "testdata").mkdir()
            (here / "FIXTURE_PROVENANCE.json").write_text(json.dumps(record))
            output = io.StringIO()
            with patch.object(TOOL, "__file__", str(here / "verify_fixtures.py")), patch("sys.argv", ["verify_fixtures.py"]):
                with contextlib.redirect_stdout(output), self.assertRaises(AssertionError):
                    TOOL.main()
            self.assertEqual(output.getvalue(), "")

    def test_duplicate_archive_or_table_identity_refuses(self):
        for key in ["archive", "table"]:
            with self.subTest(key=key):
                record = self.fixture_record()
                record["archives"][1][key] = record["archives"][0][key]
                with self.assertRaises(AssertionError):
                    TOOL.check_record(record)

    def test_duplicate_copy_and_inexact_declared_coverage_refuse(self):
        record = self.fixture_record()
        duplicate = copy.deepcopy(record)
        duplicate["files"][1]["compressed"] = duplicate["files"][0]["compressed"]
        wrong_count = copy.deepcopy(record)
        wrong_count["archives"][0]["hudi_parquet_members"] += 1
        for mutation in [duplicate, wrong_count]:
            with self.assertRaises(AssertionError):
                TOOL.check_record(mutation)


if __name__ == "__main__":
    unittest.main()
