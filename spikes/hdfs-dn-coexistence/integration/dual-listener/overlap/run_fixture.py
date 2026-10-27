#!/usr/bin/env python3
"""Excluded finite normal host for four established mixed peers after valid reads.

Missing source bindings refuse before filesystem outputs, module definitions or Docker.
No simultaneous active I/O or application/authentication acceptance is granted.
"""
import sys
if sys.flags.isolated != 1 or not sys.dont_write_bytecode:
    raise SystemExit('overlap host requires python3 -I -B')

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

COHORT_SHA256 = 'bb0b64e38cbe3d71428ab26607d928eff9823053c68849a4589825a0691eccc9'
DRIVER_SHA256 = 'b34a7a3caaa54116ea48ca1cb6098eb39748cbda2cdefad8ff078e1c206bef51'
IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
RELATIVE_ROOT = 'spikes/hdfs-dn-coexistence/integration/dual-listener/overlap'
H_HOST_SHA256 = 'f10b37da19e367733995f379b744c5592345f147fa2e89f491b6a41f5316c85e'
H_DRIVER_SHA256 = '69613bd499347b37d6140c10625ab41f420aa7e2b5d9668b888092108d4b805f'
H_COHORT_SHA256 = 'bf7316112f5d1476f13b1ba150095f07a27865b21e302f976e6076b7ea08eb13'
H_MANIFEST_SHA256 = 'b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c'
LABEL = 'org.prisena.four.peer.overlap.owner'
OWN_FILES = ('fixture.py', 'run_fixture.py', 'cohort.json')
OWN_MODULES = ('codec.py', 'contracts.py', 'group.py', 'observer.py')
ROLES = ('stock-1', 'stock-2', 'gss-1', 'gss-2')
BASE_ROLES = ('normal-javac', 'database-create', 'nn-add', 'nn-export', 'dn-add', 'dn-export',
    'HTTP-add', 'HTTP-export', 'coexist-add', 'coexist-export', 'tls-keytool', 'kdc', 'nn-format',
    'nn', 'dn', 'client')
PHASE_POLICY = {'readySeconds':30, 'groupSeconds':2, 'perCensusSeconds':1,
    'readerWaitSeconds':10, 'maxFdEntries':1024, 'maxFdLinkChars':4096,
    'maxProcTcpBytes':65536, 'maxTcpRows':512}
# Fixed stages from the source-only root controller; no target definition is imported.
RUNTIME_STAGES = (
    'source-admission',
    'strict-normal-and-extra-compile',
    'private-configuration-after-compile',
    'private-database-and-keytabs',
    'normal-nn-format-and-start',
    'normal-dual-dn-start',
    'unchanged-normal-seed-consumer',
    'four-normal-readers-ready',
    'four-valid-reads-and-two-censuses',
    'four-reader-close-and-wait',
    'normal-owned-services-stop',
    'normal-four-peer-overlap-observed',
)
MAX_INPUT = 8388608
MAX_MANIFEST = 131072
MAX_FILE = 2097152
MAX_OUTPUT = 4194304
CODEC = None
CONTRACTS = None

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


def fields(value, required, optional=()):
    # This small bootstrap check also gates the codec's own reviewed file fact.
    check(isinstance(value, dict) and set(required) <= set(value)
          and set(value) <= set(required) | set(optional), 'fixed-fields-required')


def integer(value, minimum=0, maximum=2147483647):
    check(type(value) is int and minimum <= value <= maximum, 'bounded-integer-required')


def own_module_bytes(root, repository, cohort):
    result = {}
    for alias in OWN_MODULES:
        check(alias in cohort['repositoryInputs'], 'required-own-module-source-missing')
        expected = cohort['repositoryInputs'][alias]
        check(expected['repositoryPath'] == RELATIVE_ROOT + '/' + alias,
              'required-own-module-repository-alias-differs')
        raw, observed = read_input(root / alias)
        check(observed == {key:expected[key] for key in ('sha256', 'bytes', 'mode')}
              and observed['mode'] == '0o644', 'required-own-module-source-identity-differs')
        result[alias] = raw
    return result


def install_own_definitions(raws, root):
    global CODEC, CONTRACTS
    check(CODEC is None and CONTRACTS is None
          and 'overlap_codec' not in sys.modules and 'overlap_contracts' not in sys.modules,
          'fresh-own-module-names-required')
    for alias, name in (('codec.py', 'overlap_codec'), ('contracts.py', 'overlap_contracts')):
        module = types.ModuleType(name)
        module.__file__ = str(root / alias)
        # Only these two admitted fresh modules are registered; no path loader or pyc.
        sys.modules[name] = module
        exec(compile(raws[alias], module.__file__, 'exec', dont_inherit=True), module.__dict__)
        if name == 'overlap_codec':
            CODEC = module
        else:
            CONTRACTS = module
    check(all(callable(getattr(CODEC, name, None)) for name in
              ('check', 'sha', 'read_file', 'decoded', 'fields', 'integer', 'boolean',
               'identifier', 'file_fact', 'bounded_tree'))
          and callable(getattr(CONTRACTS, 'validate_leaf', None))
          and callable(getattr(CONTRACTS, 'parse_leaf', None)), 'fixed-own-definition-apis-required')


