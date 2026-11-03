"""Offline OpenSSH counter identity regression; no filesystem/daemon probe."""
import importlib.util
from pathlib import Path
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("layout_probe", Path(__file__).with_name("probe.py"))
PROBE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PROBE)


class CounterTests(unittest.TestCase):
    def test_dispatch_and_reply_count_once_and_request_ids_are_session_scoped(self):
        lines = [
            "sftp-server[10]: session opened for local user synthetic",
            "sftp-server[10]: request 1: opendir synthetic",
            "sftp-server[10]: request 1: sent handle 0",
            "sftp-server[10]: request 2: readdir synthetic",
            "sftp-server[10]: request 2: sent names count 4",
            "sftp-server[10]: session closed for local user synthetic",
            "sftp-server[11]: session opened for local user synthetic",
            "sftp-server[11]: request 1: close",
            "sftp-server[11]: request 1: sent status 0",
            "sftp-server[11]: session closed for local user synthetic",
            "sftp-server[10]: session opened for local user synthetic",
            "sftp-server[10]: request 1: opendir synthetic",
            "sftp-server[10]: request 1: sent handle 0",
            "sftp-server[10]: session closed for local user synthetic",
        ]
        self.assertEqual(PROBE.layout_counts(lines), {"requests":4,"sessions":3,"closedSessions":3})

    def test_unreadable_or_missing_log_fails_without_emitting_zero_counts(self):
        for error in (FileNotFoundError("synthetic missing log"), PermissionError("synthetic unreadable log")):
            with self.subTest(error=type(error).__name__), mock.patch("builtins.open", side_effect=error):
                with self.assertRaises(type(error)):
                    PROBE.main(["--layout-requests"])

    def test_missing_request_process_is_unknown_not_zero(self):
        with self.assertRaises(ValueError):
            PROBE.layout_counts(["unexpected request 1: opendir"])


if __name__ == "__main__":
    unittest.main()
