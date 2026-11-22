import argparse
import base64
from contextlib import redirect_stdout
import io
import json
from pathlib import Path
import stat
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

import acceptance
from container import kerberos


class KerberosFixtureTests(unittest.TestCase):
    def test_output_guard_refuses_raw_and_encoded_fixture_keys(self):
        key = bytes(range(128, 160))
        keytab = b"\x05\x02synthetic-record" + key
        acceptance.check_test_output(b"authenticated metadata, no key bytes", keytab)
        compact = json.dumps(list(key), separators=(",", ":")).encode("ascii")
        spaced = json.dumps(list(key)).encode("ascii")
        for leaked in (key, key.hex().encode("ascii"), base64.b64encode(key), keytab, compact, spaced):
            with self.subTest(form=len(leaked)), self.assertRaisesRegex(acceptance.FixtureError, "key material appeared"):
                acceptance.check_test_output(b"unexpected output " + leaked, keytab)

    def test_application_counts_use_only_the_fixture_client_and_distinct_directories(self):
        with tempfile.TemporaryDirectory() as directory:
            logs = Path(directory)
            (logs / "kdc.log").write_text(
                f"AS_REQ ISSUE {kerberos.SERVICE}\nAS_REQ NEED_PREAUTH {kerberos.CLIENT}\n"
                f"AS_REQ ISSUE {kerberos.CLIENT}\nTGS_REQ ISSUE {kerberos.CLIENT}\n"
            )
            (logs / "namenode.log").write_text(
                f"ugi={kerberos.SERVICE} cmd=listStatus src=/browse/dir-01\n"
                f"ugi={kerberos.CLIENT} cmd=listStatus src=/browse/dir-02\n" * 2
                + f"ugi={kerberos.CLIENT} cmd=listStatus src=/browse/dir-03\n"
            )
            output = io.StringIO()
            with patch.object(kerberos, "LOGS", logs), redirect_stdout(output):
                kerberos.counts()
        self.assertEqual(json.loads(output.getvalue()), {"asIssued": 1, "tgsIssued": 1, "directoriesListed": 2})

    def test_database_setup_timeout_does_not_report_credentials(self):
        secret = "disposable-test-secret"
        timeout = subprocess.TimeoutExpired(["kdb5_util", "-P", secret], 60)
        with patch.object(kerberos.secrets, "token_hex", return_value=secret), \
                patch.object(kerberos.subprocess, "run", side_effect=timeout) as attempted:
            with self.assertRaisesRegex(kerberos.FixtureError, "^kdb5_util timed out$") as caught:
                kerberos.create_principals(20)
        self.assertNotIn(secret, str(caught.exception))
        self.assertNotIn(secret, attempted.call_args.args[0])
        self.assertEqual(attempted.call_args.kwargs["input"], (secret.encode("ascii") + b"\n") * 2)

    def test_kerberos_profile_rejects_the_simple_container(self):
        docker = acceptance.Docker("docker", acceptance.KERBEROS)
        state = {"Name": "/" + acceptance.NAME, "Image": acceptance.IMAGE,
            "Config": {"Labels": {acceptance.LABEL: acceptance.PROFILE}}}
        inspected = subprocess.CompletedProcess([], 0, json.dumps([state]), "")
        with patch.object(docker, "run", return_value=inspected) as invoked:
            with self.assertRaisesRegex(acceptance.FixtureError, "another workload"):
                acceptance.down(docker)
        invoked.assert_called_once_with("container", "inspect", acceptance.KERBEROS_NAME, checked=False)

    def test_keytab_export_is_private_and_exclusive(self):
        docker = acceptance.Docker("docker", acceptance.KERBEROS)
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "client.keytab"
            def copy_fixture(*args, **kwargs):
                kwargs["stdout"].write(b"\x05\x02synthetic fixture")
            with patch.object(acceptance.subprocess, "run", side_effect=copy_fixture) as copied:
                docker.export_client_keytab("fixture-container", target)
                with self.assertRaises(FileExistsError):
                    docker.export_client_keytab("fixture-container", target)
            self.assertEqual(stat.S_IMODE(target.stat().st_mode), 0o600)
            self.assertEqual(target.read_bytes(), b"\x05\x02synthetic fixture")
            copied.assert_called_once()

    def test_stock_profile_selects_the_protection_and_enables_both_aes_types(self):
        for protection in kerberos.PROTECTIONS:
            with self.subTest(protection=protection), tempfile.TemporaryDirectory() as directory:
                conf = Path(directory) / "conf"
                with patch.object(kerberos, "CONF", conf), patch.object(kerberos, "LOGS", Path(directory) / "logs"):
                    kerberos.write_configuration(18020, 18088, protection, 20)
                props = {}
                for site in ("core-site.xml", "hdfs-site.xml"):
                    props.update({node.findtext("name"): node.findtext("value") for node in ET.parse(conf / site).getroot()})
                self.assertEqual(props["hadoop.security.authentication"], "kerberos")
                self.assertEqual(props["hadoop.rpc.protection"], protection)
                self.assertEqual(props["dfs.namenode.kerberos.principal"], kerberos.SERVICE)
                self.assertFalse(any("datanode" in name for name in props))
                kdc = (conf / "kdc.conf").read_text()
                for algorithm in kerberos.ALGORITHMS.values():
                    self.assertIn(algorithm + ":normal", kdc)

    def test_data_profiles_publish_stock_protection_configuration(self):
        self.assertEqual(tuple(kerberos.DATA_PROFILES), acceptance.DATA_PROFILES)
        for profile, (qop, key_mode, aes) in kerberos.DATA_PROFILES.items():
            with self.subTest(profile=profile), tempfile.TemporaryDirectory() as directory:
                conf = Path(directory) / "conf"
                with patch.object(kerberos, "CONF", conf), patch.object(kerberos, "LOGS", Path(directory) / "logs"):
                    kerberos.write_configuration(18020, 18088, "privacy", 20, 19866, profile)
                props = {item.findtext("name"): item.findtext("value")
                         for item in ET.parse(conf / "hdfs-site.xml").getroot()}
                self.assertEqual(props["dfs.http.policy"], "HTTPS_ONLY")
                self.assertEqual(props["dfs.data.transfer.protection"], qop)
                self.assertEqual(props["dfs.datanode.kerberos.principal"], kerberos.DATA_SERVICE)
                self.assertEqual(props["dfs.block.access.token.enable"], "true")
                self.assertEqual(props["dfs.encrypt.data.transfer"], str(key_mode).lower())
                self.assertEqual(props.get("dfs.encrypt.data.transfer.algorithm"), "3des" if key_mode else None)
                self.assertEqual(props.get("dfs.encrypt.data.transfer.cipher.suites"), "AES/CTR/NoPadding" if aes else None)
                self.assertNotIn("dfs.datanode.ignore.secure.ports.for.testing", props)

    def test_secure_data_proof_requires_the_pinned_oracle_and_loopback(self):
        docker = acceptance.Docker("docker", acceptance.KERBEROS_DATA)
        ports = (18020, 18088, 19866)
        state = {"Id": "secure-owned", "NetworkSettings": {"Ports": {
            f"{port}/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(port)}] for port in ports
        }}}
        proof = {"authentication": "kerberos", "dataProfile": "token-aes",
                 "nameNodePort": 18020, "kdcPort": 18088, "dataNodePort": 19866,
                 "oracleSha256": acceptance.ORACLE_SHA}
        with (
            patch.object(acceptance, "require_running", return_value=state),
            patch.object(docker, "fixture", return_value=proof),
            redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(acceptance.verify(docker), proof)
            state["NetworkSettings"]["Ports"]["19866/tcp"][0]["HostIp"] = "0.0.0.0"
            with self.assertRaisesRegex(acceptance.FixtureError, "loopback"):
                acceptance.verify(docker)
            proof["oracleSha256"] = "different"
            with self.assertRaisesRegex(acceptance.FixtureError, "oracle proof differs"):
                acceptance.verify(docker)

    def test_managed_run_refuses_any_mismatched_requested_protection(self):
        docker = acceptance.Docker("docker", acceptance.KERBEROS_DATA)
        args = argparse.Namespace(protection=None, enctype=None, data_protection="key-aes")
        expected = {"protection": "privacy", "ticketEnctype": 20, "dataProfile": "key-aes"}
        for key, wrong in (("protection", "authentication"), ("ticketEnctype", 18),
                           ("dataProfile", "token-privacy")):
            with (
                self.subTest(field=key),
                patch.object(acceptance, "up", return_value="secure-owned") as up,
                patch.object(acceptance, "verify", return_value={**expected, key: wrong}),
                patch.object(acceptance, "tests") as tests,
                patch.object(acceptance, "down", return_value=0) as down,
            ):
                with self.assertRaisesRegex(acceptance.FixtureError, "requested settings"):
                    acceptance.run_all(docker, args)
                tests.assert_not_called()
                down.assert_called_once_with(docker, up.call_args.args[2], "secure-owned")


if __name__ == "__main__":
    unittest.main()
