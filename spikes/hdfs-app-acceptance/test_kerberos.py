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


if __name__ == "__main__":
    unittest.main()
