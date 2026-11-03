"""Offline cleanup checks using fake Docker processes, never real containers."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("sftp_cleanup", HERE / "cleanup.py")
CLEANUP = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(CLEANUP)


class CleanupTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="prisena-sftp-cleanup-test-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.work = self.root / "work"
        self.fake = self.root / "docker"
        self.fake.write_text("#!" + sys.executable + "\n" +
            "import os,sys,time\nmode=os.environ.get('FAKE_DOCKER','success')\n" +
            "if mode == 'timeout': time.sleep(0.3)\n" +
            "if mode == 'nonzero': sys.exit(4)\n" +
            "if mode == 'image_nonzero' and sys.argv[1] == 'image': sys.exit(6)\n" +
            "if mode == 'probe_nonzero' and sys.argv[1] == 'ps': sys.exit(5)\n" +
            "if mode == 'residual' and sys.argv[1] == 'ps': print('test-container')\n")
        self.fake.chmod(0o700)

    def seed(self):
        self.work.mkdir(exist_ok=True)
        (self.work / "synthetic-secret").write_text("test-only")

    def test_fake_process_success_nonzero_timeout_oserror_and_residuals(self):
        for mode in ("success", "nonzero", "timeout", "oserror", "probe_nonzero", "image_nonzero", "residual"):
            with self.subTest(mode=mode), mock.patch.dict(os.environ, {"FAKE_DOCKER":mode}):
                self.seed()
                docker = str(self.fake) if mode != "oserror" else str(self.root / "missing-docker")
                result = CLEANUP.cleanup(docker,"test-container","test-image",mode != "image_nonzero",self.work,timeout=0.06 if mode == "timeout" else 2)
                self.assertEqual(result["released"],mode == "success")
                self.assertFalse(self.work.exists())
                if mode in ("timeout", "oserror", "probe_nonzero", "nonzero"):
                    self.assertIsNone(result["remaining_containers"])

    def test_local_cleanup_failure_cannot_succeed(self):
        self.seed()
        with mock.patch.object(CLEANUP.shutil,"rmtree",side_effect=OSError("synthetic")):
            result = CLEANUP.cleanup(str(self.fake),"test-container","test-image",True,self.work)
        self.assertFalse(result["released"])
        self.assertTrue(self.work.exists())

    def test_exit_trap_preserves_primary_status_and_fails_on_cleanup_error(self):
        for primary, mode, expected in [(0,"success",0),(0,"nonzero",1),(7,"nonzero",7),(7,"success",7)]:
            with self.subTest(primary=primary,mode=mode):
                self.seed()
                env = {**os.environ,"FAKE_DOCKER":mode,"HERE":str(HERE.parent),"WORK":str(self.work),
                       "RESULTS":str(self.root / "results"),"DOCKER":str(self.fake),
                       "CONTAINER":"test-container","IMAGE":"test-image","KEEP_IMAGE":"1"}
                result = subprocess.run(["bash","-c", '. "$HERE/harness/cleanup.sh"; trap cleanup EXIT; exit "$1"',
                                         "test",str(primary)],env=env,capture_output=True,text=True,timeout=10)
                self.assertEqual(result.returncode,expected,result.stderr)
                self.assertFalse(self.work.exists())
                report = json.loads((self.root / "results/cleanup.json").read_text())
                self.assertEqual(report["released"],mode == "success")


if __name__ == "__main__":
    unittest.main()
