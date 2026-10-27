#!/usr/bin/env python3
"""Excluded finite normal host for the separate ordinary TCP reuse fixture.

Source bindings and fixed repository layout gate all Docker/credential work.
No application HDFS or full authentication acceptance is granted.
"""
import sys
if sys.flags.isolated != 1 or not sys.dont_write_bytecode:
    raise SystemExit('reuse host requires python3 -I -B')

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import types
import uuid

COHORT_SHA256 = '61a0d88e86ab44c59d3be358af54cb58b03570905e6f5dc07ebee35cecfc5cfa'
DRIVER_SHA256 = 'ce26bef4eb17960d063755c445c6aa1adc2633104636e1e20d4ace1c3c642000'
IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
RELATIVE_ROOT = 'spikes/hdfs-dn-coexistence/integration/dual-listener/tcp-reuse'
H_HOST_SHA256 = 'f10b37da19e367733995f379b744c5592345f147fa2e89f491b6a41f5316c85e'
H_DRIVER_SHA256 = '69613bd499347b37d6140c10625ab41f420aa7e2b5d9668b888092108d4b805f'
H_COHORT_SHA256 = 'bf7316112f5d1476f13b1ba150095f07a27865b21e302f976e6076b7ea08eb13'
H_MANIFEST_SHA256 = 'b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c'
LABEL = 'org.prisena.ordinary.tcp.reuse.owner'
OWN_FILES = ('fixture.py', 'run_fixture.py', 'cohort.json')
MAX_INPUT = 8388608
MAX_MANIFEST = 131072
MAX_FILE = 2097152
MAX_OUTPUT = 4194304


def check(value, code):
    if not value:
        raise RuntimeError(code)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sha_value(value):
    return isinstance(value, str) and len(value) == 64 and all(c in '0123456789abcdef' for c in value)


def relative(name):
    check(isinstance(name, str), 'input alias must be text')
    path = Path(name)
    check(name and name != '.' and not path.is_absolute() and path.as_posix() == name
          and all(v not in ('.', '..') for v in path.parts), 'noncanonical explicit input name')
    return path


def read_input(path, maximum=MAX_FILE):
    check(all(not p.is_symlink() for p in path.parents), 'input parent symlink refused')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink() and before.st_size <= maximum,
          'bounded regular input required')
    with path.open('rb') as stream:
        data = stream.read(maximum + 1)
    after = path.lstat()
    identity = lambda v: (v.st_dev, v.st_ino, v.st_mode, v.st_size, v.st_mtime_ns, v.st_ctime_ns)
    check(identity(before) == identity(after) and len(data) == before.st_size, 'input changed during read')
    return data, {'sha256': digest(data), 'bytes': len(data), 'mode': oct(stat.S_IMODE(before.st_mode))}


def unique(pairs):
    result = {}
    for name, value in pairs:
        check(name not in result, 'duplicate JSON field')
        result[name] = value
    return result


def decoded(data):
    return json.loads(data, object_pairs_hook=unique)


def definitions(source, filename, name):
    check(name != '__main__', 'definition module cannot invoke main')
    module = types.ModuleType(name)
    module.__file__ = str(filename)
    exec(compile(source, str(filename), 'exec', dont_inherit=True), module.__dict__)
    return module


def admit_source():
    # Missing source bindings refuse before path derivation, directories, Docker and credentials.
    check(sha_value(COHORT_SHA256) and sha_value(DRIVER_SHA256), 'UNBOUND reuse host draft')
    root = Path(__file__).resolve().parent
    check(len(root.parents) > 4, 'fixed repository fixture layout required')
    repository = root.parents[4]
    check(root == repository / RELATIVE_ROOT and root.is_dir(), 'fixed repository fixture layout required')
    data, fact = read_input(root / 'cohort.json', 262144)
    check(fact['mode'] == '0o644' and digest(data) == COHORT_SHA256, 'reviewed reuse cohort differs')
    cohort = decoded(data)
    check(cohort['schema'] == 'prisena-ordinary-tcp-reuse-cohort-v1'
          and cohort['status'] == 'bound-for-independent-review', 'UNBOUND reuse cohort')
    check(cohort['image'] == IMAGE and (cohort['os'], cohort['architecture']) == ('linux', 'arm64'),
          'exact cached image/platform required')
    check(cohort['compilerHome'] == {'path': '/state/fixture/compiler-home', 'mode': '0o700',
                                    'fresh': True, 'secret': False}, 'pre-secret source-only compiler HOME required')
    check(isinstance(cohort['repositoryInputs'], dict) and 0 < len(cohort['repositoryInputs']) <= 400,
          'bound finite extra source table required')
    for alias, item in cohort['repositoryInputs'].items():
        relative(alias)
        fields(item, ('repositoryPath', 'sha256', 'bytes', 'mode'))
        relative(item['repositoryPath'])
        check(sha_value(item['sha256']) and item['mode'] in ('0o644', '0o755'), 'bound extra source identity required')
        integer(item['bytes'], 0, MAX_FILE)
    check(isinstance(cohort['expectedExtraClasses'], list) and 2 <= len(cohort['expectedExtraClasses']) <= 16
          and len(set(cohort['expectedExtraClasses'])) == len(cohort['expectedExtraClasses'])
          and all(isinstance(n, str) and re.fullmatch(r'prisena/fixture/[A-Za-z0-9_$]+\.class', n)
                  for n in cohort['expectedExtraClasses']), 'bound complete extra class-name set required')
    check(isinstance(cohort['extraRuntimeClasses'], dict) and 0 < len(cohort['extraRuntimeClasses']) <= 4,
          'bound actual class-origin table required')
    for role, classes in cohort['extraRuntimeClasses'].items():
        check(isinstance(role, str) and re.fullmatch(r'[a-z][a-z0-9-]{0,31}', role) is not None,
              'fixed role class-origin key required')
        check(isinstance(classes, dict) and 0 < len(classes) <= 64, 'finite role class-origin table required')
        for name, source in classes.items():
            identifier(name, 255)
            check(isinstance(source, str) and len(source) <= 1024
                  and source.startswith(('file:/tmp/normal-code/', 'file:/opt/hadoop/share/hadoop/',
                                         'file:/input/', 'jrt:/')), 'explicit class-origin URI required')
    check(isinstance(cohort['loggingProperties'], dict) and sha_value(cohort['loggingProperties']['sha256']),
          'bound synchronous logging property bytes required')
    driver, _ = read_input(root / 'fixture.py')
    check(digest(driver) == DRIVER_SHA256, 'reviewed reuse driver differs')
    normal = root.parent / 'normal'
    originals = {}
    for name, expected in (('run_fixture.py', H_HOST_SHA256), ('fixture.py', H_DRIVER_SHA256),
                           ('cohort.json', H_COHORT_SHA256)):
        originals[name], original_fact = read_input(normal / name)
        check(original_fact['mode'] == '0o644' and digest(originals[name]) == expected,
              'immutable H source identity differs')
    original = definitions(originals['run_fixture.py'], normal / 'run_fixture.py', '_prisena_exact_h_host')
    h_cohort = decoded(originals['cohort.json'])
    check(cohort['resources'] == h_cohort['resources'], 'reuse must preserve H resource cohort')
    return root, repository, normal, cohort, h_cohort, original


