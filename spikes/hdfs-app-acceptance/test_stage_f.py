#!/usr/bin/env python3
"""Pure mocked HD16 checks. No Docker, Java, network or fixture state access."""
import copy
import importlib.util
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

HERE = Path(__file__).resolve().parent


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


tool = load('stage_f_host_test', HERE / 'stage_f.py')
owned = tool.owned


def fact():
    return dict(path=owned.owned_root('unit-run') + '/oracle.parquet', fileId=41,
        length=346300, mtime=100, atime=50, owner='alice', group='supergroup', perm='0644',
        replication=1, blockSize=65536, underConstruction=False, lastBlockComplete=True,
        bytes=346300, sha256=owned.ORACLE_SHA,
        blocks=[dict(poolId='BP-unit', blockId=i + 1, generationStamp=10,
                     offset=i * 65536, length=min(65536, 346300 - i * 65536), corrupt=False)
                for i in range(6)])


class Memory:
    def __init__(self):
        self.record = None
        self.value = fact()
        self.calls = []
        self.fail = None
        self.profile_value = dict(profile='read', runId='unit-run')
        self.saved_phases = []

    def profile(self):
        return self.profile_value

    def load(self):
        return copy.deepcopy(self.record)

    def save(self, value):
        self.saved_phases.append(value['phase'])
        self.record = copy.deepcopy(value)

    def call(self, command, root, target, run_id, *args):
        self.calls.append(command)
        self.value['path'] = root + '/' + target
        if command == 'restore':
            old = self.value
            self.value = fact()
            self.value['path'] = root + '/' + target
            self.value['fileId'] = old['fileId']
            self.value['blocks'] = copy.deepcopy(old['blocks'])
            # Restore can have a new block vector; real validation compares content too.
            self.value['blocks'] = fact()['blocks']
        elif command in ('append', 'concat'):
            n = 4096 if command == 'append' else 65536
            self.value['length'] += n
            self.value['bytes'] += n
            self.value['mtime'] += 1
            self.value['sha256'] = 'a' * 64
            self.value['blocks'].append(dict(poolId='BP-unit', blockId=88,
                generationStamp=11, offset=346300, length=n, corrupt=False))
        elif command == 'truncate-regrow':
            self.value['blocks'][-1]['generationStamp'] += 1
            self.value['mtime'] += 1
        elif command in ('overwrite', 'recreate-aba'):
            self.value['fileId'] += 1
            self.value['blocks'][-1]['blockId'] += 100
            if command == 'overwrite':
                self.value['sha256'] = 'b' * 64
        if command == self.fail:
            raise owned.StageFError('simulated-partial-' + command)
        return copy.deepcopy(self.value)


