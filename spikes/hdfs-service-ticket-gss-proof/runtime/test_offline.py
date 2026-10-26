"""Offline ownership/endpoint/evidence regressions; never contacts Docker/HDFS."""
import argparse
import copy
import json
import os
from pathlib import Path
import tempfile
import subprocess
import sys
import unittest
from unittest.mock import patch
from proof_runtime import docker_cli, docker_environment, local_docker_host, owned_runtime
from verify_evidence import protection, verify


class OfflineGuards(unittest.TestCase):
    def test_only_bounded_local_socket(self):
        with tempfile.TemporaryDirectory() as folder:
            endpoint = Path(folder) / 'docker.sock'
            # Parser acceptance is isolated from host socket creation privileges.
            with patch.object(Path, 'is_socket', return_value=True):
                self.assertEqual(local_docker_host('unix://' + str(endpoint)), 'unix://' + str(endpoint))
            endpoint.touch()
            with self.assertRaises(argparse.ArgumentTypeError):
                local_docker_host('unix://' + str(endpoint))
            for value in ['tcp://127.0.0.1:2375', 'unix://relative', 'unix:///missing', 'unix:///' + 'a' * 104, 'unix:///x%2fy', 'unix:///x\n']:
                with self.assertRaises(argparse.ArgumentTypeError):
                    local_docker_host(value)

    def test_inherited_docker_options_removed(self):
        with patch.dict(os.environ, {'DOCKER_HOST': 'tcp://example.invalid', 'DOCKER_CONTEXT': 'wrong', 'DOCKER_CONFIG': '/not-read', 'PATH': '/bin'}, clear=True):
            self.assertEqual(docker_environment(), {'PATH': '/bin'})

    def test_preparation_is_portable_and_owned(self):
        with tempfile.TemporaryDirectory() as folder:
            result = subprocess.run([sys.executable, str(Path(__file__).with_name('prepare_runtime.py')),
                                     '--runtime-parent', folder], check=True, capture_output=True, text=True)
            root, meta = owned_runtime(result.stdout.strip())
            self.assertEqual(root.parent, Path(folder).resolve())
            self.assertEqual(meta['fixture']['bytes'], 346300)
            docker_cli(root, 'unix:///not-contacted')
            (root / 'docker-config/config.json').write_text('{"credsStore":"must-not-use"}')
            with self.assertRaises(ValueError):
                docker_cli(root, 'unix:///not-contacted')

    def test_sealed_evidence_and_semantic_guards(self):
        root = Path(__file__).resolve().parent
        result = verify(root / 'evidence', root.parent / 'evidence/rejected-first-matrix.json')
        self.assertEqual(result['finalCases'], 8)
        cases = json.loads((root / 'evidence/native-matrix.json').read_text())['matrix']['cases']
        mutated = copy.deepcopy(cases[2])
        next(e for e in mutated['events'] if e['event'] == 'actualProtectionEvidence')['protectedRecordFailureMajor'] = 0
        with self.assertRaises(ValueError):
            protection(mutated, 1, 393216)
        mutated = copy.deepcopy(cases[0])
        next(e for e in mutated['events'] if e['event'] == 'actualProtectionEvidence')['jobAccountZeroProven'] = True
        with self.assertRaises(ValueError):
            protection(mutated, 7, 0)


if __name__ == '__main__':
    unittest.main()