def admit_source():
    # This first gate precedes path resolution, definition loading, outputs and Docker.
    check(sha_value(COHORT_SHA256) and sha_value(DRIVER_SHA256), 'UNBOUND-overlap-host-draft')
    root = Path(__file__).resolve().parent
    check(len(root.parents) > 4, 'fixed-repository-fixture-layout-required')
    repository = root.parents[4]
    check(root == repository / RELATIVE_ROOT and root.is_dir(), 'fixed-repository-fixture-layout-required')
    raw, fact = read_input(root / 'cohort.json', 262144)
    check(fact['mode'] == '0o644' and digest(raw) == COHORT_SHA256, 'reviewed-overlap-cohort-differs')
    cohort = decoded(raw)
    check(isinstance(cohort, dict) and cohort.get('schema') == 'prisena-four-peer-overlap-cohort-v1'
          and cohort.get('status') == 'bound-for-independent-review', 'UNBOUND-overlap-cohort')
    check(cohort['image'] == IMAGE and (cohort['os'], cohort['architecture']) == ('linux', 'arm64'),
          'exact-cached-image-platform-required')
    check(cohort['compilerHome'] == {'path':'/state/fixture/compiler-home', 'mode':'0o700',
                                    'fresh':True, 'secret':False}, 'pre-secret-compiler-home-required')
    check(cohort['phasePolicy'] == PHASE_POLICY
          and all(type(item) is int for item in cohort['phasePolicy'].values()),
          'fixed-finite-phase-policy-required')
    inputs = cohort['repositoryInputs']
    check(isinstance(inputs, dict) and 4 <= len(inputs) <= 125,
          'finite-extra-source-table-required')
    for alias, item in inputs.items():
        relative(alias)
        check(alias not in OWN_FILES and alias != 'input-manifest.json', 'own-input-cycle-or-collision-refused')
        fields(item, ('repositoryPath', 'sha256', 'bytes', 'mode'))
        relative(item['repositoryPath'])
        check(sha_value(item['sha256']) and item['mode'] in ('0o644', '0o755'), 'bound-extra-source-identity-required')
        integer(item['bytes'], 0, MAX_FILE)
    expected_classes = cohort['expectedExtraClasses']
    check(isinstance(expected_classes, list) and len(expected_classes) == 8
          and len(set(expected_classes)) == 8
          and all(isinstance(name, str) and re.fullmatch(r'prisena/fixture/[A-Za-z0-9_$]+\.class', name)
                  for name in expected_classes), 'complete-eight-extra-class-name-set-required')
    origins = cohort['extraRuntimeClasses']
    check(isinstance(origins, dict) and set(origins) == set(ROLES), 'four-reader-class-origin-table-required')
    for classes in origins.values():
        check(isinstance(classes, dict) and 0 < len(classes) <= 128, 'finite-reader-class-origin-table-required')
        for name, source in classes.items():
            check(isinstance(name, str) and len(name) <= 255
                  and re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$-]*', name) is not None,
                  'bounded-public-class-name-required')
            check(isinstance(source, str) and len(source) <= 1024
                  and source.startswith(('file:/tmp/normal-code/', 'file:/opt/hadoop/share/hadoop/',
                                         'file:/input/', 'jrt:/')), 'explicit-class-origin-uri-required')
    own_sources = own_module_bytes(root, repository, cohort)
    driver, driver_fact = read_input(root / 'fixture.py')
    check(digest(driver) == DRIVER_SHA256 and driver_fact['mode'] == '0o644', 'reviewed-overlap-driver-differs')
    normal = root.parent / 'normal'
    originals = {}
    for name, expected in (('run_fixture.py', H_HOST_SHA256), ('fixture.py', H_DRIVER_SHA256),
                           ('cohort.json', H_COHORT_SHA256)):
        originals[name], observed = read_input(normal / name)
        check(observed['mode'] == '0o644' and digest(originals[name]) == expected,
              'immutable-H-source-identity-differs')
    h_cohort = decoded(originals['cohort.json'])
    check(cohort['resources'] == h_cohort['resources'], 'overlap-must-preserve-H-resource-cohort')
    install_own_definitions(own_sources, root)
    original = definitions(originals['run_fixture.py'], normal / 'run_fixture.py', '_prisena_exact_h_host')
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
    check(len(paths) <= 128 and len(h_facts) + len(paths) + 2 <= 512, 'combined source file-count bound')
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
          'frozen-overlap-source-binding-differs')
    manifest = (json.dumps(facts, indent=2) + '\n').encode()
    check(len(manifest) <= MAX_MANIFEST and len(h_manifest) <= MAX_MANIFEST
          and len(h_facts) + len(facts) + 2 <= 512
          and sum(v['bytes'] for v in h_facts.values()) + sum(v['bytes'] for v in facts.values())
              + len(h_manifest) + len(manifest) <= MAX_INPUT, 'combined two-snapshot input bound')
    return h_contents, h_facts, h_manifest, contents, facts, manifest