class SafetyTests(unittest.TestCase):
    def setUp(self):
        self.block_process = patch.object(subprocess, 'run',
            side_effect=AssertionError('unit tests must never start a process'))
        self.block_process.start()
        self.addCleanup(self.block_process.stop)
        self.a = Memory()
        self.e = owned.Executor(self.a)

    def prepare(self):
        self.e.prepare('oracle.parquet')

    def test_target_whitelist(self):
        for target in ('/acceptance/alice/oracle.parquet', '../oracle.parquet', 'concat-tail',
                       'oracle.parquet\tdelete', ''):
            with self.assertRaises(owned.StageFError):
                self.e.prepare(target)
        self.assertEqual(self.a.calls, [])

    def test_read_profile_required(self):
        for profile in ('browse', '', None):
            self.a.profile_value['profile'] = profile
            with self.assertRaises(owned.StageFError):
                owned.Executor(self.a)

    def test_run_id_bound(self):
        for identity in ('../other', 'x\ny', '', None):
            with self.assertRaises(owned.StageFError):
                owned.owned_root(identity)
        self.assertNotEqual(owned.owned_root('unit-run'), owned.owned_root('other-run'))

    def test_never_adopts_existing_record(self):
        self.prepare()
        with self.assertRaises(owned.StageFError):
            self.prepare()
        self.assertEqual(self.a.calls, ['prepare'])

    def test_record_root_run_and_target_must_match(self):
        self.prepare()
        original = copy.deepcopy(self.a.record)
        for key, value in (('root', '/acceptance/alice'), ('runId', 'other'),
                           ('target', '../oracle.parquet'), ('schema', 'other')):
            self.a.record = copy.deepcopy(original)
            self.a.record[key] = value
            with self.assertRaises(owned.StageFError):
                self.e.witness()

    def test_prepare_failure_retains_intent(self):
        self.a.fail = 'prepare'
        with self.assertRaises(owned.StageFError):
            self.prepare()
        self.assertEqual(self.a.saved_phases, ['preparing', 'prepare_failed'])
        with self.assertRaises(owned.StageFError):
            self.e.restore()

    def test_baseline_drift_refuses_mutation(self):
        self.prepare()
        self.a.value['blocks'][0]['generationStamp'] += 1
        with self.assertRaises(owned.StageFError):
            self.e.mutate('append')
        self.assertNotIn('append', self.a.calls)

    def test_unknown_operation_never_reaches_adapter(self):
        self.prepare()
        with self.assertRaises(owned.StageFError):
            self.e.mutate('rm')
        self.assertEqual(self.a.calls, ['prepare'])

    def test_every_operation_changes_whole_witness(self):
        for operation in owned.MUTATIONS:
            with self.subTest(operation=operation):
                a = Memory()
                e = owned.Executor(a)
                e.prepare('oracle.parquet')
                result = e.mutate(operation)
                self.assertTrue(result['completed'])
                self.assertTrue(result['witnessChanges'])
                self.assertFalse(result['nativeAccepted'])
                self.assertEqual(a.saved_phases[-2:], ['mutating', 'restore_required'])
                with self.assertRaises(owned.StageFError):
                    e.mutate(operation)
                restored = e.restore()
                self.assertTrue(restored['restored'])
                self.assertEqual(restored['after']['sha256'], owned.ORACLE_SHA)
                self.assertEqual(restored['remainingDifferences'], {})

    def test_aba_and_regrow_same_bytes_still_change_witness(self):
        for operation, key in (('recreate-aba', 'fileId'), ('truncate-regrow', 'blocks')):
            a = Memory()
            e = owned.Executor(a)
            e.prepare('oracle.parquet')
            result = e.mutate(operation)
            self.assertEqual(result['before']['sha256'], result['after']['sha256'])
            self.assertEqual(result['before']['length'], result['after']['length'])
            self.assertIn(key, result['witnessChanges'])

    def test_partial_mutation_requires_restore(self):
        self.prepare()
        self.a.fail = 'concat'
        report = self.e.mutate('concat')
        self.assertFalse(report['completed'])
        self.assertGreater(report['after']['length'], report['before']['length'])
        self.assertEqual(self.a.record['phase'], 'restore_required')
        self.assertTrue(self.e.restore()['restored'])

    def test_restore_failure_not_reported_as_success(self):
        self.prepare()
        self.e.mutate('append')
        self.a.fail = 'restore'
        report = self.e.restore()
        self.assertFalse(report['restored'])
        self.assertEqual(report['status'], 'restore_failed')
        with self.assertRaises(owned.StageFError):
            self.e.next_case()

    def test_restore_hash_or_metadata_mismatch_not_success(self):
        self.prepare()
        self.e.mutate('overwrite')
        actual_call = self.a.call
        def wrong(*args):
            v = actual_call(*args)
            if args[0] == 'restore':
                v['sha256'] = 'f' * 64
            return v
        self.a.call = wrong
        report = self.e.restore()
        self.assertFalse(report['restored'])
        self.assertIn('sha256', report['remainingDifferences'])

    def test_recreate_identity_difference_reported_and_next_case_explicit(self):
        self.prepare()
        self.e.mutate('recreate-aba')
        report = self.e.restore()
        self.assertTrue(report['restored'])
        self.assertIn('fileId', report['identityDifferences'])
        with self.assertRaises(owned.StageFError):
            self.e.mutate('append')
        self.e.next_case()
        self.assertEqual(self.e.mutate('append')['before']['fileId'], 42)

    def test_extensionless_target_only_fixed_name(self):
        report = self.e.prepare('oracle-copy')
        self.assertTrue(report['baseline']['path'].endswith('/oracle-copy'))


