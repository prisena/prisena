"""Offline harness orchestration tests. Every external operation is mocked."""

import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

SPEC = importlib.util.spec_from_file_location("ftp_harness_run", pathlib.Path(__file__).with_name("run.py"))
HARNESS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(HARNESS)


class HarnessTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory(dir=HARNESS.REPOSITORY / "target")
        self.addCleanup(self.directory.cleanup)
        patch = mock.patch.object(HARNESS, "WORK", pathlib.Path(self.directory.name) / "work")
        patch.start()
        self.addCleanup(patch.stop)
        log = mock.patch.object(HARNESS, "log")
        log.start()
        self.addCleanup(log.stop)

    def test_default_up_keeps_four_servers_and_opt_in_is_capture_only(self):
        for enabled in (False, True):
            with self.subTest(with_nosize=enabled):
                commands = []

                def external(args, **_kwargs):
                    commands.append(args)
                    return subprocess.CompletedProcess(args, 0, "", "")

                with mock.patch.object(HARNESS, "run", side_effect=external), \
                        mock.patch.object(HARNESS, "build_binary"), \
                        mock.patch.object(HARNESS, "assert_ports_free") as ports, \
                        mock.patch.object(HARNESS, "wait_ready"):
                    HARNESS.up(enabled)
                config = json.loads((HARNESS.WORK / "config.json").read_text())
                self.assertEqual(len(config["servers"]), 4)
                self.assertEqual(len(config["capture_servers"]), 5 if enabled else 4)
                self.assertEqual(len(ports.call_args.args[0]), 5 if enabled else 4)
                starts = [args for args in commands if args[:3] == ["docker", "run", "-d"]]
                self.assertEqual(len(starts), 5 if enabled else 4)
                builds = [args for args in commands if args[:2] == ["docker", "build"]]
                self.assertEqual(any("WITH_NOSIZE=1" in args for args in builds), enabled)
                ordinary_ports = {port for server in HARNESS.SERVERS for port in HARNESS.host_ports(server)}
                self.assertNotIn(2126, ordinary_ports)
                self.assertNotIn(30070, ordinary_ports)

    def test_capture_failure_preserves_record_cleanup_and_perf_before_exit(self):
        self._failed_capture_records_all(subprocess.CompletedProcess(["fake"], 1, "", ""))

    def test_capture_timeout_preserves_record_cleanup_and_perf_before_exit(self):
        self._failed_capture_records_all(subprocess.TimeoutExpired(["fake"], 1200))

    def test_capture_requires_known_zero_residual_connections(self):
        HARNESS.WORK.mkdir()
        for remaining, expected in [(0, True), (1, False), (None, False)]:
            with self.subTest(remaining=remaining):
                def external(args, **kwargs):
                    pathlib.Path(kwargs["env"]["PRISENA_FTP_HARNESS_OUT"]).write_text(json.dumps({
                        "pass": True,
                        "cases": {"proftpd:capture-cancel": {
                            "pass": True, "terminal": "canceled", "cleanup_calls": 1,
                            "cleanup": {"abort_replies": [], "sentinel_replies": [], "control_retired": True},
                        }},
                    }))
                    return subprocess.CompletedProcess(args, 0, "", "")

                with mock.patch.object(HARNESS, "run", side_effect=external), \
                        mock.patch.object(HARNESS, "environment", return_value={}), \
                        mock.patch.object(HARNESS, "all_server_connections", return_value={"proftpd": remaining}):
                    self.assertEqual(HARNESS.driver_capture("fake-test-binary"), expected)
                report = json.loads((HARNESS.WORK / "driver-capture.json").read_text())
                self.assertEqual(report["pass"], expected)
                self.assertEqual(report["cases"]["proftpd:capture-cancel"]["cleanup"]["abort_replies"], [])

    def test_failed_server_observation_is_unknown_not_zero(self):
        for result in [subprocess.CompletedProcess([], 1, "", ""), subprocess.CompletedProcess([], 0, "", "")]:
            with mock.patch.object(HARNESS, "run", return_value=result):
                self.assertIsNone(HARNESS.server_connections(HARNESS.SERVERS[0]))

    def _failed_capture_records_all(self, result):
        record = pathlib.Path(self.directory.name) / "record.json"
        steps = []

        def setup(_with_nosize):
            HARNESS.WORK.mkdir()
            (HARNESS.WORK / "config.json").write_text("{}")

        def report(name):
            def write(*_args):
                steps.append(name)
                (HARNESS.WORK / f"{name}.json").write_text(json.dumps({"recorded": True}))
            return write

        def cleanup(*_args, **_kwargs):
            steps.append("cleanup")
            return {"released": True}

        kwargs = {"side_effect": result} if isinstance(result, Exception) else {"return_value": result}
        with mock.patch.object(sys, "argv", ["run.py", "all", "--driver", "both", "--record", str(record)]), \
                mock.patch.object(HARNESS, "up", side_effect=setup), \
                mock.patch.object(HARNESS, "build_driver_harness", return_value="fake-test-binary"), \
                mock.patch.object(HARNESS, "environment", return_value={}), \
                mock.patch.object(HARNESS, "all_server_connections", return_value={}), \
                mock.patch.object(HARNESS, "run", **kwargs), \
                mock.patch.object(HARNESS, "matrix", side_effect=report("matrix")), \
                mock.patch.object(HARNESS, "perf", side_effect=report("perf")), \
                mock.patch.object(HARNESS, "driver_matrix", side_effect=report("driver-matrix")), \
                mock.patch.object(HARNESS, "driver_perf", side_effect=report("driver-perf")), \
                mock.patch.object(HARNESS, "down", side_effect=cleanup):
            with self.assertRaises(SystemExit) as exited:
                HARNESS.main()
        self.assertEqual(exited.exception.code, 1)
        combined = json.loads(record.read_text())
        self.assertEqual(json.loads((HARNESS.WORK / "results.json").read_text()), combined)
        self.assertFalse(combined["driver_capture"]["pass"])
        self.assertTrue(combined["matrix"]["recorded"])
        self.assertTrue(combined["perf"]["recorded"])
        self.assertTrue(combined["driver_perf"]["recorded"])
        self.assertTrue(combined["cleanup"]["released"])
        self.assertEqual(steps[-2:], ["driver-perf", "cleanup"])


if __name__ == "__main__":
    unittest.main()
