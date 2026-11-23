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
        self.directory = tempfile.TemporaryDirectory(prefix="prisena-ftp-harness-test-")
        self.addCleanup(self.directory.cleanup)
        patch = mock.patch.object(HARNESS, "WORK", pathlib.Path(self.directory.name) / "work")
        patch.start()
        self.addCleanup(patch.stop)
        log = mock.patch.object(HARNESS, "log")
        log.start()
        self.addCleanup(log.stop)

    def test_standalone_prototype_hashes_only_its_own_sources(self):
        repository = pathlib.Path(self.directory.name)
        spike = repository / "spikes" / "ftps"
        harness = spike / "harness"
        harness.mkdir(parents=True)
        for relative in ("Cargo.toml", "Cargo.lock", "run.sh", "check.sh", "harness/run.py"):
            (spike / relative).write_text(relative)
        with mock.patch.multiple(HARNESS, REPOSITORY=repository, SPIKE=spike,
                                 HARNESS=harness, DRIVER_BINARY=None):
            self.assertEqual(set(HARNESS.source_hashes()), {
                "Cargo.toml", "Cargo.lock", "run.sh", "check.sh", "harness/run.py",
            })

    def test_default_up_keeps_four_servers_and_opt_in_is_capture_only(self):
        for enabled in (False, True):
            with self.subTest(with_nosize=enabled), \
                    mock.patch.object(HARNESS, "WORK", HARNESS.WORK.with_name(f"work-{enabled}")):
                commands = []
                HARNESS.reserve_fixture()
                owner = HARNESS.fixture_label().split("=", 1)[1]

                def external(args, **_kwargs):
                    commands.append(args)
                    out = owner if args[:3] == ["docker", "volume", "inspect"] else ""
                    return subprocess.CompletedProcess(args, 0, out, "")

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
                self.assertTrue(all(HARNESS.fixture_label() in args for args in starts))
                builds = [args for args in commands if args[:2] == ["docker", "build"]]
                self.assertEqual(any("WITH_NOSIZE=1" in args for args in builds), enabled)
                ordinary_ports = {port for server in HARNESS.SERVERS for port in HARNESS.host_ports(server)}
                self.assertNotIn(2126, ordinary_ports)
                self.assertNotIn(30070, ordinary_ports)

    def test_second_start_cannot_clean_up_a_reserved_fixture(self):
        HARNESS.reserve_fixture()
        owner = HARNESS.fixture_label()
        self._local_secrets()
        with mock.patch.object(sys, "argv", ["run.py", "all", "--driver", "prototype"]), \
                mock.patch.object(HARNESS, "down") as down:
            with self.assertRaises(SystemExit):
                HARNESS.main()
        down.assert_not_called()
        self.assertEqual(HARNESS.fixture_label(), owner)
        self.assertEqual((HARNESS.WORK / "tls" / "synthetic").read_text(), "test-only")

    def test_port_collision_cleanup_keeps_another_runs_files(self):
        HARNESS.reserve_fixture()
        self._local_secrets()
        sibling = HARNESS.WORK
        with mock.patch.object(HARNESS, "WORK", sibling.with_name("work-new-run")), \
                mock.patch.object(sys, "argv", ["run.py", "all", "--driver", "prototype"]), \
                mock.patch.object(HARNESS, "run", return_value=subprocess.CompletedProcess([], 0, "", "")) as docker, \
                mock.patch.object(HARNESS, "assert_ports_free", side_effect=SystemExit("ports in use")):
            with self.assertRaisesRegex(SystemExit, "ports in use"):
                HARNESS.main()
            self.assertFalse((HARNESS.WORK / "owner").exists())
        self.assertTrue(all("rm" not in call.args[0] for call in docker.call_args_list))
        self.assertEqual((sibling / "secrets" / "synthetic").read_text(), "test-only")
        self.assertEqual((sibling / "tls" / "synthetic").read_text(), "test-only")

    def test_same_run_cannot_restart_while_results_are_published(self):
        def release(*_args):
            (HARNESS.WORK / "owner").unlink()
            return {"released": True}

        def publish(*_args):
            with self.assertRaisesRegex(SystemExit, "fixture run is busy"):
                HARNESS.main()
            self.assertFalse((HARNESS.WORK / "owner").exists())

        with mock.patch.object(sys, "argv", ["run.py", "all", "--driver", "prototype"]), \
                mock.patch.object(HARNESS, "up"), mock.patch.object(HARNESS, "environment", return_value={}), \
                mock.patch.object(HARNESS, "matrix"), mock.patch.object(HARNESS, "perf"), \
                mock.patch.object(HARNESS, "down", side_effect=release), \
                mock.patch.object(HARNESS, "save_results", side_effect=publish) as save:
            HARNESS.main()
        save.assert_called_once()

    def test_capture_failure_preserves_record_cleanup_and_perf_before_exit(self):
        self._failed_capture_records_all(subprocess.CompletedProcess(["fake"], 1, "", ""))

    def test_capture_timeout_preserves_record_cleanup_and_perf_before_exit(self):
        self._failed_capture_records_all(subprocess.TimeoutExpired(["fake"], 1200))

    def test_capture_requires_known_zero_residual_connections(self):
        HARNESS.reserve_fixture()
        for remaining, expected in [(0, True), (1, False), (None, False)]:
            with self.subTest(remaining=remaining):
                def external(args, **kwargs):
                    self.assertEqual(kwargs["env"]["PRISENA_FTP_HARNESS_VOLUME"], HARNESS.VOLUME)
                    self.assertEqual(kwargs["env"]["PRISENA_FTP_HARNESS_OWNER"], HARNESS.fixture_label().split("=", 1)[1])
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

    def test_explicit_protocol_profile_is_shared_by_core_and_certificate_generator(self):
        for profile in ("debug", "release"):
            with self.subTest(profile=profile):
                calls = []
                def external(args, **_kwargs):
                    calls.append(args)
                    return subprocess.CompletedProcess(args, 0, json.dumps({
                        "reason":"compiler-artifact", "target":{"name":"prisena_core"},
                        "profile":{"test":True}, "executable":"/synthetic/core-test",
                    }), "")
                with mock.patch.object(HARNESS,"HARNESS_PROFILE",profile), \
                        mock.patch.object(HARNESS,"run",side_effect=external):
                    HARNESS.build_binary()
                    self.assertEqual(HARNESS.build_driver_harness(),"/synthetic/core-test")
                self.assertEqual(len(calls),2)
                self.assertTrue(all(("--release" in call) == (profile == "release") for call in calls))
                self.assertTrue(all("--locked" in call for call in calls))

    def test_standalone_layout_refuses_debug_before_any_external_operation(self):
        with mock.patch.object(sys,"argv",["run.py","layout","--debug-harness"]), \
                mock.patch.object(HARNESS,"run") as external, \
                mock.patch.object(HARNESS,"build_driver_harness") as build, \
                mock.patch.object(HARNESS,"driver_layout") as layout, \
                mock.patch("sys.stderr"):
            with self.assertRaises(SystemExit) as raised:
                HARNESS.main()
        self.assertEqual(raised.exception.code,2)
        external.assert_not_called()
        build.assert_not_called()
        layout.assert_not_called()

    def test_slice_netem_requires_readback_inside_only_the_owned_namespace(self):
        HARNESS.reserve_fixture()
        calls = []
        def external(args, **kwargs):
            calls.append(args)
            self.assertEqual(kwargs["timeout"], 30)
            return subprocess.CompletedProcess(args, 0, "qdisc netem 1: root delay 25ms", "")
        server = HARNESS.SERVERS[2]
        with mock.patch.object(HARNESS, "run", side_effect=external):
            self.assertIn("delay 25ms", HARNESS.slice_netem(server, 25))
        self.assertEqual(len(calls), 2)
        self.assertTrue(all(HARNESS.fixture_label() in args for args in calls))
        for args in calls:
            self.assertIn("--pull=never", args)
            self.assertEqual(args[args.index("--network") + 1], f"container:{HARNESS.container(server)}")
            self.assertEqual(args[args.index("--cap-add") + 1], "NET_ADMIN")
            self.assertNotIn("host", args)
        for qdisc in ("", "qdisc noqueue", "qdisc netem root delay 50ms"):
            with self.subTest(qdisc=qdisc), mock.patch.object(HARNESS, "run",
                    return_value=subprocess.CompletedProcess([], 0, qdisc, "")):
                with self.assertRaises(RuntimeError):
                    HARNESS.slice_netem(server, 25)
        with mock.patch.object(HARNESS, "run") as external:
            with self.assertRaises(ValueError):
                HARNESS.slice_netem({"name": "not-owned"}, 25)
            external.assert_not_called()

    def test_slice_measurement_failure_still_clears_every_netem_and_retains_records(self):
        HARNESS.reserve_fixture()
        def external(args, **kwargs):
            if args[:3] == ["docker", "image", "inspect"]:
                return subprocess.CompletedProcess(args, 0, "sha256:synthetic-image", "")
            return subprocess.CompletedProcess(args, 1, "", "synthetic measured process failure")
        with mock.patch.object(HARNESS, "run", side_effect=external), \
                mock.patch.object(HARNESS, "slice_netem", return_value="synthetic-qdisc") as netem, \
                mock.patch.object(HARNESS, "all_server_connections", return_value={"pure-ftpd-raised": 0, "proftpd": 0}):
            self.assertFalse(HARNESS.driver_slice("synthetic-test"))
        report = json.loads((HARNESS.WORK / "driver-slice.json").read_text())
        self.assertEqual(len(report["rows"]), 6)
        self.assertTrue(all(row["exit"] == 1 and not row["pass"] for row in report["rows"]))
        self.assertEqual([call.args[1] for call in netem.call_args_list], [25, 0, 50, 0, 100, 0] * 2)

    def test_slice_netem_command_error_is_recorded_before_cleanup(self):
        HARNESS.reserve_fixture()
        def netem(_server, delay):
            if delay:
                raise SystemExit("synthetic tc command failed")
            return "qdisc noqueue"
        with mock.patch.object(HARNESS, "run", return_value=subprocess.CompletedProcess([], 0, "synthetic-image", "")), \
                mock.patch.object(HARNESS, "slice_netem", side_effect=netem) as probe, \
                mock.patch.object(HARNESS, "all_server_connections", return_value={"pure-ftpd-raised": 0, "proftpd": 0}):
            self.assertFalse(HARNESS.driver_slice("synthetic-test"))
        report = json.loads((HARNESS.WORK / "driver-slice.json").read_text())
        self.assertEqual(len(report["rows"]), 6)
        self.assertTrue(all(row["run_failure"]["kind"] == "SystemExit" and not row["pass"] for row in report["rows"]))
        self.assertEqual([call.args[1] for call in probe.call_args_list], [25, 0, 50, 0, 100, 0] * 2)

    def test_slice_netem_cleanup_failure_cannot_report_success(self):
        HARNESS.reserve_fixture()
        def external(args, **kwargs):
            if args[:3] == ["docker", "image", "inspect"]:
                return subprocess.CompletedProcess(args, 0, "sha256:synthetic-image", "")
            pathlib.Path(kwargs["env"]["PRISENA_FTP_HARNESS_OUT"]).write_text(json.dumps({
                "client_sockets_before": 2, "client_sockets_after": 2}))
            return subprocess.CompletedProcess(args, 0, "", "")
        def netem(_server, delay):
            if delay == 0:
                raise OSError("synthetic qdisc probe failure")
            return "synthetic-qdisc"
        with mock.patch.object(HARNESS, "run", side_effect=external), \
                mock.patch.object(HARNESS, "slice_netem", side_effect=netem), \
                mock.patch.object(HARNESS, "all_server_connections", return_value={"pure-ftpd-raised": 0, "proftpd": 0}):
            self.assertFalse(HARNESS.driver_slice("synthetic-test"))
        report = json.loads((HARNESS.WORK / "driver-slice.json").read_text())
        self.assertTrue(all(not row["pass"] and "netem_cleanup_failure" in row for row in report["rows"]))

    def test_slice_all_preserves_setup_failure_and_unconditional_original_cleanup(self):
        original = subprocess.TimeoutExpired(["synthetic-setup"], 1)
        with mock.patch.object(sys, "argv", ["run.py", "slice-all"]), \
                mock.patch.object(HARNESS, "build_driver_harness", return_value="fake"), \
                mock.patch.object(HARNESS, "up", side_effect=original), \
                mock.patch.object(HARNESS, "down", return_value={"released": False}) as cleanup, \
                mock.patch.object(HARNESS, "save_results") as save:
            with self.assertRaises(subprocess.TimeoutExpired) as raised:
                HARNESS.main()
        self.assertIs(raised.exception, original)
        cleanup.assert_called_once()
        self.assertFalse(save.call_args.args[0]["cleanup"]["released"])
        self.assertEqual(save.call_args.kwargs["names"], ("driver-slice",))

    def _local_secrets(self):
        for name in ("secrets", "tls"):
            path = HARNESS.WORK / name
            path.mkdir(parents=True, exist_ok=True)
            (path / "synthetic").write_text("test-only")

    def test_cleanup_always_removes_local_secrets_and_refuses_unknown_remote_state(self):
        for mode in ("success", "nonzero", "timeout", "oserror", "probe_nonzero", "volume_probe_nonzero", "residual", "volume_residual"):
            with self.subTest(mode=mode):
                HARNESS.reserve_fixture()
                self._local_secrets()
                container_probes = 0
                volume_probes = 0
                def external(args, **kwargs):
                    nonlocal container_probes, volume_probes
                    self.assertEqual(kwargs["timeout"], 30)
                    deleting = args[1] == "rm"
                    verifying = args[1] == "ps"
                    volume_probe = args[1:3] == ["volume", "ls"]
                    if deleting and mode == "timeout":
                        raise subprocess.TimeoutExpired(args, 30)
                    if deleting and mode == "oserror":
                        raise OSError("synthetic daemon failure")
                    rc = 3 if (deleting and mode == "nonzero") or (verifying and mode == "probe_nonzero") or (volume_probe and mode == "volume_probe_nonzero") else 0
                    out = ""
                    if verifying:
                        container_probes += 1
                        if container_probes == 1 or mode == "residual":
                            out = "1" * 64
                    if volume_probe:
                        volume_probes += 1
                        if volume_probes == 1 or mode == "volume_residual":
                            out = HARNESS.VOLUME
                    return subprocess.CompletedProcess(args, rc, out, "")
                with mock.patch.object(HARNESS, "run", side_effect=external):
                    report = HARNESS.down()
                self.assertEqual(report["released"], mode == "success")
                self.assertFalse((HARNESS.WORK / "secrets").exists())
                self.assertFalse((HARNESS.WORK / "tls").exists())
                self.assertEqual((HARNESS.WORK / "owner").exists(), mode != "success")
                (HARNESS.WORK / "owner").unlink(missing_ok=True)
                if mode == "probe_nonzero":
                    self.assertIsNone(report["leftover_containers"])
                if mode == "volume_probe_nonzero":
                    self.assertIsNone(report["leftover_volumes"])

    def test_local_cleanup_failure_cannot_report_success(self):
        HARNESS.reserve_fixture()
        self._local_secrets()
        with mock.patch.object(HARNESS, "run", return_value=subprocess.CompletedProcess([], 0, "", "")), \
                mock.patch.object(HARNESS.shutil, "rmtree", side_effect=OSError("synthetic local failure")):
            report = HARNESS.down()
        self.assertFalse(report["released"])
        self.assertEqual(len([error for error in report["errors"] if error["phase"].startswith("remove-local:")]), 2)

    def test_layout_all_preserves_primary_failure_and_records_failed_cleanup(self):
        original = subprocess.TimeoutExpired(["synthetic-layout"], 1)
        record = pathlib.Path(self.directory.name) / "layout.json"
        def setup(**_kwargs):
            self._local_secrets()
            raise original
        with mock.patch.object(sys, "argv", ["run.py", "layout-all", "--record", str(record)]), \
                mock.patch.object(HARNESS, "build_driver_harness", return_value="fake"), \
                mock.patch.object(HARNESS, "up", side_effect=setup), \
                mock.patch.object(HARNESS, "run", side_effect=OSError("synthetic daemon unavailable")):
            with self.assertRaises(subprocess.TimeoutExpired) as raised:
                HARNESS.main()
        self.assertIs(raised.exception, original)
        report = json.loads(record.read_text())
        self.assertEqual(report["run_failure"]["kind"], "TimeoutExpired")
        self.assertFalse(report["cleanup"]["released"])
        self.assertFalse((HARNESS.WORK / "secrets").exists())
        self.assertFalse((HARNESS.WORK / "tls").exists())

    def test_layout_all_cleanup_failure_changes_success_to_nonzero(self):
        with mock.patch.object(sys, "argv", ["run.py", "layout-all"]), \
                mock.patch.object(HARNESS, "build_driver_harness", return_value="fake"), \
                mock.patch.object(HARNESS, "up"), \
                mock.patch.object(HARNESS, "environment", return_value={}), \
                mock.patch.object(HARNESS, "driver_layout", return_value=True), \
                mock.patch.object(HARNESS, "down", return_value={"released":False,"errors":["synthetic"]}):
            with self.assertRaises(SystemExit) as raised:
                HARNESS.main()
        self.assertEqual(raised.exception.code, 1)

    def _failed_capture_records_all(self, result):
        record = pathlib.Path(self.directory.name) / "record.json"
        steps = []

        def setup(_with_nosize):
            HARNESS.WORK.mkdir(exist_ok=True)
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