def snapshot_equal(directory, contents, facts, manifest):
    # Own V2 source helper: retain actual content AND file-identity facts, including mode.
    check(not any(p.is_symlink() for p in directory.rglob('*')), 'snapshot symlink refused')
    actual = {str(p.relative_to(directory)) for p in directory.rglob('*') if p.is_file()}
    expected_manifest = {'sha256':digest(manifest), 'bytes':len(manifest), 'mode':'0o644'}
    return (set(facts) == set(contents) and actual == set(contents) | {'input-manifest.json'}
            and all(read_input(directory / name) == (value, facts[name]) for name, value in contents.items())
            and read_input(directory / 'input-manifest.json', MAX_MANIFEST) == (manifest, expected_manifest))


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
    check(snapshot_equal(directory, contents, facts, manifest), 'new source snapshot differs')


def boolean(value):
    CODEC.boolean(value)


def identifier(value, maximum=128):
    CODEC.identifier(value, maximum)


def bounded_tree(value):
    CODEC.bounded_tree(value)


def file_fact(value, maximum=1048576, mode=None):
    CODEC.file_fact(value, maximum, mode)


def child_records(value):
    check(isinstance(value, list) and len(value) <= 20, 'twenty-owned-child-array-bound')
    result = {}
    allowed_roles = set(BASE_ROLES) | set(ROLES)
    fixed_markers = {'PRISENA_NORMAL_NN_CREATE_RETURNED', 'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED',
                     'PRISENA_NORMAL_DN_CREATE_RETURNED', 'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED',
                     'READY', 'READ_HELD'}
    for child in value:
        fields(child, ('role', 'started', 'actualWaitReturned', 'exitCode', 'timedOut', 'killSent',
                       'normalStopPipeSent', 'privateStdinBytes'),
               ('pid', 'processGroup', 'forcedTermination', 'normalStopPipeFailure', 'normalStopSignalSent',
                'observedMarkers', 'commands', 'stdinCloseAttempted', 'stdinCloseReturned', 'pipeCloseUncertain'))
        check(child['role'] in allowed_roles and child['role'] not in result, 'fixed-unique-child-role-required')
        result[child['role']] = child
        for name in ('started', 'actualWaitReturned', 'timedOut', 'killSent', 'normalStopPipeSent'):
            boolean(child[name])
        for name in ('forcedTermination', 'normalStopPipeFailure', 'normalStopSignalSent',
                     'stdinCloseAttempted', 'stdinCloseReturned', 'pipeCloseUncertain'):
            if name in child:
                boolean(child[name])
        if child['exitCode'] is not None:
            integer(child['exitCode'], -(2 ** 31), 2 ** 31 - 1)
        integer(child['privateStdinBytes'], 0, 256)
        for name in ('pid', 'processGroup'):
            if name in child:
                integer(child[name], 1)
        if child['started']:
            check('pid' in child and 'processGroup' in child and child['pid'] == child['processGroup'],
                  'started-child-requires-actual-process-session-ownership')
        else:
            check(not child['actualWaitReturned'] and child['exitCode'] is None
                  and 'pid' not in child and 'processGroup' not in child, 'unstarted-child-cannot-claim-process')
        check(not child['actualWaitReturned'] or child['started'] and child['exitCode'] is not None,
              'actual-wait-requires-started-process-exit')
        check(child['actualWaitReturned'] or child['exitCode'] is None, 'unwaited-child-cannot-claim-exit-code')
        if 'observedMarkers' in child:
            check(isinstance(child['observedMarkers'], list) and len(child['observedMarkers']) <= 4
                  and all(marker in fixed_markers for marker in child['observedMarkers'])
                  and len(set(child['observedMarkers'])) == len(child['observedMarkers']), 'fixed-child-markers-required')
        if child['role'] not in ROLES:
            check(not any(name in child for name in
                          ('commands', 'stdinCloseAttempted', 'stdinCloseReturned', 'pipeCloseUncertain')),
                  'reader-control-fields-require-reader-role')
            continue
        fields(child, ('role', 'started', 'actualWaitReturned', 'exitCode', 'timedOut', 'killSent',
                       'normalStopPipeSent', 'privateStdinBytes', 'observedMarkers', 'commands',
                       'stdinCloseAttempted', 'stdinCloseReturned', 'pipeCloseUncertain'),
               ('pid', 'processGroup', 'forcedTermination', 'normalStopPipeFailure', 'normalStopSignalSent'))
        check(not child['normalStopPipeSent'] and not child.get('normalStopSignalSent', False),
              'reader-has-only-fixed-GO-FINISH-control')
        check(child['observedMarkers'] in ([], ['READY'], ['READY', 'READ_HELD']), 'reader-marker-order-required')
        check(isinstance(child['commands'], list) and len(child['commands']) <= 2, 'finite-reader-command-list-required')
        names = []
        returned_total = 0
        for command in child['commands']:
            fields(command, ('command', 'attempted', 'requestedBytes', 'writeReturned', 'bytesReturned'))
            check(command['command'] in ('GO', 'FINISH') and command['command'] not in names,
                  'fixed-nonretried-reader-command-required')
            names.append(command['command'])
            check(command['attempted'] is True and command['requestedBytes'] ==
                  (3 if command['command'] == 'GO' else 7), 'actual-fixed-command-attempt-required')
            boolean(command['writeReturned'])
            if command['bytesReturned'] is not None:
                integer(command['bytesReturned'], -(2 ** 63), 2 ** 63 - 1)
                check(command['writeReturned'], 'unknown-write-cannot-claim-actual-returned-count')
                if 0 <= command['bytesReturned'] <= command['requestedBytes']:
                    returned_total += command['bytesReturned']
        check(names in ([], ['GO'], ['FINISH'], ['GO', 'FINISH']), 'fixed-reader-command-order-required')
        check(child['privateStdinBytes'] == returned_total, 'actual-reader-control-byte-count-differs')
        check(not child['stdinCloseReturned'] or child['stdinCloseAttempted'], 'unknown-close-cannot-claim-return')
        check(not child['pipeCloseUncertain'] or child['stdinCloseAttempted'] and not child['stdinCloseReturned'],
              'uncertain-close-state-differs')
        if 'READ_HELD' in child['observedMarkers']:
            check(child['commands'] and child['commands'][0]['command'] == 'GO'
                  and child['commands'][0]['writeReturned'] is True
                  and child['commands'][0]['bytesReturned'] == 3, 'held-marker-requires-actual-complete-GO')
    return result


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


