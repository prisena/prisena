#!/usr/bin/env python3
"""Exercise startup ownership and child cleanup without issuing control writes."""

import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("verify", Path(__file__).with_name("verify.py"))
VERIFIER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VERIFIER)


class VerifierOwnershipTests(unittest.TestCase):
    def start(self, responder, expected, *, poll=(None, None)):
        with tempfile.TemporaryDirectory(prefix="prisena-s3-verifier-unit-") as directory:
            chosen = Path(directory) / "own.jsonl"
            process = mock.Mock(stderr=io.StringIO(), returncode=None)
            process.poll.side_effect = poll
            with (mock.patch.object(VERIFIER.subprocess, "Popen", return_value=process),
                  mock.patch.object(VERIFIER.Fixture, "control", side_effect=responder(chosen)) as control):
                with self.assertRaisesRegex(SystemExit, expected):
                    VERIFIER.Fixture(19384, 19385, 19386, chosen)
            control.assert_called_once_with("GET", "/state", timeout=0.5, limit=16_384)
            process.wait.assert_called_once_with(10)
            self.assertTrue(process.stderr.closed)
            return process

    def test_control_response_from_another_run_reaps_the_child(self):
        process = self.start(
            lambda chosen: [{"log": str(chosen.with_name("other.jsonl")),
                             "port": 19384, "stallPort": 19386}],
            "did not identify this fixture run",
        )
        process.kill.assert_called_once_with()

    def test_invalid_readiness_response_reaps_the_child(self):
        process = self.start(lambda _: ValueError("invalid JSON"), "did not return a fixture readiness record")
        process.kill.assert_called_once_with()

    def test_child_exit_during_readiness_refuses_even_a_matching_record(self):
        process = self.start(
            lambda chosen: [{"log": str(chosen.resolve()), "port": 19384, "stallPort": 19386}],
            "did not identify this fixture run",
            poll=(None, 1, 1),
        )
        process.kill.assert_not_called()


if __name__ == "__main__":
    unittest.main(verbosity=2)