def collect(root, repository, normal, cohort, h_cohort, h, modules, server):
    h_contents, h_facts = h.collect(normal, repository, modules, server, h_cohort)
    h_manifest = (json.dumps(h_facts, indent=2) + '\n').encode()
    check(len(h_facts) == 105 and sum(v['bytes'] for v in h_facts.values()) == 5060179
          and len(h_manifest) == 20547 and digest(h_manifest) == H_MANIFEST_SHA256,
          'H105 or exact original H manifest differs')
    paths = {name: root / name for name in OWN_FILES}
    expected = {}
    check(isinstance(cohort['repositoryInputs'], dict), 'explicit extra input table required')
    for name, item in cohort['repositoryInputs'].items():
        relative(name)
        check(name not in paths and name != 'input-manifest.json', 'extra input alias collision')
        paths[name] = repository / relative(item['repositoryPath'])
        expected[name] = {key: item[key] for key in ('sha256', 'bytes', 'mode')}
    contents, facts = {}, {}
    base_bytes = sum(item['bytes'] for item in h_facts.values())
    check(len(h_facts) + len(paths) + 2 <= 512, 'combined source file-count bound')
    remaining = MAX_INPUT - base_bytes - len(h_manifest) - MAX_MANIFEST
    for name, path in sorted(paths.items()):
        relative(name)
        check(remaining >= 0, 'combined source budget exhausted')
        contents[name], facts[name] = read_input(path, min(MAX_FILE, remaining))
        remaining -= len(contents[name])
        check(facts[name]['mode'] in ('0o644', '0o755'), 'preserved declared source mode required')
        if name in expected:
            check(facts[name] == expected[name], 'reviewed extra input differs')
    check(digest(contents['cohort.json']) == COHORT_SHA256 and digest(contents['fixture.py']) == DRIVER_SHA256,
          'frozen new source binding differs')
    manifest = (json.dumps(facts, indent=2) + '\n').encode()
    check(len(manifest) <= MAX_MANIFEST and len(h_manifest) <= MAX_MANIFEST
          and len(h_facts) + len(facts) + 2 <= 512
          and sum(v['bytes'] for v in h_facts.values()) + sum(v['bytes'] for v in facts.values())
              + len(h_manifest) + len(manifest) <= MAX_INPUT, 'combined two-snapshot input bound')
    return h_contents, h_facts, h_manifest, contents, facts, manifest


def snapshot_equal(directory, contents, manifest):
    check(not any(p.is_symlink() for p in directory.rglob('*')), 'snapshot symlink refused')
    actual = {str(p.relative_to(directory)) for p in directory.rglob('*') if p.is_file()}
    return (actual == set(contents) | {'input-manifest.json'}
            and all(read_input(directory / name)[0] == value for name, value in contents.items())
            and read_input(directory / 'input-manifest.json', MAX_MANIFEST)[0] == manifest)


def write_snapshot(directory, contents, facts, manifest):
    directory.mkdir(mode=0o700)
    for name, data in contents.items():
        path = directory / relative(name)
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        with path.open('xb') as stream:
            stream.write(data)
        path.chmod(int(facts[name]['mode'], 8))
    with (directory / 'input-manifest.json').open('xb') as stream:
        stream.write(manifest)
    (directory / 'input-manifest.json').chmod(0o644)
    check(snapshot_equal(directory, contents, manifest), 'new source snapshot differs')


def fields(value, required, optional=()):
    check(isinstance(value, dict) and set(required) <= set(value)
          and set(value) <= set(required) | set(optional), 'fixed result fields required')


def integer(value, minimum=0, maximum=2147483647):
    check(type(value) is int and minimum <= value <= maximum, 'bounded integer required')


def boolean(value):
    check(type(value) is bool, 'boolean required')


def identifier(value, maximum=128):
    check(isinstance(value, str) and len(value) <= maximum
          and re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$-]*', value) is not None, 'bounded public identifier required')


def bounded_tree(value, depth=0, budget=None):
    # Optional inherited metadata contains only measured public facts. Field-
    # specific validation below supplies authority; this is a resource ceiling.
    if budget is None:
        budget = [32768]
    budget[0] -= 1
    check(budget[0] >= 0 and depth <= 12, 'bounded structured metadata required')
    if isinstance(value, dict):
        check(len(value) <= 512, 'metadata map bound')
        for key, child in value.items():
            check(isinstance(key, str) and 0 < len(key) <= 1024
                  and all(ord(c) >= 32 and ord(c) != 127 for c in key), 'metadata key bound')
            bounded_tree(child, depth + 1, budget)
    elif isinstance(value, list):
        check(len(value) <= 512, 'metadata list bound')
        for child in value:
            bounded_tree(child, depth + 1, budget)
    elif isinstance(value, str):
        check(len(value.encode('utf-8')) <= 4096 and all(ord(c) >= 32 and ord(c) != 127 for c in value),
              'metadata text bound')
    else:
        check(value is None or type(value) is bool or type(value) is int and -(2 ** 63) <= value < 2 ** 63,
              'metadata primitive required')


def file_fact(value, maximum=1048576, mode=None):
    fields(value, ('sha256', 'bytes', 'mode'))
    check(sha_value(value['sha256']), 'file SHA required')
    integer(value['bytes'], 0, maximum)
    check(value['mode'] in ('0o600', '0o644', '0o755') and (mode is None or value['mode'] == mode), 'file mode differs')


def child_records(value):
    check(isinstance(value, list) and len(value) <= 64, 'owned child array bound')
    roles = set()
    for child in value:
        fields(child, ('role', 'started', 'actualWaitReturned', 'exitCode', 'timedOut', 'killSent',
                       'normalStopPipeSent', 'privateStdinBytes'),
               ('pid', 'processGroup', 'forcedTermination', 'normalStopPipeFailure', 'normalStopSignalSent',
                'observedMarkers', 'probeCommands', 'probePipeCloseUncertain'))
        identifier(child['role'], 64)
        check(child['role'] not in roles, 'duplicate child role')
        roles.add(child['role'])
        for name in ('started', 'actualWaitReturned', 'timedOut', 'killSent', 'normalStopPipeSent'):
            boolean(child[name])
        for name in ('forcedTermination', 'normalStopPipeFailure', 'normalStopSignalSent',
                     'probePipeCloseUncertain'):
            if name in child:
                boolean(child[name])
        if child['exitCode'] is not None:
            integer(child['exitCode'], -(2 ** 31))
        integer(child['privateStdinBytes'], 0, 256)
        for name in ('pid', 'processGroup'):
            if name in child:
                integer(child[name], 1)
        if child['started']:
            check('pid' in child and 'processGroup' in child and child['pid'] == child['processGroup'],
                  'every started child requires actual private process/session ownership')
        if 'observedMarkers' in child:
            allowed = {'PRISENA_NORMAL_NN_CREATE_RETURNED', 'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED',
                       'PRISENA_NORMAL_DN_CREATE_RETURNED', 'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED',
                       'FIRST_READ_RETURNED', 'SECOND_READ_RETURNED'}
            check(isinstance(child['observedMarkers'], list) and len(child['observedMarkers']) <= 4
                  and all(x in allowed for x in child['observedMarkers']), 'fixed child markers required')
        if 'probeCommands' in child:
            check(isinstance(child['probeCommands'], list) and len(child['probeCommands']) <= 2,
                  'bounded nominal probe commands required')
            for index, command in enumerate(child['probeCommands']):
                fields(command, ('command', 'attempted', 'writeReturned', 'stdinCloseAttempted', 'stdinCloseReturned'))
                check(command['command'] == ('CONTINUE', 'FINISH')[index], 'exact non-retried probe command order required')
                for key in ('attempted', 'writeReturned', 'stdinCloseAttempted', 'stdinCloseReturned'):
                    boolean(command[key])
                check(not command['writeReturned'] or command['attempted'], 'unknown command cannot claim write return')
                check(not command['stdinCloseReturned'] or command['stdinCloseAttempted'], 'unknown pipe close cannot claim return')
    return {child['role']: child for child in value}