ALWAYS_FALSE = ('ordinaryTcpReuseQualified', 'lastClientStatusWriteQualified',
    'lastServerAckConsumptionQualified', 'actualNn20Qualified', 'fullAuthenticationQualified',
    'fullSourceNativeClosureQualified', 'fundingQualified', 'readerCredentialBoundaryQualified', 'applicationAcceptance')
INITIAL_FIELDS = ('schema', 'passed', 'stage', 'children', 'baseNormalConsumerObserved', 'overlapEvidenceObserved',
    'fourEstablishedMixedPeersAfterValidReadsObserved', 'allOwnedChildrenWaited', 'credentialStateRemoved',
    'forcedChildTerminationObserved', *ALWAYS_FALSE)
OPTIONAL_FIELDS = ('baseInputBefore', 'extraInputBefore', 'runtimeBefore', 'nonsecretConfiguration',
    'consumerClassesBefore', 'keytabMetadata', 'actualKdcPidOwnedSockets', 'actualServicePidOwnedSockets',
    'basePublicConsumer', 'baseClassOrigins', 'firstObservation', 'secondObservation', 'publicReaders',
    'phaseTiming', 'extraClassOrigins', 'allOwnedChildrenExitedZero', 'sanitizedServiceDiagnostics',
    'publicJavacDiagnostics', 'readerPrivateLogMetadata', 'runtimeAfter', 'baseInputAfter',
    'extraInputAfter', 'consumerClassesAfter', 'nnStartupTimeoutObservation')
SUCCESS_FIELDS = tuple(name for name in OPTIONAL_FIELDS if name != 'nnStartupTimeoutObservation')
FAILURE_FIELDS = ('failure', 'readerRetirementFailureType', 'retirementFailureType', 'diagnosticFailureType',
    'postcheckFailureType', 'stateRemovalFailureType', 'readerActualReapFailureType', 'readerObservationFailureType')


def canonical_uint64(value):
    check(isinstance(value, str) and re.fullmatch(r'[1-9][0-9]{0,19}', value) is not None
          and int(value) <= 18446744073709551615, 'canonical-positive-uint64-string-required')


def selected_endpoint(value):
    fields(value, ('local', 'remote', 'state', 'inode', 'pid', 'fd', 'fdCount'))
    for name in ('local', 'remote'):
        check(isinstance(value[name], str)
              and re.fullmatch(r'[0-9A-F]{8}:[0-9A-F]{4}', value[name]) is not None,
              'selected-numeric-ipv4-endpoint-required')
    check(value['state'] == '01', 'selected-peer-must-be-established')
    canonical_uint64(value['inode'])
    integer(value['pid'], 1)
    integer(value['fd'], 0)
    integer(value['fdCount'], 1, 1024)


def observation(value, children):
    fields(value, ('networkNamespaceId', 'sharedTable', 'peers'))
    canonical_uint64(value['networkNamespaceId'])
    fields(value['sharedTable'], ('sha256', 'bytes', 'rowCount'))
    check(sha_value(value['sharedTable']['sha256']), 'actual-shared-table-sha-required')
    integer(value['sharedTable']['bytes'], 1, 65536)
    integer(value['sharedTable']['rowCount'], 8, 512)
    check(isinstance(value['peers'], dict) and set(value['peers']) == set(ROLES), 'exact-four-selected-peer-roles-required')
    check('dn' in children and children['dn']['started'], 'selected-peers-require-actual-owned-DN')
    observed_pids = [children[role]['pid'] for role in ROLES if role in children and children[role]['started']]
    check(len(observed_pids) == len(set(observed_pids)) == 4
          and children['dn']['pid'] not in observed_pids, 'five-distinct-actual-census-owner-PIDs-required')
    clients, servers, tuples, selected_fds = set(), set(), set(), set()
    for role in ROLES:
        check(role in children and children[role]['started'], 'selected-peer-requires-actual-owned-reader')
        pair = value['peers'][role]
        fields(pair, ('client', 'dn'))
        for endpoint in pair.values():
            selected_endpoint(endpoint)
        client, dn = pair['client'], pair['dn']
        target = '0100007F:' + ('4DFE' if role.startswith('stock-') else '4E00')
        check(client['local'].startswith('0100007F:') and 1 <= int(client['local'].split(':')[1], 16) <= 65535
              and client['remote'] == target and dn['local'] == target
              and client['local'] == dn['remote'] and client['remote'] == dn['local'],
              'actual-loopback-reversed-expected-role-port-required')
        check(client['pid'] == children[role]['pid'] and dn['pid'] == children['dn']['pid'],
              'selected-endpoint-actual-owner-PID-reference-differs')
        clients.add(client['inode']); servers.add(dn['inode'])
        tuples.add((client['local'], client['remote']))
        for endpoint in (client, dn):
            identity = (endpoint['pid'], endpoint['fd'])
            check(identity not in selected_fds, 'selected-endpoint-descriptors-must-be-distinct')
            selected_fds.add(identity)
    check(len(clients) == len(servers) == len(tuples) == 4 and not clients & servers,
          'all-eight-distinct-PID-FD-owned-reversed-endpoints-required')
    check(len({value['peers'][role]['dn']['fdCount'] for role in ROLES}) == 1,
          'same-single-DN-FD-census-count-required')


