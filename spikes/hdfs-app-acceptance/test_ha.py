from contextlib import redirect_stdout
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import acceptance
from container import ha


class HaFixtureTests(unittest.TestCase):
    def test_daemons_of_the_same_role_have_distinct_pid_directories(self):
        with tempfile.TemporaryDirectory() as directory:
            logs = Path(directory)
            conf = logs / "conf"
            with (
                patch.object(ha.fixture, "CONF", conf),
                patch.object(ha.fixture, "LOGS", logs),
                patch.object(ha.subprocess, "Popen") as spawn,
                patch.object(ha.fixture, "wait_listening"),
            ):
                services = {}
                ha.start_service("journalnode", "jn1", 24845, services)
                ha.start_service("journalnode", "jn2", 24846, services)
        environments = [call.kwargs["env"] for call in spawn.call_args_list]
        self.assertEqual([env["HADOOP_PID_DIR"] for env in environments], [str(conf / "jn1"), str(conf / "jn2")])

    def test_ha_verification_requires_five_distinct_loopback_ports_and_the_oracle(self):
        docker = acceptance.Docker("docker", acceptance.HA)
        namenodes = [18020, 18021]
        datanodes = [19866, 19867, 19868]
        published = {f"{port}/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(port)}]
                     for port in namenodes + datanodes}
        state = {"Id": "fixture", "NetworkSettings": {"Ports": published}}
        proof = {"authentication": "simple", "nameNodePorts": namenodes, "dataNodePorts": datanodes,
                 "oracleSha256": acceptance.ORACLE_SHA}
        with (
            patch.object(acceptance, "require_running", return_value=state),
            patch.object(docker, "fixture", return_value=proof),
            redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(acceptance.verify(docker), proof)
            published["19868/tcp"][0]["HostIp"] = "0.0.0.0"
            with self.assertRaisesRegex(acceptance.FixtureError, "loopback"):
                acceptance.verify(docker)
            with self.assertRaisesRegex(acceptance.FixtureError, "topology or oracle"):
                with patch.dict(proof, dataNodePorts=[19866, 19867, 19867]):
                    acceptance.verify(docker)

    def test_failed_demotion_does_not_attempt_promotion(self):
        with (
            patch.object(ha, "ready"),
            patch.object(ha, "active_namenode", return_value="nn1"),
            patch.object(ha.fixture, "hdfs", side_effect=ha.fixture.FixtureError("demotion failed")) as command,
        ):
            with self.assertRaisesRegex(ha.fixture.FixtureError, "demotion failed"):
                ha.failover()
        command.assert_called_once_with("haadmin", "-transitionToStandby", "nn1", timeout=10)

    def test_derived_transfer_ports_cannot_wrap_past_the_tcp_range(self):
        with self.assertRaisesRegex(acceptance.FixtureError, "non-privileged TCP ports"):
            acceptance.check_ports(65534, 65535, 65536)