READER_TRUE = ('localOracleValidated', 'loginReturned', 'closedFileObserved', 'sixBlockShapeObserved',
    'inputOpenReturned', 'firstReadReturned', 'firstOracleMatched', 'firstBarrierReported', 'continueReceived',
    'secondReadReturned', 'secondOracleMatched', 'secondBarrierReported', 'finishAndEofReceived',
    'inputCloseAttempted', 'inputCloseReturned', 'filesystemCloseAttempted', 'filesystemCloseReturned',
    'logoutAttempted', 'logoutReturned')
READER_FALSE = ('inputCloseUncertain', 'filesystemCloseUncertain', 'logoutUncertain', 'hierarchyCloseSkipped',
    'uncertainOwnerRetained', 'loginCreationUncertain', 'filesystemCreationUncertain', 'inputCreationUncertain',
    'ordinaryTcpReuseQualified', 'actualNn20Qualified', 'applicationAcceptance')
READER_STAGES = {'arguments', 'explicit-keytab-login', 'filesystem-create', 'closed-file-witness', 'input-open',
    'first-positioned-read', 'first-barrier', 'second-positioned-read', 'second-barrier', 'input-close',
    'filesystem-close', 'logout', 'public-reads-and-close-complete'}


def reader_result(value):
    fields(value, ('schema', 'passed', *READER_TRUE, *READER_FALSE, 'firstLogicalReadBytes', 'secondLogicalReadBytes',
                   'initialPosition', 'positionAfterFirst', 'positionAfterSecond', 'firstBlockName',
                   'stage', 'failureStage', 'failureClass'))
    check(len(value) == 41 and value['schema'] == 'prisena-ordinary-first-block-reread-v1', 'reader schema differs')
    for name in ('passed', *READER_TRUE, *READER_FALSE):
        boolean(value[name])
    for name in ('firstLogicalReadBytes', 'secondLogicalReadBytes'):
        check(type(value[name]) is int and value[name] in (0, 65536), 'logical read count differs')
    for name in ('initialPosition', 'positionAfterFirst', 'positionAfterSecond'):
        integer(value[name], -1, 346300)
    check(isinstance(value['firstBlockName'], str) and (value['firstBlockName'] == ''
          or re.fullmatch(r'blk_-?(?:0|[1-9][0-9]{0,18})', value['firstBlockName']) is not None), 'public block name differs')
    if value['firstBlockName']:
        number = int(value['firstBlockName'].removeprefix('blk_'))
        check(-(2 ** 63) <= number < 2 ** 63 and value['firstBlockName'] == 'blk_' + str(number),
              'canonical public block name required')
    check(value['stage'] in READER_STAGES and value['failureStage'] in READER_STAGES | {''}, 'reader stage differs')
    check(isinstance(value['failureClass'], str) and len(value['failureClass']) <= 128, 'reader failure class bound')
    if value['failureClass']:
        identifier(value['failureClass'])
    check(all(value[name] is False for name in ('ordinaryTcpReuseQualified', 'actualNn20Qualified', 'applicationAcceptance')),
          'reader cannot qualify transport or application')
    if value['passed']:
        check(all(value[name] for name in READER_TRUE) and all(not value[name] for name in READER_FALSE)
              and value['firstLogicalReadBytes'] == value['secondLogicalReadBytes'] == 65536
              and value['initialPosition'] == value['positionAfterFirst'] == value['positionAfterSecond'] == 0
              and value['firstBlockName'] and value['failureClass'] == value['failureStage'] == ''
              and value['stage'] == 'public-reads-and-close-complete', 'reader public success is incoherent')


TRACE_FIELDS = ('schema', 'valid', 'targetOrdinal', 'threadId', 'plainThread', 'sameFirstThread',
    'serverHost', 'serverPort', 'clientHost', 'clientPort', 'blockSenderTransferBytes', 'offset',
    'clientId', 'serverId', 'blockIdentifier', 'durationNs', 'tcpReuseQualified')


def trace_row(value, ordinal):
    fields(value, TRACE_FIELDS)
    integer(value['targetOrdinal'], 1, 2)
    check(value['schema'] == 'prisena-ordinary-tcp-read-trace-v1' and value['targetOrdinal'] == ordinal,
          'exact ordinary trace schema/ordinal required')
    for name in ('valid', 'plainThread', 'sameFirstThread', 'tcpReuseQualified'):
        boolean(value[name])
    integer(value['threadId'], 1, 2 ** 63 - 1)
    integer(value['clientPort'], 1, 65535)
    integer(value['blockSenderTransferBytes'], 0, 131072)
    integer(value['offset'], 0, 65536)
    integer(value['durationNs'], 0, 2 ** 63 - 1)
    check(value['valid'] and value['plainThread'] and not value['tcpReuseQualified']
          and value['serverHost'] == value['clientHost'] == '127.0.0.1' and value['serverPort'] == 19966,
          'ordinary fixed transport/weak identity facts required')
    check(isinstance(value['clientId'], str) and re.fullmatch(
          r'DFSClient_prisena_tcp_reuse_v1_-?(?:0|[1-9][0-9]{0,9})_[1-9][0-9]{0,18}', value['clientId']) is not None,
          'dedicated client selector required')
    parts = value['clientId'].removeprefix('DFSClient_prisena_tcp_reuse_v1_').rsplit('_', 1)
    check(-(2 ** 31) <= int(parts[0]) < 2 ** 31 and 0 < int(parts[1]) < 2 ** 63, 'client selector numeric bounds')
    check(isinstance(value['serverId'], str) and re.fullmatch(r'[A-Za-z0-9_-]{1,64}', value['serverId']) is not None,
          'server diagnostic identifier bound')
    check(isinstance(value['blockIdentifier'], str)
          and re.fullmatch(r'[A-Za-z0-9_.:-]{1,256}', value['blockIdentifier']) is not None, 'bounded block identifier required')