class ReportTests(unittest.TestCase):
    def bound(self):
        return dict(sourceCommit='1' * 40, buildId='2' * 16, workerSha256='3' * 64,
                    cohortSha256='4' * 64, feature=tool.FEATURE)

    def test_plan_is_finite_and_pending(self):
        result = tool.case_plan(self.bound())
        self.assertEqual(len(result['cases']), 15)
        self.assertEqual(len(set(x['caseId'] for x in result['cases'])), 15)
        self.assertTrue(all(x['status'] == 'pending' for x in result['cases']))
        self.assertFalse(result['hookContract']['implemented'])
        self.assertFalse(result['nativeAccepted'])

    def probe(self):
        return dict(schema='hd16-reader-probe-v1', binding=self.bound(), role='hdfs-reader',
                    seatbeltApplied=True, defaultBuild=False,
                    outsideReaderStockDnReachable=True,
                    outsideReaderCanaryReadable=True, outsideReaderDnsSocketAllowed=True,
                    results={k: dict(outcome=v, osResult='connected' if v == 'allowed' else 'EPERM',
                        target=dict(namenode='127.0.0.1:18020', gssDataNode='127.0.0.1:19868',
                            kdc='127.0.0.1:18088', stockDataNode='127.0.0.1:19866',
                            canary='/tmp/owned-canary', dns='127.0.0.1:53')[k])
                        for k, v in dict(namenode='allowed', gssDataNode='allowed', kdc='denied',
                            dns='denied', canary='denied', stockDataNode='denied').items()})

    def test_probe_checker_consistency_cannot_claim_acceptance(self):
        result = tool.validate_probe(self.probe(), self.bound())
        self.assertTrue(result['recordConsistent'])
        self.assertFalse(result['nativeAccepted'])

    def test_probe_requires_actual_role_binding_and_reachable_stock_dn(self):
        for key, value in (('role', 'ordinary-worker'), ('defaultBuild', True),
                           ('seatbeltApplied', False), ('outsideReaderStockDnReachable', False)):
            record = self.probe()
            record[key] = value
            with self.assertRaises(owned.StageFError):
                tool.validate_probe(record, self.bound())
        record = self.probe()
        record['binding']['sourceCommit'] = '5' * 40
        with self.assertRaises(owned.StageFError):
            tool.validate_probe(record, self.bound())

    def test_probe_all_six_actual_outcomes_required(self):
        for key in self.probe()['results']:
            record = self.probe()
            del record['results'][key]
            with self.assertRaises(owned.StageFError):
                tool.validate_probe(record, self.bound())

    def test_unreachable_port_is_not_seatbelt_denial(self):
        record = self.probe()
        record['results']['stockDataNode']['osResult'] = 'ECONNREFUSED'
        with self.assertRaises(owned.StageFError):
            tool.validate_probe(record, self.bound())

    def test_witness_parser_rejects_open_corrupt_and_discontinuous_vectors(self):
        raw = ('file\t/owned\t41\t10\t100\t50\talice\tsupergroup\t0644\t1\t65536'
               '\tfalse\ttrue\t10\t' + 'a' * 64 + '\nblock\tBP\t1\t2\t0\t10\tfalse')
        self.assertEqual(owned.parse_witness(raw)['blocks'][0]['generationStamp'], 2)
        for modified in (raw.replace('\tfalse\ttrue\t', '\ttrue\ttrue\t'),
                         raw.replace('\t0\t10\tfalse', '\t1\t10\tfalse'),
                         raw[:-5] + 'true'):
            with self.assertRaises(owned.StageFError):
                owned.parse_witness(modified)

    def test_dn_bytes_retains_origin_and_port(self):
        f = load('fixture_parser_test', HERE / 'container/fixture.py')
        raw = ('src: /127.0.0.1:19866, dest: /127.0.0.1:3000, bytes: 40, op: HDFS_READ\n'
               'src: /127.0.0.1:19868, dest: /192.168.65.1:3001, bytes: 12, op: HDFS_READ\n'
               'src: /127.0.0.1:19868, dest: /192.168.65.1:3002, bytes: 8, op: HDFS_READ')
        result = owned.dn_bytes(raw, f)
        self.assertEqual(sum(x['bytes'] for x in result), 60)
        external = next(x for x in result if x['origin'] == 'external')
        self.assertEqual((external['bytes'], external['maximumCallBytes'], external['calls']),
                         (20, 12, 2))


