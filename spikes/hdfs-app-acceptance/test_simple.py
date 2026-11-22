import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

import acceptance
from container import fixture


class FixtureTests(unittest.TestCase):
    def test_only_loopback_endpoints_pass_publication_check(self):
        ports = {
            "18020/tcp": [{"HostIp": "127.0.0.1", "HostPort": "18020"}],
            "19866/tcp": [{"HostIp": "127.0.0.1", "HostPort": "19866"}],
        }
        state = {"NetworkSettings": {"Ports": ports}}
        acceptance.verify_publication(state, 18020, 19866)
        ports["19866/tcp"][0]["HostIp"] = "0.0.0.0"
        with self.assertRaisesRegex(acceptance.FixtureError, "loopback"):
            acceptance.verify_publication(state, 18020, 19866)

    def test_unlabelled_container_cannot_be_removed(self):
        state = {"Config": {"Labels": None}, "Image": acceptance.IMAGE, "Id": "user-container"}
        inspect = subprocess.CompletedProcess([], 0, json.dumps([state]), "")
        docker = acceptance.Docker("docker")
        with patch.object(docker, "run", return_value=inspect) as invoked:
            with self.assertRaisesRegex(acceptance.FixtureError, "another workload"):
                acceptance.down(docker)
        invoked.assert_called_once_with("container", "inspect", acceptance.NAME, checked=False)

    def test_run_removes_its_own_container_when_tests_fail(self):
        docker = acceptance.Docker("docker")
        failure = subprocess.CalledProcessError(1, ["cargo", "test"])
        with patch.object(acceptance, "up", return_value="our-container") as up, patch.object(acceptance, "verify", return_value={}), \
                patch.object(acceptance, "tests", side_effect=failure), patch.object(acceptance, "down", return_value=0) as down:
            with self.assertRaises(subprocess.CalledProcessError):
                acceptance.run_all(docker, argparse.Namespace())
        down.assert_called_once_with(docker, up.call_args.args[2], "our-container")

    def test_cleanup_preserves_a_different_run(self):
        docker = acceptance.Docker("docker")
        state = {"Config": {"Labels": {acceptance.RUN_LABEL: "other-run"}}}
        with patch.object(docker, "owned", return_value=state), patch.object(docker, "run") as invoked:
            acceptance.down(docker, "our-run")
        invoked.assert_not_called()

    def test_mutation_rejects_a_replaced_fixture(self):
        docker = acceptance.Docker("docker")
        replacement = {"Id": "replacement", "State": {"Running": True},
            "Config": {"Labels": {acceptance.RUN_LABEL: "other-run"}}}
        with patch.object(docker, "owned", return_value=replacement) as inspected:
            with self.assertRaisesRegex(acceptance.FixtureError, "run changed"):
                acceptance.require_running(docker, "our-container", "our-run")
        inspected.assert_called_once_with("our-container")

    def test_stock_configuration_has_no_credential_paths(self):
        with tempfile.TemporaryDirectory() as directory:
            conf = Path(directory) / "conf"
            with patch.object(fixture, "CONF", conf), patch.object(fixture, "LOGS", Path(directory) / "logs"):
                fixture.write_configuration(18020, 19866)
            properties = {}
            for site in [conf / "core-site.xml", conf / "hdfs-site.xml"]:
                properties.update({node.findtext("name"): node.findtext("value") for node in ET.parse(site).getroot()})
        self.assertEqual(properties["hadoop.security.authentication"], "simple")
        self.assertEqual(properties["dfs.block.access.token.enable"], "false")
        self.assertEqual(properties["dfs.encrypt.data.transfer"], "false")
        self.assertFalse(any("kerberos" in key or "keytab" in key for key in properties))


if __name__ == "__main__":
    unittest.main()