def socket_fact(value):
    fields(value, ('local', 'remote', 'state', 'inode', 'pid', 'fdCount', 'tcpTable'))
    for name in ('local', 'remote'):
        check(isinstance(value[name], str) and re.fullmatch(r'0100007F:[0-9A-F]{4}', value[name]) is not None,
              'fixed loopback IPv4 socket tuple required')
    check(value['state'] == '01' and isinstance(value['inode'], str)
          and re.fullmatch(r'[1-9][0-9]{0,19}', value['inode']) is not None, 'actual established socket inode required')
    integer(value['pid'], 1)
    integer(value['fdCount'], 1, 1024)
    fields(value['tcpTable'], ('bytes', 'sha256', 'rowCount'))
    integer(value['tcpTable']['bytes'], 0, 65536)
    integer(value['tcpTable']['rowCount'], 0, 512)
    check(sha_value(value['tcpTable']['sha256']), 'bounded table SHA required')


def observation(value, count):
    fields(value, ('rows', 'trace', 'sockets'))
    check(isinstance(value['rows'], list) and len(value['rows']) == count, 'exact phase row count required')
    for index, row in enumerate(value['rows'], 1):
        trace_row(row, index)
    file_fact(value['trace'], 16384, '0o600')
    fields(value['sockets'], ('client', 'dn'))
    for end in value['sockets'].values():
        socket_fact(end)
    client, dn = value['sockets']['client'], value['sockets']['dn']
    check(client['local'] == dn['remote'] and client['remote'] == dn['local']
          and int(dn['local'].split(':')[1], 16) == 19966 and client['inode'] != dn['inode'],
          'distinct endpoint inodes and reversed stock tuple required')
    for row in value['rows']:
        check(row['clientPort'] == int(client['local'].split(':')[1], 16)
              and row['blockSenderTransferBytes'] == 66048 and row['offset'] == 0,
              'actual row must match socket and full block plus CRC bytes')


CORRELATION_TRUE = ('sameActualWorkerWeakReferenceObserved', 'sameClientSocketInodeObserved',
    'sameDnSocketInodeObserved', 'sameReversedFourTupleObserved', 'twoFullLogicalReadsOracleMatched',
    'firstAckConsumedBeforeSecondReadInferred')
CORRELATION_FALSE = ('lastClientStatusWriteQualified', 'lastServerAckConsumptionQualified', 'privatePeerOrStatusGetterUsed')
ALWAYS_FALSE = ('actualNn20Qualified', 'fullAuthenticationQualified', 'fullSourceNativeClosureQualified',
    'fundingQualified', 'readerCredentialBoundaryQualified', 'applicationAcceptance')
INITIAL_FIELDS = ('schema', 'passed', 'stage', 'children', 'baseNormalConsumerObserved', 'tcpReuseEvidenceObserved',
    'ordinaryTcpReuseQualified', 'allOwnedChildrenWaited', 'credentialStateRemoved', 'forcedChildTerminationObserved', *ALWAYS_FALSE)
OPTIONAL_FIELDS = ('baseInputBefore', 'extraInputBefore', 'runtimeBefore', 'nonsecretConfiguration',
    'loggingConfiguration', 'consumerClassesBefore', 'keytabMetadata', 'actualKdcPidOwnedSockets',
    'actualServicePidOwnedSockets', 'basePublicConsumer', 'baseClassOrigins', 'firstObservation',
    'secondObservation', 'publicReader', 'correlation', 'phaseTiming', 'extraClassOrigins',
    'allOwnedChildrenExitedZero', 'sanitizedServiceDiagnostics', 'publicJavacDiagnostics',
    'readerPrivateLogMetadata', 'runtimeAfter', 'baseInputAfter', 'extraInputAfter',
    'consumerClassesAfter', 'finalTraceMetadata')
FAILURE_FIELDS = ('failure', 'probeRetirementFailureType', 'retirementFailureType', 'diagnosticFailureType',
    'postcheckFailureType', 'stateRemovalFailureType', 'probeActualReapFailureType', 'readerObservationFailureType',
    'traceObservationFailureShape')
BASE_TRUE = ('oracleValidated', 'normalReadinessObserved', 'writerCloseReturned', 'ordinarySequential',
    'ordinaryPositioned', 'ordinaryPublicStreamReuse', 'ordinaryReadback', 'closedFileObserved',
    'filesystemCloseReturned', 'loginLogoutReturned', 'gssNegotiated', 'gssCleanEof', 'gssCloseReturned', 'sameGssConnection')
BASE_FALSE = ('ordinaryCloseUncertain', 'ordinaryTcpReuseQualified', 'actualNn20Qualified', 'applicationAcceptance')
BASE_COUNTS = ('blocks', 'ordinaryRangeReads', 'gssRangeReads', 'gssBlockReads', 'gssAckWrites', 'gssPackets',
    'gssChecksumChunks', 'gssWraps', 'gssUnwraps', 'maxReceivedToken', 'expectedFileBytes')
BASE_TEXT = ('schema', 'stage', 'failureClass', 'expectedOracleSha256')


def base_public_result(base):
    fields(base, BASE_TRUE + BASE_FALSE + BASE_COUNTS + BASE_TEXT + ('passed',))
    for name in BASE_TRUE + BASE_FALSE + ('passed',):
        boolean(base[name])
    for name in BASE_COUNTS:
        integer(base[name], 0, 1048576)
    check(base['passed'] is True and all(base[name] for name in BASE_TRUE) and all(not base[name] for name in BASE_FALSE)
          and base['schema'] == 'prisena-two-tcp-normal-client-v1'
          and base['stage'] == 'normal-public-coexistence-complete' and base['failureClass'] == ''
          and base['expectedOracleSha256'] == '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
          and (base['expectedFileBytes'], base['blocks'], base['ordinaryRangeReads'], base['gssRangeReads'],
               base['gssBlockReads'], base['gssAckWrites']) == (346300, 6, 5, 5, 7, 7)
          and 14 <= base['gssPackets'] <= 3584 and 0 < base['gssChecksumChunks'] <= 458752
          and 0 < base['gssWraps'] <= 4096 and 0 < base['gssUnwraps'] <= 4096
          and 0 < base['maxReceivedToken'] <= 512, 'complete genuine H public seed result required')


