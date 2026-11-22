from contextlib import redirect_stdout
from hashlib import sha256
import io
from pathlib import Path
from subprocess import CompletedProcess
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

    def test_oracle_verification_uses_file_bytes_even_when_hadoop_logs_to_stdout(self):
        oracle = b"PAR1 owned test bytes PAR1"
        digest = sha256(oracle).hexdigest()
        noise = b"WARN test fixture DataNode was unavailable\n"

        def hdfs(*command, **kwargs):
            if command[:2] == ("dfs", "-ls"):
                output = b"/browse/dir-01\n/browse/oracle.parquet\n"
            elif command[:2] == ("dfs", "-cat"):
                output = noise + oracle
            elif command[:2] == ("dfs", "-get"):
                Path(command[-1]).write_bytes(oracle)
                output = noise
            elif command[0] == "fsck":
                output = b"Live_repl=3\n"
            else:
                self.fail(f"Unexpected Hadoop command: {command!r}")
            return CompletedProcess(command, 0, stdout=output)

        with tempfile.TemporaryDirectory() as directory:
            with (
                patch.object(ha, "ready", return_value={"dataNodePorts": [19866, 19867, 19868]}),
                patch.object(ha, "wait_for_replicas"),
                patch.object(ha, "active_namenode", return_value="nn2"),
                patch.object(ha.fixture, "STATE", Path(directory)),
                patch.object(ha.fixture, "ORACLE_SHA", digest),
                patch.object(ha.fixture, "hdfs", side_effect=hdfs),
                patch.object(ha.subprocess, "run", return_value=CompletedProcess([], 0, stdout=b"Hadoop 3.5.0\n")),
            ):
                self.assertEqual(ha.verify()["oracleSha256"], digest)
                self.assertEqual(list(Path(directory).iterdir()), [])

    def test_derived_transfer_ports_cannot_wrap_past_the_tcp_range(self):
        with self.assertRaisesRegex(acceptance.FixtureError, "non-privileged TCP ports"):
            acceptance.check_ports(65534, 65535, 65536)
