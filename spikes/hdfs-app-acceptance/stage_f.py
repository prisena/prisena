#!/usr/bin/env python3
"""Explicit HD16 tool installation/mutations, pending case plans, probe record checking."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import sys
import subprocess
import time

HERE = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


owned = module('hd16_owned', HERE / 'container/stage_f.py')
host = module('hd8_host', HERE / 'acceptance.py')
PACKET = (('container/stage_f.py', 'stage_f.py'),
          ('container/java/AcceptanceStageF.java', 'AcceptanceStageF.java'))
FEATURE = 'hdfs-reader-test-barriers'


def packet_identity():
    files = {name: host.sha256(HERE / name) for name, _ in PACKET}
    digest = hashlib.sha256(json.dumps(files, sort_keys=True).encode()).hexdigest()
    return files, digest


# Fixed argv-only receiver; never evaluate caller text as shell or Python source.
MAX_PACKET_FILE_BYTES = 256 * 1024
PACKET_RECEIVER = r"""
import hashlib, os, pathlib, re, stat, sys, tempfile
parent, name, digest, mode = sys.argv[1:]
assert re.fullmatch(r'/tmp/prisena-hd16-[0-9a-f]{24}', parent)
assert name in ('stage_f.py', 'AcceptanceStageF.java')
assert re.fullmatch(r'[0-9a-f]{64}', digest)
assert mode in ('prepare', 'verify', 'stream')
p = pathlib.Path(parent)
if mode == 'prepare':
    p.mkdir(mode=0o700, exist_ok=True)
i = p.lstat()
assert stat.S_ISDIR(i.st_mode) and i.st_uid == os.getuid()
target = p / name
if target.exists() or target.is_symlink():
    i = target.lstat()
    assert stat.S_ISREG(i.st_mode) and i.st_uid == os.getuid()
if mode == 'stream':
    data = sys.stdin.buffer.read(262145)
    assert len(data) <= 262144 and hashlib.sha256(data).hexdigest() == digest
    fd, temporary = tempfile.mkstemp(prefix='.hd16-source-', dir=p)
    try:
        with os.fdopen(fd, 'wb') as output:
            output.write(data)
        os.replace(temporary, target)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)
if mode != 'prepare':
    with target.open('rb') as source:
        data = source.read(262145)
    assert len(data) <= 262144 and hashlib.sha256(data).hexdigest() == digest