def observations_stable(first, second):
    check(first['networkNamespaceId'] == second['networkNamespaceId'], 'same-network-namespace-between-captures-required')
    for role in ROLES:
        for name in ('client', 'dn'):
            a, b = first['peers'][role][name], second['peers'][role][name]
            check(all(a[key] == b[key] for key in ('local', 'remote', 'state', 'inode', 'pid', 'fd')),
                  'same-selected-endpoint-owner-descriptor-inode-and-tuple-required')


def phase_timing(value):
    fields(value, ('firstCensusMillis', 'secondCensusMillis', 'firstGoThroughFinishMillis',
                   'groupDeadlineMillis', 'perCensusDeadlineMillis', 'cacheExpiryMillis', 'dnKeepaliveMillis'))
    for name in ('firstCensusMillis', 'secondCensusMillis'):
        integer(value[name], 0, 999)
    integer(value['firstGoThroughFinishMillis'], 0, 1999)
    check(value['groupDeadlineMillis'] == 2000 and value['perCensusDeadlineMillis'] == 1000
          and value['cacheExpiryMillis'] == 3000 and value['dnKeepaliveMillis'] == 5000,
          'fixed-conservative-group-cache-and-keepalive-bounds-required')
    check(value['firstCensusMillis'] + value['secondCensusMillis'] <= value['firstGoThroughFinishMillis'] + 1,
          'phase-duration-containment-required')