def inherited_runtime(value, cohort):
    fields(value, ('toolsAndLibraries', 'hadoopJars', 'keytoolMetadata'))
    fields(value['toolsAndLibraries'], ('tools', 'staticLibraryCandidatesNotRuntimeClosure'))
    tools = value['toolsAndLibraries']['tools']
    check(isinstance(tools, dict) and set(tools) == set(cohort['tools']), 'exact measured H tool set required')
    for path, expected in cohort['tools'].items():
        fields(tools[path], ('sha256', 'bytes'))
        check(tools[path]['sha256'] == expected['sha256'], 'actual pinned tool SHA differs')
        integer(tools[path]['bytes'], 1)
        if 'bytes' in expected:
            check(tools[path]['bytes'] == expected['bytes'], 'actual pinned tool size differs')
    check(value['toolsAndLibraries']['staticLibraryCandidatesNotRuntimeClosure'] == cohort['staticLibraryCandidates']
          and value['hadoopJars'] == cohort['hadoop']['jarsSha256'], 'actual unchanged H library/JAR set required')
    check(value['keytoolMetadata'] == {key: cohort['additionalTools']['keytool'][key]
          for key in ('path', 'resolved', 'mode', 'bytes', 'sha256')}, 'actual inherited keytool metadata differs')


def proc_socket_rows(rows):
    check(isinstance(rows, list) and len(rows) <= 512, 'bounded PID-owned socket rows required')
    for row in rows:
        fields(row, ('protocol', 'local', 'remote', 'state', 'inode'))
        check(row['protocol'] in ('tcp', 'udp', 'tcp6', 'udp6'), 'fixed proc socket protocol required')
        width = 32 if row['protocol'].endswith('6') else 8
        for endpoint in ('local', 'remote'):
            check(isinstance(row[endpoint], str)
                  and re.fullmatch(r'[0-9A-F]{' + str(width) + r'}:[0-9A-F]{4}', row[endpoint]) is not None,
                  'numeric proc endpoint only')
        check(isinstance(row['state'], str) and re.fullmatch(r'[0-9A-F]{2}', row['state']) is not None
              and isinstance(row['inode'], str) and re.fullmatch(r'[1-9][0-9]{0,19}', row['inode']) is not None,
              'numeric proc socket state/inode only')


def compiler_receipt(value):
    fields(value, ('started', 'actualWaitReturned', 'exitCode', 'exported', 'files'), ('observedBytes',))
    for name in ('started', 'actualWaitReturned', 'exported'):
        boolean(value[name])
    if value['exitCode'] is not None:
        integer(value['exitCode'], -(2 ** 31))
    names = {'normal-javac.stdout', 'normal-javac.stderr'}
    check(isinstance(value['files'], dict) and set(value['files']) <= names, 'only fixed compiler streams allowed')
    for item in value['files'].values():
        file_fact(item, 1048576, '0o600')
    if 'observedBytes' in value:
        check(isinstance(value['observedBytes'], dict) and set(value['observedBytes']) <= names,
              'only fixed compiler lengths allowed')
        for size in value['observedBytes'].values():
            integer(size, 0, 16777216)


def trace_failure_shape(value):
    fields(value, ('sha256','bytes','mode','lineCount','validSchemaRows','fixedRefusalRows','otherRows'))
    file_fact({key:value[key] for key in ('sha256','bytes','mode')},16384,'0o600')
    for name in ('lineCount','validSchemaRows','fixedRefusalRows','otherRows'):
        integer(value[name],0,value['bytes'])
    check(value['lineCount'] == value['validSchemaRows'] + value['fixedRefusalRows'] + value['otherRows'],
          'trace diagnostic shape counts differ')