class HostSafetyTests(unittest.TestCase):
    def test_cp_failure_uses_verified_argv_stdin_stream(self):
        docker = unittest.mock.Mock(cli='/mock/docker')
        docker.run.return_value = subprocess.CompletedProcess([], 1, b'', b'not found')
        source, target = tool.PACKET[0]
        digest = tool.host.sha256(HERE / source)
        with patch.object(subprocess, 'run', return_value=subprocess.CompletedProcess([], 0)) as run:
            tool.install_file(docker, '/tmp/prisena-hd16-' + 'a' * 24, source, target, digest)
        args, kwargs = run.call_args
        self.assertEqual(args[0][:3], ['/mock/docker', 'exec', '-i'])
        self.assertEqual(kwargs['input'], (HERE / source).read_bytes())
        self.assertNotIn('shell', kwargs)
        self.assertEqual(docker.run.call_args.args[0][-1], 'verify')

    def test_stream_failure_stops_install_without_record(self):
        docker = unittest.mock.Mock(cli='/mock/docker')
        docker.run.return_value = subprocess.CompletedProcess([], 1)
        source, target = tool.PACKET[0]
        files, digest = tool.packet_identity()
        args = argparse.Namespace(command='install')
        with tempfile.TemporaryDirectory(prefix='hd16-unit-') as directory, \
             patch.object(tool, 'connected', return_value=(Path(directory), docker,
                          owned.owned_root('unit-run'), files, digest)), \
             patch.object(subprocess, 'run', return_value=subprocess.CompletedProcess([], 1)), \
             patch.object(tool.host, 'save_json') as save:
            with self.assertRaises(tool.host.HostError):
                tool.execute(args)
            save.assert_not_called()
        self.assertEqual(docker.run.call_count, 2)

    def test_packet_sha_and_target_refuse_before_docker(self):
        docker = unittest.mock.Mock()
        source, target = tool.PACKET[0]
        for packet, name, digest in (
                ('/tmp/prisena-hd16-' + 'a' * 24, target, '0' * 64),
                ('/tmp/prisena-hd16-' + 'a' * 24, '../escape', '0' * 64),
                ('/tmp/other', target, '0' * 64)):
            with self.assertRaises(owned.StageFError):
                tool.install_file(docker, packet, source, name, digest)
        docker.run.assert_not_called()

    def test_host_owner_marker_mode_profile_and_live_run(self):
        # The only test-created files live in this test-owned temporary directory.
        with tempfile.TemporaryDirectory(prefix='hd16-unit-') as directory:
            state = Path(directory)
            os.chmod(state, 0o700)
            args = argparse.Namespace(state_dir=directory, docker='/mock/docker')
            with self.assertRaises(tool.host.HostError):
                tool.host.owned_state(state)
            (state / tool.host.STATE_MARKER).write_text('unit')
            self.assertEqual(tool.host.owned_state(state), state)
            os.chmod(state, 0o755)
            with self.assertRaises(tool.host.HostError):
                tool.host.owned_state(state)
            os.chmod(state, 0o700)
            fixture = dict(profile='browse', runId='unit-run')
            (state / 'fixture.json').write_text(json.dumps(fixture))
            with patch.object(subprocess, 'run', side_effect=AssertionError('no processes')):
                with self.assertRaises(owned.StageFError):
                    tool.connected(args)
                fixture['profile'] = 'read'
                (state / 'fixture.json').write_text(json.dumps(fixture))
                class FakeDocker:
                    run_id = 'other-run'
                    def inspect(self):
                        return {'Config': {'Labels': {tool.host.LABEL + '.run': self.run_id}}}
                    def output(self, arguments):
                        return json.dumps(fixture)
                docker = FakeDocker()
                with patch.object(tool.host, 'docker_cli', return_value='/mock/docker'), \
                     patch.object(tool.host, 'Docker', return_value=docker):
                    with self.assertRaises(owned.StageFError):
                        tool.connected(args)
                    docker.run_id = 'unit-run'
                    self.assertEqual(tool.connected(args)[2], owned.owned_root('unit-run'))


if __name__ == '__main__':
    unittest.main()