def validate_runtime(value, cohort, h_cohort, h, expected):
    fields(value, INITIAL_FIELDS, OPTIONAL_FIELDS + FAILURE_FIELDS)
    bounded_tree(value)
    check(value['schema'] == 'prisena-four-peer-overlap-runtime-v1', 'overlap-runtime-schema-differs')
    check(value['stage'] in RUNTIME_STAGES, 'fixed-runtime-stage-required')
    for name in INITIAL_FIELDS:
        if name not in ('schema', 'stage', 'children'):
            boolean(value[name])
    check(all(value[name] is False for name in ALWAYS_FALSE), 'unqualified-boundaries-must-remain-false')
    children = child_records(value['children'])
    check(value['allOwnedChildrenWaited'] is all(not item['started'] or item['actualWaitReturned']
          for item in children.values()), 'actual-child-wait-summary-differs')
    forced = any(item['killSent'] or item.get('forcedTermination', False) for item in children.values())
    check(value['forcedChildTerminationObserved'] is forced, 'actual-forced-child-summary-differs')
    for name in FAILURE_FIELDS:
        if name not in value:
            continue
        if name == 'failure':
            fields(value[name], ('type', 'code'))
            identifier(value[name]['type'])
            identifier(value[name]['code'])
        else:
            identifier(value[name])
    if 'allOwnedChildrenExitedZero' in value:
        boolean(value['allOwnedChildrenExitedZero'])
        check(value['allOwnedChildrenExitedZero'] is all(item['started'] and item['actualWaitReturned']
              and item['exitCode'] == 0 for item in children.values()), 'actual-child-exit-summary-differs')
    if value['credentialStateRemoved']:
        check(value['allOwnedChildrenWaited'], 'private-state-removal-requires-all-actual-child-waits')
    if value['baseNormalConsumerObserved']:
        check('basePublicConsumer' in value, 'base-consumer-flag-requires-real-public-result')
    if not value['passed']:
        check(not value['fourEstablishedMixedPeersAfterValidReadsObserved'], 'failed-run-cannot-qualify-four-peers')
    h_facts, h_manifest, facts, manifest = expected
    for suffix in ('Before', 'After'):
        name = 'baseInput' + suffix
        if name in value:
            fields(value[name], ('manifestSha256', 'sourceFiles', 'inputCount', 'inputBytesIncludingManifest'))
            check(value[name] == {'manifestSha256':digest(h_manifest), 'sourceFiles':h_facts, 'inputCount':105,
                  'inputBytesIncludingManifest':5060179 + len(h_manifest)}, 'exact-H-input-receipt-required')
        name = 'extraInput' + suffix
        if name in value:
            fields(value[name], ('files', 'manifestSha256', 'bytesIncludingManifest'))
            check(value[name] == {'files':facts, 'manifestSha256':digest(manifest),
                  'bytesIncludingManifest':sum(item['bytes'] for item in facts.values()) + len(manifest)},
                  'extra-input-receipt-differs')
    if 'sanitizedServiceDiagnostics' in value or 'nnStartupTimeoutObservation' in value or value['passed']:
        h.validate_service_diagnostics(value, h_cohort)  # Exact immutable H diagnostic validator.
    for name in ('runtimeBefore', 'runtimeAfter'):
        if name in value:
            inherited_runtime(value[name], h_cohort)
    if 'nonsecretConfiguration' in value:
        check(isinstance(value['nonsecretConfiguration'], list) and len(value['nonsecretConfiguration']) <= 4,
              'fixed-nonsecret-profile-metadata-required')
        permitted = {'/state/fixture/krb5.conf', '/state/fixture/kdc.conf',
                     '/state/hdfs-conf/core-site.xml', '/state/hdfs-conf/hdfs-site.xml'}
        seen = set()
        for item in value['nonsecretConfiguration']:
            fields(item, ('path', 'sha256', 'bytes', 'mode'))
            check(item['path'] in permitted and item['path'] not in seen, 'only-fixed-nonsecret-profile-identities')
            seen.add(item['path'])
            file_fact({key:item[key] for key in ('sha256', 'bytes', 'mode')}, 65536, '0o600')
    if 'keytabMetadata' in value:
        check(isinstance(value['keytabMetadata'], dict) and set(value['keytabMetadata']) <= set(h_cohort['principals']),
              'fixed-fresh-keytab-role-metadata-required')
        for role, item in value['keytabMetadata'].items():
            fields(item, ('principal', 'nameType', 'enctype', 'keyBytes', 'kvno', 'entries', 'keyPayloadReadOrHashed', 'mode'))
            check(item['principal'] == h_cohort['principals'][role] and item['nameType'] == 1 and item['enctype'] == 20
                  and item['keyBytes'] == 32 and item['entries'] == 1 and item['keyPayloadReadOrHashed'] is False
                  and item['mode'] == '0o600', 'public-keytab-attributes-differ')
            integer(item['kvno'], 1, 2 ** 32 - 1)
    if 'actualKdcPidOwnedSockets' in value:
        rows = value['actualKdcPidOwnedSockets']
        proc_socket_rows(rows)
        check(len(rows) == 2 and {item['protocol'] for item in rows} == {'tcp', 'udp'}
              and all(item['local'] == '0100007F:' + format(61189, '04X')
                  and item['remote'] == '00000000:0000' and item['state'] ==
                  ('0A' if item['protocol'] == 'tcp' else '07') for item in rows),
              'actual-exact-PID-owned-KDC-listeners-required')
    if 'actualServicePidOwnedSockets' in value:
        check(isinstance(value['actualServicePidOwnedSockets'], dict)
              and set(value['actualServicePidOwnedSockets']) <= {'nn', 'dn'}, 'fixed-service-socket-role-map-required')
        for rows in value['actualServicePidOwnedSockets'].values():
            proc_socket_rows(rows)
    if 'baseClassOrigins' in value:
        check(value['baseClassOrigins'] == h_cohort['runtimeClasses'], 'actual-base-class-origins-differ')
    if 'extraClassOrigins' in value:
        check(value['extraClassOrigins'] == cohort['extraRuntimeClasses'], 'actual-extra-class-origins-differ')
    expected_classes = set(h_cohort['expectedConsumerClasses']) | set(cohort['expectedExtraClasses'])
    check(len(expected_classes) == 16, 'exact-sixteen-class-source-name-set-required')
    for name in ('consumerClassesBefore', 'consumerClassesAfter'):
        if name in value:
            check(isinstance(value[name], dict) and set(value[name]) == expected_classes, 'complete-real-compiled-class-set-required')
            for item in value[name].values():
                fields(item, ('sha256', 'bytes'))
                check(sha_value(item['sha256']), 'real-compiled-class-sha-required')
                integer(item['bytes'], 1, 262144)
    if 'publicReaders' in value:
        check(isinstance(value['publicReaders'], dict) and set(value['publicReaders']) <= set(ROLES),
              'only-fixed-public-reader-roles-allowed')
        for role, reader in value['publicReaders'].items():
            CONTRACTS.validate_leaf(reader, role, require_success=False)
    if 'basePublicConsumer' in value:
        base_public_result(value['basePublicConsumer'])
    if 'readerPrivateLogMetadata' in value:
        logs = value['readerPrivateLogMetadata']
        check(isinstance(logs, dict) and set(logs) <= set(ROLES), 'only-fixed-private-reader-log-roles')
        for streams in logs.values():
            fields(streams, ('stdout', 'stderr'))
            file_fact(streams['stdout'], 16384, '0o600')
            file_fact(streams['stderr'], 4194304, '0o600')
    if 'publicJavacDiagnostics' in value:
        compiler_receipt(value['publicJavacDiagnostics'])
    for name in ('firstObservation', 'secondObservation'):
        if name in value:
            observation(value[name], children)
    if 'secondObservation' in value:
        check('firstObservation' in value, 'second-capture-requires-first-capture')
        observations_stable(value['firstObservation'], value['secondObservation'])
    if 'phaseTiming' in value:
        phase_timing(value['phaseTiming'])
    if value['overlapEvidenceObserved']:
        check(all(name in value for name in ('firstObservation', 'secondObservation', 'phaseTiming')),
              'overlap-evidence-requires-both-captures-and-common-deadline')
    if not value['passed']:
        return
    check(set(SUCCESS_FIELDS) <= set(value) and not set(FAILURE_FIELDS) & set(value)
          and 'nnStartupTimeoutObservation' not in value, 'complete-normal-success-evidence-required')
    check(all(value[name] is True for name in ('baseNormalConsumerObserved', 'overlapEvidenceObserved',
          'fourEstablishedMixedPeersAfterValidReadsObserved', 'allOwnedChildrenWaited',
          'allOwnedChildrenExitedZero', 'credentialStateRemoved'))
          and not value['forcedChildTerminationObserved'], 'normal-children-peers-and-private-state-required')
    check(value['runtimeBefore'] == value['runtimeAfter']
          and value['consumerClassesBefore'] == value['consumerClassesAfter'], 'actual-runtime-class-stability-required')
    check(value['sanitizedServiceDiagnostics']['complete'] is True, 'completed-bounded-service-diagnostics-required')
    check(set(value['keytabMetadata']) == set(h_cohort['principals']) and len(value['nonsecretConfiguration']) == 4,
          'complete-finite-profile-keytab-observations-required')
    compiler = value['publicJavacDiagnostics']
    check(compiler['started'] is True and compiler['actualWaitReturned'] is True and compiler['exitCode'] == 0
          and compiler['exported'] is True and set(compiler['files']) == {'normal-javac.stdout', 'normal-javac.stderr'},
          'actual-waited-source-only-strict-compiler-required')
    for item in compiler['files'].values():
        check(item['bytes'] == 0 and item['sha256'] == digest(b''), 'strict-compiler-diagnostics-must-be-empty')
    check(set(children) == set(BASE_ROLES) | set(ROLES) and len(children) == 20,
          'all-twenty-actual-process-roles-required')
    check(all(item['started'] and item['actualWaitReturned'] and item['exitCode'] == 0
          and not item['timedOut'] and not item['killSent'] and not item.get('forcedTermination', False)
          for item in children.values()), 'actual-zero-waits-without-timeout-or-forced-retirement-required')
    check(children['nn'].get('observedMarkers') == ['PRISENA_NORMAL_NN_CREATE_RETURNED', 'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED']
          and children['dn'].get('observedMarkers') == ['PRISENA_NORMAL_DN_CREATE_RETURNED', 'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED']
          and children['nn']['normalStopPipeSent'] and children['dn']['normalStopPipeSent']
          and children['kdc'].get('normalStopSignalSent') is True,
          'actual-normal-service-markers-and-planned-KDC-stop-required')
    check(set(value['publicReaders']) == set(ROLES) and set(value['readerPrivateLogMetadata']) == set(ROLES),
          'all-four-actual-public-reader-results-and-log-identities-required')
    expected_commands = [
        {'command':'GO', 'attempted':True, 'requestedBytes':3, 'writeReturned':True, 'bytesReturned':3},
        {'command':'FINISH', 'attempted':True, 'requestedBytes':7, 'writeReturned':True, 'bytesReturned':7}]
    for role in ROLES:
        CONTRACTS.validate_leaf(value['publicReaders'][role], role, require_success=True)
        child = children[role]
        check(child['privateStdinBytes'] == 10 and child['commands'] == expected_commands
              and child['observedMarkers'] == ['READY', 'READ_HELD']
              and child['stdinCloseAttempted'] is True and child['stdinCloseReturned'] is True
              and child['pipeCloseUncertain'] is False, 'both-fixed-command-writes-EOF-and-markers-required')
    names = {value['publicReaders'][role]['firstBlockName'] for role in ROLES}
    check(len(names) == 1 and next(iter(names)), 'four-readers-must-witness-same-actual-first-block')
    for role, ports in (('nn', {19100, 19971}), ('dn', {19965, 19966, 19967, 19968, 19969})):
        rows = value['actualServicePidOwnedSockets'][role]
        listening = [row for row in rows if row['protocol'] in ('tcp', 'tcp6') and row['state'] == '0A']
        check(all(row['protocol'] == 'tcp' and row['local'].split(':')[0] == '0100007F' for row in listening)
              and {int(row['local'].split(':')[1], 16) for row in listening} == ports,
              'exact-inherited-PID-owned-loopback-service-listeners-required')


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
          'only-structured-overlap-result-and-source-only-compiler-output-allowed')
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
    baseline, extra, config = (output.with_name(output.name + suffix) for suffix in ('-h-input', '-overlap-input', '-docker-config'))
    check(all(not p.exists() and not p.is_symlink() for p in (baseline, extra, config)), 'fresh independent sibling paths required')
    before = collect(root, repository, normal, cohort, h_cohort, h, modules, server)
    h_contents, h_facts, h_manifest, contents, facts, manifest = before
    output.mkdir(mode=0o700)
    name = 'prisena-four-overlap-' + uuid.uuid4().hex[:12]
    cli = [str(docker), '--config', str(config), '--host', 'unix://' + str(socket)]
    environment = {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(output)}
    record = {'schema': 'prisena-four-peer-overlap-host-v1', 'passed': False,
        'scope': 'four established mixed peers after valid reads; no simultaneous active I/O or product acceptance',
        'startedAtUtc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
        'containerName': name, 'ownershipLabel': LABEL, 'dockerCli': str(docker),
        'dockerCliSha256': h.binary_sha(docker), 'dockerSocket': str(socket),
        'actualHostPythonFlags': {'isolated': sys.flags.isolated, 'dontWriteBytecode': sys.dont_write_bytecode},
        'hSourceBefore': h_facts, 'extraSourceBefore': facts,
        'hManifestSha256': digest(h_manifest), 'extraManifestSha256': digest(manifest),
        'containerCommandDispatched': False, 'cliChildren': [], 'cleanup': [],
        'overlapEvidenceObserved': False, 'fourEstablishedMixedPeersAfterValidReadsObserved': False,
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
        check(current == before and snapshot_equal(baseline, h_contents, h_facts, h_manifest)
              and snapshot_equal(extra, contents, facts, manifest), 'source changed before dispatch')
        arguments = ['run', '--name', name, '--pull', 'never', '--label', LABEL + '=' + name, '--user', '0:0',
            '--network', 'none', '--read-only', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
            '--tmpfs', '/state:rw,nosuid,nodev,noexec,size=384m,mode=700',
            '--tmpfs', '/tmp:rw,nosuid,nodev,size=128m,mode=1777', '--memory', '3g', '--cpus', '2', '--pids-limit', '512',
            '--ulimit', 'fsize=16777216:16777216', '--log-driver', 'json-file', '--log-opt', 'max-size=64k', '--log-opt', 'max-file=1',
            '--mount', 'type=bind,source=' + str(baseline) + ',target=/input,readonly',
            '--mount', 'type=bind,source=' + str(extra) + ',target=/overlap-input,readonly',
            '--mount', 'type=bind,source=' + str(output) + ',target=/owned-output',
            '--entrypoint', '/usr/bin/timeout', IMAGE, '--kill-after=10', '360',
            '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LANG=C', 'HOME=/tmp/overlap-controller-home',
            'PYTHONDONTWRITEBYTECODE=1', '/usr/bin/python3', '-I', '-B', '/overlap-input/fixture.py']
        record['commandArguments'] = arguments
        attempted = True
        record['containerCommandDispatched'] = True
        result = run(arguments, 400, 16384)
        record['containerResult'] = result
        value, fact = check_output(output, cohort, h_cohort, h, (h_facts, h_manifest, facts, manifest))
        record['fixtureReceipt'] = fact
        check(result['exitCode'] == 0 and value['passed'] is True, 'actual-finite-overlap-and-retirement-did-not-pass')
        record['overlapEvidenceObserved'] = True
    except BaseException as error:
        record['failureType'] = type(error).__name__
        if type(error) is RuntimeError or CODEC is not None and type(error) is CODEC.Refusal:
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
                record['normalContainerExit'] = bool(state['Status'] == 'exited' and not state['Running']
                    and not state['Paused'] and not state['Restarting'] and state['Pid'] == 0 and state['ExitCode'] == 0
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
            record['twoSnapshotsBeforeAfterEqual'] = snapshot_equal(baseline, h_contents, h_facts, h_manifest) and snapshot_equal(extra, contents, facts, manifest)
            record['dockerCliBeforeAfterEqual'] = h.binary_sha(docker) == record['dockerCliSha256']
        except BaseException as error:
            record['postcheckFailureType'] = type(error).__name__
        record['allOwnedCliChildrenWaited'] = all(not v['started'] or v['actualWaitReturned'] for v in record['cliChildren'])
        record['passed'] = bool(record['overlapEvidenceObserved'] and record['normalContainerExit'] and record['normalContainerWaitZero']
            and record['ownedCleanupSucceeded'] and record['ownedContainerAbsent'] and record['privateDockerConfigRemoved']
            and record['sourcesBeforeAfterEqual'] and record['twoSnapshotsBeforeAfterEqual']
            and record.get('dockerCliBeforeAfterEqual') is True and record['allOwnedCliChildrenWaited']
            and not any(v['killSent'] or v['timedOut'] for v in record['cliChildren'])
            and not any(item['action'] == 'stop' for item in record['cleanup'])
            and not any(name in record for name in ('failureType', 'cleanupFailureType',
                'configCleanupFailureType', 'postcheckFailureType')))
        record['fourEstablishedMixedPeersAfterValidReadsObserved'] = record['passed']
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        data = (json.dumps(record, indent=2) + '\n').encode()
        actual = output_files(output)
        check(len(data) <= 1048576 and sum(p.stat().st_size for p in actual.values()) + len(data) <= MAX_OUTPUT,
              'complete bounded host output required')
        with (output / 'controller.json').open('xb') as stream:
            os.fchmod(stream.fileno(), 0o600)
            stream.write(data)
    print(json.dumps({'output': str(output), 'passed': record['passed'],
                      'fourEstablishedMixedPeersAfterValidReadsObserved': record['fourEstablishedMixedPeersAfterValidReadsObserved']}))
    sys.exit(0 if record['passed'] else 1)


if __name__ == '__main__':
    main()