def validate_runtime(value, cohort, h_cohort, h, expected):
    fields(value, INITIAL_FIELDS, OPTIONAL_FIELDS + FAILURE_FIELDS)
    bounded_tree(value)
    check(value['schema'] == 'prisena-ordinary-tcp-reuse-runtime-v1', 'reuse runtime schema differs')
    identifier(value['stage'], 96)
    for name in INITIAL_FIELDS:
        if name not in ('schema', 'stage', 'children'):
            boolean(value[name])
    check(all(value[name] is False for name in ALWAYS_FALSE), 'unqualified boundaries must remain false')
    children = child_records(value['children'])
    for name in FAILURE_FIELDS:
        if name not in value:
            continue
        if name == 'failure':
            fields(value[name], ('type', 'code'))
            identifier(value[name]['type'])
            identifier(value[name]['code'])
        elif name == 'traceObservationFailureShape':
            check(not value['passed'] and value['allOwnedChildrenWaited']
                  and all(not item['started'] or item['actualWaitReturned'] for item in value['children']),
                  'trace diagnostic shape requires failed run and actual child waits')
            trace_failure_shape(value[name])
        else:
            identifier(value[name])
    if 'allOwnedChildrenExitedZero' in value:
        boolean(value['allOwnedChildrenExitedZero'])
    if not value['passed']:
        check(not value['ordinaryTcpReuseQualified'], 'failed run cannot qualify reuse')
    h_facts, h_manifest, facts, manifest = expected
    for suffix in ('Before', 'After'):
        name = 'baseInput' + suffix
        if name in value:
            fields(value[name], ('manifestSha256', 'sourceFiles', 'inputCount', 'inputBytesIncludingManifest'))
            check(value[name] == {'manifestSha256': digest(h_manifest), 'sourceFiles': h_facts, 'inputCount': 105,
                  'inputBytesIncludingManifest': 5060179 + len(h_manifest)}, 'exact H input receipt required')
        name = 'extraInput' + suffix
        if name in value:
            fields(value[name], ('files', 'manifestSha256', 'bytesIncludingManifest'))
            check(value[name] == {'files': facts, 'manifestSha256': digest(manifest),
                  'bytesIncludingManifest': sum(x['bytes'] for x in facts.values()) + len(manifest)}, 'extra input receipt differs')
    if 'sanitizedServiceDiagnostics' in value or value['passed']:
        h.validate_service_diagnostics(value, h_cohort)
    for name in ('runtimeBefore', 'runtimeAfter'):
        if name in value:
            inherited_runtime(value[name], h_cohort)
    if 'nonsecretConfiguration' in value:
        check(isinstance(value['nonsecretConfiguration'], list) and len(value['nonsecretConfiguration']) <= 4,
              'fixed non-secret profile metadata required')
        permitted = {'/state/fixture/krb5.conf', '/state/fixture/kdc.conf',
                     '/state/hdfs-conf/core-site.xml', '/state/hdfs-conf/hdfs-site.xml'}
        seen = set()
        for item in value['nonsecretConfiguration']:
            fields(item, ('path', 'sha256', 'bytes', 'mode'))
            check(item['path'] in permitted and item['path'] not in seen, 'no password/TLS profile identity export')
            seen.add(item['path'])
            file_fact({key: item[key] for key in ('sha256', 'bytes', 'mode')}, 65536, '0o600')
    if 'keytabMetadata' in value:
        check(isinstance(value['keytabMetadata'], dict) and set(value['keytabMetadata']) <= set(h_cohort['principals']),
              'fixed fresh keytab role metadata required')
        for role, item in value['keytabMetadata'].items():
            fields(item, ('principal', 'nameType', 'enctype', 'keyBytes', 'kvno', 'entries', 'keyPayloadReadOrHashed', 'mode'))
            check(item['principal'] == h_cohort['principals'][role] and item['nameType'] == 1 and item['enctype'] == 20
                  and item['keyBytes'] == 32 and item['entries'] == 1 and item['keyPayloadReadOrHashed'] is False
                  and item['mode'] == '0o600', 'public keytab attributes differ')
            integer(item['kvno'], 1, 2 ** 32 - 1)
    if 'actualKdcPidOwnedSockets' in value:
        rows = value['actualKdcPidOwnedSockets']
        proc_socket_rows(rows)
        check(len(rows) == 2 and {x['protocol'] for x in rows} == {'tcp', 'udp'}
              and all(x['local'] == '0100007F:' + format(61189, '04X')
                  and x['remote'] == '00000000:0000' and x['state'] == ('0A' if x['protocol'] == 'tcp' else '07') for x in rows),
              'actual exact PID-owned KDC listeners required')
    if 'actualServicePidOwnedSockets' in value:
        check(isinstance(value['actualServicePidOwnedSockets'], dict)
              and set(value['actualServicePidOwnedSockets']) <= {'nn', 'dn'}, 'fixed service socket role map required')
        for rows in value['actualServicePidOwnedSockets'].values():
            proc_socket_rows(rows)
    if 'baseClassOrigins' in value:
        check(value['baseClassOrigins'] == h_cohort['runtimeClasses'], 'actual base class origins differ')
    if 'extraClassOrigins' in value:
        check(value['extraClassOrigins'] == cohort['extraRuntimeClasses'], 'actual extra class origins differ')
    expected_classes = set(h_cohort['expectedConsumerClasses']) | set(cohort['expectedExtraClasses'])
    for name in ('consumerClassesBefore', 'consumerClassesAfter'):
        if name in value:
            check(isinstance(value[name], dict) and set(value[name]) == expected_classes, 'complete real compiled class set required')
            for item in value[name].values():
                fields(item, ('sha256', 'bytes'))
                check(sha_value(item['sha256']), 'real compiled class SHA required')
                integer(item['bytes'], 1, 262144)
    if 'publicReader' in value:
        reader_result(value['publicReader'])
    if 'basePublicConsumer' in value:
        base_public_result(value['basePublicConsumer'])
    if 'loggingConfiguration' in value:
        file_fact(value['loggingConfiguration'], 65536, '0o600')
        check(value['loggingConfiguration']['sha256'] == cohort['loggingProperties']['sha256'],
              'exact private synchronous logging configuration required')
    if 'readerPrivateLogMetadata' in value:
        fields(value['readerPrivateLogMetadata'], ('stdout', 'stderr'))
        for item in value['readerPrivateLogMetadata'].values():
            file_fact(item, 16777216, '0o600')
    if 'publicJavacDiagnostics' in value:
        compiler_receipt(value['publicJavacDiagnostics'])
    if 'finalTraceMetadata' in value:
        file_fact(value['finalTraceMetadata'], 16384, '0o600')
    if 'firstObservation' in value:
        observation(value['firstObservation'], 1)
    if 'secondObservation' in value:
        observation(value['secondObservation'], 2)
    if 'correlation' in value:
        fields(value['correlation'], CORRELATION_TRUE + CORRELATION_FALSE)
        for name, item in value['correlation'].items():
            boolean(item)
            check(item is (name in CORRELATION_TRUE), 'narrow ACK/transport correlation boundary differs')
    if 'phaseTiming' in value:
        fields(value['phaseTiming'], ('firstObservationMillis', 'secondObservationMillis',
               'firstToSecondObservationMillis', 'cacheExpiryMillis', 'dnKeepaliveMillis'))
        for name in ('firstObservationMillis', 'secondObservationMillis'):
            integer(value['phaseTiming'][name], 0, 999)
        integer(value['phaseTiming']['firstToSecondObservationMillis'], 0, 1999)
        check(value['phaseTiming']['cacheExpiryMillis'] == 3000 and value['phaseTiming']['dnKeepaliveMillis'] == 5000,
              'unchanged cache/keepalive bounds required')
    if not value['passed']:
        return
    required = set(OPTIONAL_FIELDS)
    check(required <= set(value) and not set(FAILURE_FIELDS) & set(value), 'complete normal success evidence required')
    check(all(value[name] is True for name in ('baseNormalConsumerObserved', 'tcpReuseEvidenceObserved',
          'ordinaryTcpReuseQualified', 'allOwnedChildrenWaited', 'allOwnedChildrenExitedZero', 'credentialStateRemoved'))
          and value['forcedChildTerminationObserved'] is False, 'normal child/transport/private-state observations required')
    check(value['runtimeBefore'] == value['runtimeAfter']
          and value['consumerClassesBefore'] == value['consumerClassesAfter'], 'actual source/tool/class stability required')
    check(value['sanitizedServiceDiagnostics']['complete'] is True, 'completed bounded service diagnostics required')
    check(set(value['keytabMetadata']) == set(h_cohort['principals']) and len(value['nonsecretConfiguration']) == 4,
          'complete finite profile/keytab preparation observations required')
    compiler = value['publicJavacDiagnostics']
    fields(compiler, ('started', 'actualWaitReturned', 'exitCode', 'exported', 'files'), ('observedBytes',))
    check(compiler['started'] is True and compiler['actualWaitReturned'] is True and compiler['exitCode'] == 0
          and compiler['exported'] is True and isinstance(compiler['files'], dict)
          and set(compiler['files']) == {'normal-javac.stdout', 'normal-javac.stderr'},
          'actual waited source-only strict compiler evidence required')
    for item in compiler['files'].values():
        file_fact(item, 1048576, '0o600')
        check(item['bytes'] == 0 and item['sha256'] == digest(b''), 'strict compiler diagnostics must be empty')
    check(value['publicReader']['passed'] is True, 'actual two normal public reads/close required')
    check(all(x['started'] and x['actualWaitReturned'] and x['exitCode'] == 0 and not x['timedOut']
          and not x['killSent'] and not x.get('forcedTermination', False) for x in children.values()), 'actual zero waits without forced retirement required')
    expected_roles = {'normal-javac', 'database-create', 'nn-add', 'nn-export', 'dn-add', 'dn-export',
        'HTTP-add', 'HTTP-export', 'coexist-add', 'coexist-export', 'tls-keytool', 'kdc', 'nn-format',
        'nn', 'dn', 'client', 'tcp-reader'}
    check(set(children) == expected_roles and len(children) == 17, 'all17 actual process roles required')
    check(children['nn'].get('observedMarkers') == ['PRISENA_NORMAL_NN_CREATE_RETURNED', 'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED']
          and children['dn'].get('observedMarkers') == ['PRISENA_NORMAL_DN_CREATE_RETURNED', 'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED']
          and children['nn']['normalStopPipeSent'] and children['dn']['normalStopPipeSent']
          and children['kdc'].get('normalStopSignalSent') is True, 'actual normal service markers and KDC stop required')
    reader = children['tcp-reader']
    check(reader['privateStdinBytes'] == 16 and not reader['normalStopPipeSent']
          and reader['pid'] == reader['processGroup']
          and not reader.get('probePipeCloseUncertain', False)
          and reader.get('observedMarkers') == ['FIRST_READ_RETURNED', 'SECOND_READ_RETURNED']
          and reader.get('probeCommands') == [
              {'command': 'CONTINUE', 'attempted': True, 'writeReturned': True,
               'stdinCloseAttempted': False, 'stdinCloseReturned': False},
              {'command': 'FINISH', 'attempted': True, 'writeReturned': True,
               'stdinCloseAttempted': True, 'stdinCloseReturned': True}],
          'both nominal probe command writes and final EOF must actually return once')
    first, second = value['firstObservation'], value['secondObservation']
    check(first['rows'][0] == second['rows'][0], 'first observed trace row changed')
    a, z = second['rows']
    check(a['sameFirstThread'] is True and z['sameFirstThread'] is True
          and all(a[n] == z[n] for n in ('threadId', 'serverHost', 'serverPort', 'clientHost', 'clientPort',
          'clientId', 'serverId', 'blockIdentifier')), 'actual worker/row identities differ')
    block_name = value['publicReader']['firstBlockName']
    check(re.fullmatch(r'[A-Za-z0-9_.-]{1,128}:' + re.escape(block_name) + r'_-?[0-9]{1,19}', a['blockIdentifier']) is not None,
          'trace ExtendedBlock must match public reader block name')
    for endpoint, role in (('client', 'tcp-reader'), ('dn', 'dn')):
        x, y = first['sockets'][endpoint], second['sockets'][endpoint]
        check(all(x[n] == y[n] for n in ('local', 'remote', 'state', 'inode', 'pid'))
              and x['pid'] == children[role]['pid'], 'same actual endpoint process/inode/tuple required')
    for role, ports in (('nn', {19100, 19971}), ('dn', {19965, 19966, 19967, 19968, 19969})):
        rows = value['actualServicePidOwnedSockets'][role]
        listening = [row for row in rows if row['protocol'] in ('tcp', 'tcp6') and row['state'] == '0A']
        check(all(row['protocol'] == 'tcp' and row['local'].split(':')[0] == '0100007F' for row in listening)
              and {int(row['local'].split(':')[1], 16) for row in listening} == ports,
              'exact inherited PID-owned loopback service listeners required')
    file_fact(value['finalTraceMetadata'], 16384, '0o600')
    check(value['finalTraceMetadata'] == second['trace'], 'post-wait trace must equal complete second observation')