"""


def install_file(docker, packet, source, target, expected):
    owned.require((source, target) in PACKET
                  and re.fullmatch(r'/tmp/prisena-hd16-[0-9a-f]{24}', packet),
                  'packet-target')
    data = (HERE / source).read_bytes()
    owned.require(len(data) <= MAX_PACKET_FILE_BYTES
                  and hashlib.sha256(data).hexdigest() == expected, 'packet-source-sha256')
    command = ['exec', host.NAME, '/usr/bin/python3', '-I', '-B', '-c',
               PACKET_RECEIVER, packet, target, expected]
    docker.run([*command, 'prepare'])
    copied = docker.run(['cp', str(HERE / source), host.NAME + ':' + packet + '/' + target],
                        check_exit=False)
    if copied.returncode != 0:
        # Docker cp can report not-found for an existing tmpfs destination.
        # Stream only these already bounded, SHA-verified non-secret sources.
        streamed = subprocess.run([docker.cli, 'exec', '-i', *command[1:], 'stream'],
                                  input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  timeout=60)
        if streamed.returncode != 0:
            raise host.HostError('stage-f verified source stream failed')
    docker.run([*command, 'verify'])


def binding(value):
    owned.require(isinstance(value, dict) and set(value) == {
        'sourceCommit', 'buildId', 'workerSha256', 'cohortSha256', 'feature'}, 'binding-fields')
    for key in ('sourceCommit', 'buildId', 'workerSha256', 'cohortSha256'):
        size = {'sourceCommit': 40, 'buildId': 16}.get(key, 64)
        owned.require(isinstance(value[key], str)
                      and re.fullmatch('[0-9a-f]{' + str(size) + '}', value[key]), 'binding-' + key)
    owned.require(value['feature'] == FEATURE, 'test-feature-binding')
    return value


def case_plan(bound):
    binding(bound)
    return dict(schema='hd16-case-plan-v1', binding=bound, status='pending_runtime_barriers',
        nativeAccepted=False, sourceProfile='closed_until_separately_qualified',
        hookContract=dict(implemented=False, feature=FEATURE, defaultBuild=False,
            hooks=list(owned.BARRIERS), maxWaitSeconds=60,
            requiredIdentity=['caseId', 'operationId', 'sourceWitnessDigest',
                              'sourceCommit', 'buildId', 'workerSha256', 'cohortSha256',
                              'feature', 'hook', 'rangeOrdinal'],
            ordering=['reached hook after relevant work is joined',
                      'coordinator performs exactly one owned mutation and saves report',
                      'coordinator releases same identity once within 60 seconds',
                      'Reader independently fences full witness and refuses drift',
                      'record Host terminal result, no partial Session/result publication',
                      'restore baseline, record unavoidable fileId/block-vector differences'],
            transport='UNSELECTED: no new app FD/lane/task/filesystem poll is authorized'),
        cases=[dict(caseId='B-HD39-' + op + '-' + hook, mutation=op, hook=hook,
                    status='pending', expected='source_drift_no_publication')
               for op in owned.MUTATIONS for hook in owned.BARRIERS],
        pairedEvidence=['owned before/after full witness and SHA-256',
            'observe mark/diff audit/RPC/KDC/atime/DN origin-qualified counts',
            'DN clienttrace bytes by origin and port; internal fixture hashing is separate',
            'actual Reader 25 counters and actual Host completion/reap evidence',
            'source/build/feature/cohort binding and actual native UI result'],
        isolation=dict(caseId='B-HD33', status='pending_actual_reader_seatbelt_probe',
            allowed=['namenode', 'gssDataNode'], denied=['kdc', 'dns', 'canary', 'stockDataNode'],
            prerequisite='stock DataNode independently reachable outside Reader Seatbelt'),
        performance=dict(caseId='B-HD44', status='pending_actual_native_measurements',
            required=['same source/artifact cohort', 'actual Reader counters',
                      'original account live/IPC retirement', 'timing and owner feedback']),
        protocolNegatives=dict(caseId='T-N5', status='pending_separate_protocol_evidence',
            required='ERROR_ACCESS_TOKEN refuses without token replacement/retry; no abnormal SASL experiment'),
        exclusions=['real_sleep_wake_skipped_by_owner', 'vault_lock_declined_by_owner',
                    'no abnormal Kerberos/SASL experiment revival'])


def validate_probe(record, expected):
    binding(expected)
    owned.require(isinstance(record, dict) and record.get('schema') == 'hd16-reader-probe-v1',
                  'probe-schema')
    owned.require(record.get('binding') == expected, 'probe-binding-mismatch')
    owned.require(record.get('role') == 'hdfs-reader' and record.get('seatbeltApplied') is True
                  and record.get('defaultBuild') is False, 'actual-test-reader-role-required')
    owned.require(record.get('outsideReaderStockDnReachable') is True, 'stock-dn-prerequisite')
    owned.require(record.get('outsideReaderCanaryReadable') is True
                  and record.get('outsideReaderDnsSocketAllowed') is True,
                  'canary-dns-prerequisites')
    results = record.get('results', {})
    wanted = dict(namenode='allowed', gssDataNode='allowed', kdc='denied', dns='denied',
                  canary='denied', stockDataNode='denied')
    owned.require(set(results) == set(wanted), 'probe-result-set')
    for name, outcome in wanted.items():
        item = results[name]
        owned.require(isinstance(item, dict) and item.get('outcome') == outcome
                      and item.get('osResult') in (('connected',) if outcome == 'allowed'
                                                   else ('EACCES', 'EPERM'))
                      and isinstance(item.get('target'), str) and bool(item['target']),
                      'probe-result-' + name)
    endpoints = dict(namenode='127.0.0.1:18020', gssDataNode='127.0.0.1:19868',
                     kdc='127.0.0.1:18088', stockDataNode='127.0.0.1:19866')
    owned.require(all(results[k]['target'] == v for k, v in endpoints.items()), 'probe-endpoints')
    owned.require(results['canary']['target'].startswith('/')
                  and results['dns']['target'].endswith(':53'), 'probe-canary-dns-targets')
    # A schema checker cannot establish authenticity or native acceptance.
    return dict(schema='hd16-probe-validation-v1', recordConsistent=True,
                nativeAccepted=False, requiresCoordinatorReview=True, binding=expected)


def connected(args):
    state = host.owned_state(host.state_dir(args))
    fixture = json.loads((state / 'fixture.json').read_text())
    owned.require(fixture.get('profile') == 'read', 'stage-f-requires-read-profile')
    root = owned.owned_root(fixture.get('runId'))
    docker = host.Docker(host.docker_cli(args.docker))
    live = docker.inspect()
    owned.require(live is not None and live['Config']['Labels'].get(host.LABEL + '.run')
                  == fixture['runId'], 'live-fixture-run-mismatch')
    actual = json.loads(docker.output(['exec', host.NAME, 'cat', '/input/profile.json']))
    owned.require(actual.get('runId') == fixture['runId'] and actual.get('profile') == 'read',
                  'container-profile-mismatch')
    files, digest = packet_identity()
    return state, docker, root, files, digest


def execute(args):
    state, docker, root, files, digest = connected(args)
    packet = '/tmp/prisena-hd16-' + digest[:24]
    installed = state / 'hd16-install.json'
    if args.command == 'install':
        for source, target in PACKET:
            install_file(docker, packet, source, target, files[source])
        rest = ['install']
    else:
        record = json.loads(installed.read_text())
        owned.require(record.get('packetSha256') == digest and record.get('root') == root,
                      'install-current-packet-first')
        rest = [args.command]
        if args.command == 'prepare':
            rest.append(args.target)
        elif args.command == 'activity':
            rest.extend((args.first, args.second))
    result = docker.run(['exec', host.NAME, '/usr/bin/python3', '-I', '-B',
                         packet + '/stage_f.py', *rest], timeout=240, check_exit=False)
    lines = result.stdout.decode('utf-8', 'replace').strip().splitlines()
    owned.require(lines, 'no-stage-f-report')
    report = json.loads(lines[-1])
    report.update(packetSha256=digest, packetFiles=files)
    # Preserve failed/partial reports as well as successes.
    host.save_json(state / 'observations' /
                   ('hd16-' + args.command + '-' + str(time.time_ns()) + '.json'), report)
    if args.command == 'install' and result.returncode == 0:
        host.save_json(installed, dict(root=root, packetSha256=digest, files=files))
    print(json.dumps(report, indent=1, sort_keys=True))
    return result.returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--docker')
    parser.add_argument('--state-dir')
    sub = parser.add_subparsers(dest='command', required=True)
    for command in ('install', 'witness', 'state', 'restore', 'next-case', *owned.MUTATIONS):
        sub.add_parser(command)
    prepare = sub.add_parser('prepare')
    prepare.add_argument('target', choices=owned.TARGETS)
    activity = sub.add_parser('activity')
    activity.add_argument('first')
    activity.add_argument('second')
    plan = sub.add_parser('plan')
    plan.add_argument('--binding', required=True, type=Path)
    probe = sub.add_parser('validate-probe')
    probe.add_argument('--binding', required=True, type=Path)
    probe.add_argument('record', type=Path)
    args = parser.parse_args()
    try:
        if args.command in ('plan', 'validate-probe'):
            bound = json.loads(args.binding.read_text())
            report = case_plan(bound) if args.command == 'plan' else validate_probe(
                json.loads(args.record.read_text()), bound)
            print(json.dumps(report, indent=1, sort_keys=True))
            return 0
        return execute(args)
    except (host.HostError, owned.StageFError, OSError, ValueError, KeyError) as error:
        print(json.dumps(dict(status='failed', error=str(error), nativeAccepted=False)))
        return 2


if __name__ == '__main__':
    raise SystemExit(main())