def output_files(output):
    allowed = {'fixture-result.json', 'normal-javac.stdout', 'normal-javac.stderr'}
    actual = {}
    for path in output.iterdir():
        check(len(actual) < 3 and path.name in allowed and not path.is_symlink()
              and path.is_file(), 'only three fixed flat output files allowed')
        check(path.stat().st_size <= 1048576, 'bounded fixed output file required')
        actual[path.name] = path
    return actual


def check_output(output, cohort, h_cohort, h, expected):
    actual = set(output_files(output))
    diagnostics = {'normal-javac.stdout', 'normal-javac.stderr'}
    check('fixture-result.json' in actual and actual <= {'fixture-result.json'} | diagnostics,
          'only structured reuse result and source-only compiler output allowed')
    data, fact = read_input(output / 'fixture-result.json', 1048576)
    check(fact['mode'] == '0o600', 'private structured result mode required')
    value = decoded(data)
    validate_runtime(value, cohort, h_cohort, h, expected)  # Runs on FAIL as well as PASS.
    compiler = value.get('publicJavacDiagnostics', {})
    check(isinstance(compiler, dict) and isinstance(compiler.get('files', {}), dict)
          and set(compiler.get('files', {})) <= diagnostics, 'fixed compiler diagnostic receipt required')
    check(actual == {'fixture-result.json'} | set(compiler.get('files', {})), 'compiler output file set differs')
    for name, expected in compiler.get('files', {}).items():
        _, observed = read_input(output / name, 1048576)
        check(observed == expected and observed['mode'] == '0o600', 'actual compiler output identity differs')
    return value, fact


def main():
    root, repository, normal, cohort, h_cohort, h = admit_source()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--docker-cli', required=True, type=Path)
    parser.add_argument('--docker-socket', required=True, type=Path)
    parser.add_argument('--module-build-output', required=True, type=Path)
    parser.add_argument('--server-build-output', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'absolute explicit Docker paths required')
    docker, socket = args.docker_cli.resolve(strict=True), args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'local Docker executable/socket required')
    check(len(str(socket).encode()) <= 103 and not any(ord(c) < 32 or ord(c) == 127 or c in '%?#' for c in str(socket)),
          'bounded local Docker endpoint required')
    modules, server = h.direct(args.module_build_output), h.direct(args.server_build_output)
    check(modules.is_dir() and server.is_dir(), 'explicit producer directories required')
    output = args.output
    check(output.is_absolute() and not output.exists() and not output.is_symlink() and output.parent.is_dir()
          and output.parent.resolve() == output.parent and not any(c in str(output) for c in ',\n\r'), 'fresh direct output required')
    baseline, extra, config = (output.with_name(output.name + suffix) for suffix in ('-h-input', '-reuse-input', '-docker-config'))
    check(all(not p.exists() and not p.is_symlink() for p in (baseline, extra, config)), 'fresh independent sibling paths required')
    before = collect(root, repository, normal, cohort, h_cohort, h, modules, server)
    h_contents, h_facts, h_manifest, contents, facts, manifest = before
    output.mkdir(mode=0o700)
    name = 'prisena-tcp-reuse-' + uuid.uuid4().hex[:12]
    cli = [str(docker), '--config', str(config), '--host', 'unix://' + str(socket)]
    environment = {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(output)}
    record = {'schema': 'prisena-ordinary-tcp-reuse-host-v1', 'passed': False,
        'scope': 'excluded finite stock TCP reuse fixture, not product Host/Reader or native acceptance',
        'startedAtUtc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'containerName': name, 'ownershipLabel': LABEL, 'dockerCli': str(docker),
        'dockerCliSha256': h.binary_sha(docker), 'dockerSocket': str(socket),
        'actualHostPythonFlags': {'isolated': sys.flags.isolated, 'dontWriteBytecode': sys.dont_write_bytecode},
        'hSourceBefore': h_facts, 'extraSourceBefore': facts,
        'hManifestSha256': digest(h_manifest), 'extraManifestSha256': digest(manifest),
        'containerCommandDispatched': False, 'cliChildren': [], 'cleanup': [],
        'ordinaryTcpReuseObserved': False, 'ordinaryTcpReuseQualified': False,
        **{name: False for name in ALWAYS_FALSE},
        'normalContainerExit': False, 'normalContainerWaitZero': False,
        'ownedCleanupSucceeded': False, 'ownedContainerAbsent': False, 'privateDockerConfigRemoved': False,
        'allOwnedCliChildrenWaited': False, 'twoSnapshotsBeforeAfterEqual': False, 'sourcesBeforeAfterEqual': False}
    attempted = False
    config_identity = None

    def run(parts, seconds=20, ceiling=1048576):
        return h.command(cli + parts, environment, seconds, ceiling, record['cliChildren'])

    try:
        write_snapshot(baseline, h_contents, h_facts, h_manifest)
        write_snapshot(extra, contents, facts, manifest)
        config.mkdir(mode=0o700)
        config_identity = config.stat()
        with (config / 'config.json').open('xb') as stream:
            stream.write(b'{}\n')
        (config / 'config.json').chmod(0o600)
        inspected = run(['image', 'inspect', IMAGE])
        check(inspected['exitCode'] == 0, 'exact cached image unavailable; never pull')
        image = decoded(inspected['stdout'])[0]
        check((image['Id'], image['Os'], image['Architecture']) == (IMAGE, 'linux', 'arm64'), 'image/platform differs')
        record['image'] = {k: image.get(k) for k in ('Id', 'Os', 'Architecture', 'RepoDigests')}
        current = collect(root, repository, normal, cohort, h_cohort, h, modules, server)
        check(current == before and snapshot_equal(baseline, h_contents, h_manifest)
              and snapshot_equal(extra, contents, manifest), 'source changed before dispatch')
        arguments = ['run', '--name', name, '--pull', 'never', '--label', LABEL + '=' + name, '--user', '0:0',
            '--network', 'none', '--read-only', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
            '--tmpfs', '/state:rw,nosuid,nodev,noexec,size=384m,mode=700',
            '--tmpfs', '/tmp:rw,nosuid,nodev,size=128m,mode=1777', '--memory', '3g', '--cpus', '2', '--pids-limit', '512',
            '--ulimit', 'fsize=16777216:16777216', '--log-driver', 'json-file', '--log-opt', 'max-size=64k', '--log-opt', 'max-file=1',
            '--mount', 'type=bind,source=' + str(baseline) + ',target=/input,readonly',
            '--mount', 'type=bind,source=' + str(extra) + ',target=/reuse-input,readonly',
            '--mount', 'type=bind,source=' + str(output) + ',target=/owned-output',
            '--entrypoint', '/usr/bin/timeout', IMAGE, '--kill-after=10', '360',
            '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C', 'HOME=/tmp/reuse-controller-home',
            'PYTHONDONTWRITEBYTECODE=1', '/usr/bin/python3', '-I', '-B', '/reuse-input/fixture.py']
        record['commandArguments'] = arguments
        attempted = True
        record['containerCommandDispatched'] = True
        result = run(arguments, 400, 16384)
        record['containerResult'] = result
        value, fact = check_output(output, cohort, h_cohort, h, (h_facts, h_manifest, facts, manifest))
        record['fixtureReceipt'] = fact
        check(result['exitCode'] == 0 and value['passed'] is True, 'actual finite reuse/retirement did not pass')
        record['ordinaryTcpReuseObserved'] = True
    except BaseException as error:
        record['failureType'] = type(error).__name__
        if type(error) is RuntimeError:
            record['failureCode'] = str(error)
    finally:
        if attempted:
            try:
                inspected = run(['container', 'inspect', name])
                check(inspected['exitCode'] == 0, 'positive owned-container inspection required')
                obj = decoded(inspected['stdout'])[0]
                check(obj['Image'] == IMAGE and obj['Config'].get('Labels', {}).get(LABEL) == name, 'owned label/image differs')
                state = obj['State']
                record['finalContainerState'] = state
                record['normalContainerExit'] = bool(not state['Running'] and state['ExitCode'] == 0
                    and not state['OOMKilled'] and not state['Dead'] and state['Error'] == '')
                if state['Running']:
                    stopped = run(['stop', '--timeout', '10', name])
                    record['cleanup'].append({'action': 'stop', **stopped})
                    check(stopped['exitCode'] == 0, 'owned container stop failed')
                waited = run(['wait', name])
                record['cleanup'].append({'action': 'wait', **waited})
                check(waited['exitCode'] == 0 and waited['stdout'].strip().lstrip('-').isdigit(), 'actual container wait failed')
                record['normalContainerWaitZero'] = waited['exitCode'] == 0 and waited['stdout'].strip() == '0'
                removed = run(['rm', name])
                record['cleanup'].append({'action': 'remove', **removed})
                check(removed['exitCode'] == 0, 'owned container remove failed')
                missing = run(['container', 'inspect', name])
                gone = h.absent(missing, name)
                record['cleanup'].append({'action': 'confirmAbsent', 'explicitNoSuchContainer': gone, **missing})
                record['ownedCleanupSucceeded'] = record['ownedContainerAbsent'] = gone
            except BaseException as error:
                record['cleanupFailureType'] = type(error).__name__
                if type(error) is RuntimeError:
                    record['cleanupFailureCode'] = str(error)
        try:
            if config_identity is not None:
                info = config.lstat()
                check(stat.S_ISDIR(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o700 and info.st_uid == os.getuid()
                      and (info.st_dev, info.st_ino) == (config_identity.st_dev, config_identity.st_ino), 'private Docker config identity differs')
                check({p.name for p in config.iterdir()} == {'config.json'}, 'private Docker config children differ')
                check(read_input(config / 'config.json')[0] == b'{}\n', 'private Docker config bytes differ')
                (config / 'config.json').unlink()
                config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailureType'] = type(error).__name__
        try:
            after = collect(root, repository, normal, cohort, h_cohort, h, modules, server)
            record['hSourceAfter'], record['extraSourceAfter'] = after[1], after[4]
            record['sourcesBeforeAfterEqual'] = after == before
            record['twoSnapshotsBeforeAfterEqual'] = snapshot_equal(baseline, h_contents, h_manifest) and snapshot_equal(extra, contents, manifest)
            record['dockerCliBeforeAfterEqual'] = h.binary_sha(docker) == record['dockerCliSha256']
        except BaseException as error:
            record['postcheckFailureType'] = type(error).__name__
        record['allOwnedCliChildrenWaited'] = all(not v['started'] or v['actualWaitReturned'] for v in record['cliChildren'])
        record['passed'] = bool(record['ordinaryTcpReuseObserved'] and record['normalContainerExit'] and record['normalContainerWaitZero']
            and record['ownedCleanupSucceeded'] and record['ownedContainerAbsent'] and record['privateDockerConfigRemoved']
            and record['sourcesBeforeAfterEqual'] and record['twoSnapshotsBeforeAfterEqual']
            and record.get('dockerCliBeforeAfterEqual') is True and record['allOwnedCliChildrenWaited']
            and not any(v['killSent'] for v in record['cliChildren']))
        record['ordinaryTcpReuseQualified'] = record['passed']
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        data = (json.dumps(record, indent=2) + '\n').encode()
        actual = output_files(output)
        check(len(data) <= 1048576 and sum(p.stat().st_size for p in actual.values()) + len(data) <= MAX_OUTPUT,
              'complete bounded host output required')
        with (output / 'controller.json').open('xb') as stream:
            stream.write(data)
    print(json.dumps({'output': str(output), 'passed': record['passed'],
                      'ordinaryTcpReuseObserved': record['ordinaryTcpReuseObserved']}))
    sys.exit(0 if record['passed'] else 1)


if __name__ == '__main__':
    main()
