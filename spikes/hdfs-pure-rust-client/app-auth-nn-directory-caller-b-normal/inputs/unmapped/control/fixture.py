#!/usr/bin/env python3
"""One owned checked-Host Rust/Hadoop interop fixture; no import-time operations.

The outer owner must bind this exact source, its explicit input snapshot, the
cached image and all producer/build receipts before dispatch. This draft is not
execution approval or a passing integration receipt.
"""
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import stat
import subprocess
import sys
import time
import types

INPUT = Path('/input')
STATE = Path('/state/fixture')
CONF = Path('/state/hdfs-conf')
CODE = Path('/tmp/pure-rust-server-code')
OUTPUT = Path('/owned-output')
IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
ORACLE_SHA = '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
REALM = 'PRISENA.DUAL.NORMAL'
MODULE_INPUTS = ('source-changes.json', 'parent-audit.json', 'controller.json', 'result.json',
                 'artifact-before.json', 'artifact-after.json',
                 'java.security.jgss-prototype.jar', 'jdk.security.jgss-prototype.jar')
SERVER_INPUTS = ('source-freeze.json', 'cohort.json', 'parent-audit.json', 'controller.json', 'result.json',
                 'artifact-before.json', 'artifact-after.json', 'receiver-only.jar', 'dual-listener.jar')
JAVA_SOURCES = tuple('service-src/prisena/fixture/' + name + '.java' for name in
                     ('NormalServiceControl', 'NormalNameNodeService', 'NormalDataNodeService'))
BASE_INPUTS = ('fixture.py', 'normal-cohort.json', 'configuration.py', 'reused/normal-helper.py',
               'oracle.parquet', 'rust-client') + JAVA_SOURCES
EXPECTED_INPUTS = frozenset(BASE_INPUTS + tuple('modules/' + n for n in MODULE_INPUTS)
                            + tuple('server/' + n for n in SERVER_INPUTS))
MAX_INPUT = 16777216
MAX_INPUT_TOTAL = 33554432
MAX_LOG = 16777216
MAX_LOG_TOTAL = 67108864
MAX_PUBLIC = 65536
MAX_RECEIPT = 1048576


class Refusal(Exception):
    def __init__(self, code):
        self.code = code
        super().__init__(code)


def check(condition, code):
    if not condition:
        raise Refusal(code)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def unique(pairs):
    value = {}
    for key, item in pairs:
        check(key not in value, 'duplicate-json-member')
        value[key] = item
    return value


def decoded(raw):
    return json.loads(raw.decode('utf-8'), object_pairs_hook=unique,
                      parse_constant=lambda _: (_ for _ in ()).throw(Refusal('nonfinite-json-number')))


def read_file(path, maximum, expected_mode=None):
    info = path.lstat()
    check(stat.S_ISREG(info.st_mode) and not path.is_symlink()
          and 0 <= info.st_size <= maximum, 'bounded-regular-file-required')
    if expected_mode is not None:
        check(stat.S_IMODE(info.st_mode) == expected_mode, 'file-mode-differs')
    with path.open('rb') as handle:
        raw = handle.read(maximum + 1)
    after = path.lstat()
    check(len(raw) == info.st_size <= maximum and info.st_dev == after.st_dev
          and info.st_ino == after.st_ino and info.st_size == after.st_size
          and info.st_mtime_ns == after.st_mtime_ns and info.st_mode == after.st_mode,
          'file-changed-during-read')
    return raw, {'sha256': sha(raw), 'bytes': len(raw), 'mode': oct(stat.S_IMODE(info.st_mode))}


def input_facts():
    raw, manifest_fact = read_file(INPUT/'input-manifest.json', 131072, 0o644)
    declared = decoded(raw)
    check(isinstance(declared, dict) and set(declared) == EXPECTED_INPUTS, 'exact-input-alias-set')
    actual, contents = {}, {}
    observed = set()
    for parent, dirs, files in os.walk(INPUT, followlinks=False):
        for name in dirs:
            check(not (Path(parent)/name).is_symlink(), 'input-directory-symlink')
        for name in files:
            observed.add((Path(parent)/name).relative_to(INPUT).as_posix())
    check(observed == EXPECTED_INPUTS | {'input-manifest.json'}, 'exact-snapshot-tree')
    total = 0
    for name in sorted(EXPECTED_INPUTS):
        expected = declared[name]
        check(isinstance(expected, dict) and set(expected) == {'sha256', 'bytes', 'mode'}
              and isinstance(expected['sha256'], str)
              and re.fullmatch('[0-9a-f]{64}', expected['sha256']) is not None
              and type(expected['bytes']) is int and 0 <= expected['bytes'] <= MAX_INPUT
              and expected['mode'] in ('0o644', '0o755'), 'input-manifest-fact-shape')
        body, fact = read_file(INPUT/name, MAX_INPUT, int(expected['mode'], 8))
        check(fact == expected, 'input-manifest-fact-differs')
        actual[name] = fact
        contents[name] = body
        total += len(body)
    check(total <= MAX_INPUT_TOTAL, 'input-total-byte-bound')
    check(actual['oracle.parquet']['bytes'] == 346300 and actual['oracle.parquet']['sha256'] == ORACLE_SHA,
          'frozen-independent-oracle')
    check(actual['rust-client']['mode'] == '0o755', 'rust-client-executable-mode')
    return contents, actual, manifest_fact


def source_admission(contents, facts):
    cohort = decoded(contents['normal-cohort.json'])
    check(cohort['schema'] == 'prisena-two-tcp-normal-cohort-v1'
          and cohort['image'] == IMAGE and (cohort['os'], cohort['architecture']) == ('linux', 'arm64')
          and cohort['realm'] == REALM, 'normal-server-cohort')
    check(cohort['resources'] == {'memoryBytes': 3221225472, 'cpus': 2, 'pids': 512,
          'stateTmpfsBytes': 402653184, 'tmpTmpfsBytes': 134217728,
          'outerSeconds': 360, 'killAfterSeconds': 10}, 'fixed-server-resources')
    for alias in ('configuration.py', 'reused/normal-helper.py') + JAVA_SOURCES:
        expected = cohort['repositoryInputs'][alias]
        check(facts[alias] == {k: expected[k] for k in ('sha256', 'bytes', 'mode')},
              'reused-source-cohort-differs')
    for prefix, field, names in (('modules/', 'moduleBuild', MODULE_INPUTS),
                                 ('server/', 'serverBuild', SERVER_INPUTS)):
        spec = cohort[field]
        check(spec['status'] == 'bound' and set(spec['files']) == set(names), 'producer-cohort-fields')
        for name in names:
            check(facts[prefix+name] == spec['files'][name], 'exact-producer-input-differs')
        parent = decoded(contents[prefix+'parent-audit.json'])
        controller = decoded(contents[prefix+'controller.json'])
        result = decoded(contents[prefix+'result.json'])
        controller_success = (controller['exitCode'] == 0 if prefix == 'modules/'
                              else controller['passed'] is True and controller['normalContainerExit'] is True)
        check(parent['passed'] is True and controller_success and result['passed'] is True
              and controller['sourceBeforeAfterEqual'] is True,
              'successful-producer-receipts-required')
        check(decoded(contents[prefix+'artifact-before.json']) == decoded(contents[prefix+'artifact-after.json']),
              'producer-artifact-before-after')
        for name in ('controller.json', 'result.json', 'artifact-before.json', 'artifact-after.json'):
            check(parent['receiptsSha256'][name] == facts[prefix+name]['sha256'], 'producer-receipt-binding')
        check(parent['ownedDockerWaitRemoveExplicitAbsence'] is True
              and controller['ownedCleanupSucceeded'] is True and controller['ownedContainerAbsent'] is True
              and controller['sourceBefore'] == controller['sourceAfter']
              and controller['image']['Id'] == IMAGE, 'producer-source-cleanup-image')
    server_parent = decoded(contents['server/parent-audit.json'])
    freeze = decoded(contents['server/source-freeze.json'])
    check(server_parent['sourceFreezeSha256'] == facts['server/source-freeze.json']['sha256']
          and server_parent['cohortSha256'] == facts['server/cohort.json']['sha256']
          and server_parent['sourceFiles'] == {n: v['sha256'] for n, v in freeze['files'].items()},
          'server-source-freeze-binding')
    compiler = decoded(contents['server/cohort.json'])
    check(compiler['classpath'] == cohort['hadoop']['classpath']
          and compiler['jarsSha256'] == cohort['hadoop']['jarsSha256'] and compiler['image'] == IMAGE,
          'compiler-runtime-cohort')
    check(len(cohort['hadoop']['classpath']) == len(set(cohort['hadoop']['classpath'])) == 328
          and set(cohort['hadoop']['classpath']) == set(cohort['hadoop']['jarsSha256']),
          'ordered-stock-classpath')
    check(cohort['principals'] == {'nn': 'nn/localhost@'+REALM, 'dn': 'dn/localhost@'+REALM,
          'HTTP': 'HTTP/localhost@'+REALM, 'coexist': 'coexist@'+REALM}, 'explicit-four-principals')
    return cohort


def imported(raw, name, path):
    module = types.ModuleType(name)
    module.__file__ = str(path)
    exec(compile(raw, str(path), 'exec', dont_inherit=True), module.__dict__)
    return module


def streamed_sha(path, maximum):
    info = path.stat()
    check(path.is_file() and 0 <= info.st_size <= maximum, 'runtime-file-bound')
    digest = hashlib.sha256()
    count = 0
    with path.open('rb') as handle:
        while True:
            part = handle.read(min(65536, maximum + 1 - count))
            if not part:
                break
            digest.update(part)
            count += len(part)
            check(count <= maximum, 'runtime-file-byte-bound')
    after = path.stat()
    check(count == info.st_size and (info.st_dev, info.st_ino, info.st_size, info.st_mtime_ns, info.st_mode)
          == (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns, after.st_mode),
          'runtime-file-changed-during-read')
    return {'sha256': digest.hexdigest(), 'bytes': count, 'resolved': str(path.resolve()),
            'mode': oct(stat.S_IMODE(info.st_mode))}


def runtime_facts(cohort):
    facts = {}
    for name, expected in cohort['tools'].items():
        current = streamed_sha(Path(name), 167772160)
        check(current['sha256'] == expected['sha256']
              and ('bytes' not in expected or current['bytes'] == expected['bytes'])
              and ('resolved' not in expected or current['resolved'] == expected['resolved']),
              'fixed-runtime-tool-differs')
        facts[name] = current
    for name in cohort['hadoop']['classpath']:
        path = Path(name)
        check(path.is_absolute() and name.startswith('/opt/hadoop/share/hadoop/')
              and path.suffix == '.jar' and not any(c in name for c in ':*\n\r'), 'stock-jar-path')
        current = streamed_sha(path, 67108864)
        check(current['sha256'] == cohort['hadoop']['jarsSha256'][name], 'stock-jar-sha-differs')
        facts[name] = current
    for name, expected in cohort['staticLibraryCandidates'].items():
        current = streamed_sha(Path(name), 16777216)
        check(current['sha256'] == expected, 'server-static-library-candidate-differs')
        facts[name] = current
    # These candidate identities do not claim complete dynamic runtime closure.
    # kinit is infrastructure-only and absent from the old normal tool inventory.
    # Its actual identity is exported for the outer owner to bind, never a Rust dependency.
    facts['/usr/bin/kinit'] = streamed_sha(Path('/usr/bin/kinit'), 1048576)
    return facts


class Children:
    def __init__(self, records):
        self.records = records
        self.live = []
        self.deadline = time.monotonic() + 300

    def log_bounds(self):
        total = 0
        for owned in self.live:
            for path in (owned['stdout'], owned['stderr']):
                if path.exists():
                    info = path.lstat()
                    check(stat.S_ISREG(info.st_mode) and not path.is_symlink() and info.st_size <= MAX_LOG,
                          'private-child-log-bound')
                    total += info.st_size
        check(total <= MAX_LOG_TOTAL, 'private-child-log-total-bound')

    def start(self, role, arguments, environment, private_input=None, service=False):
        check(re.fullmatch('[a-z][a-z0-9-]{0,31}', role) is not None
              and all(o['record']['role'] != role for o in self.live) and len(self.live) < 32,
              'fixed-unique-child-role')
        check(time.monotonic() < self.deadline, 'inner-normal-deadline')
        check(private_input is None or len(private_input) <= 1024, 'private-child-input-bound')
        record = {'role': role, 'pid': None, 'started': False, 'startMillis': None,
                  'actualWaitReturned': False, 'exitCode': None, 'elapsedMillis': None,
                  'normalStopAttempted': False, 'normalStopSignalSent': False,
                  'privateStdinBytes': 0, 'stdinClosed': False, 'timeoutObserved': False,
                  'termSent': False, 'killSent': False, 'stdoutBytes': None, 'stderrBytes': None,
                  'markers': [], 'retirementFailures': []}
        self.records.append(record)
        owned = {'process': None, 'record': record, 'stdout': STATE/(role+'.stdout'),
                 'stderr': STATE/(role+'.stderr'), 'service': service, 'startTime': time.monotonic(),
                 'markerOffset': 0, 'markerTail': b''}
        self.live.append(owned)
        with owned['stdout'].open('xb') as stdout, owned['stderr'].open('xb') as stderr:
            process = subprocess.Popen(arguments, env=environment, cwd=STATE,
                stdin=subprocess.PIPE if service or private_input is not None else subprocess.DEVNULL,
                stdout=stdout, stderr=stderr, start_new_session=True, bufsize=0)
            # Publish the actual owner before a subsequent pipe/write/metadata operation can fail.
            owned['process'] = process
            record.update(pid=process.pid, started=True,
                          startMillis=round((owned['startTime'] - self.deadline + 300) * 1000))
        if private_input is not None:
            check(process.stdin.write(private_input) == len(private_input), 'private-child-input-short-write')
            record['privateStdinBytes'] += len(private_input)
            process.stdin.close()
            record['stdinClosed'] = True
        return owned

    def settle(self, owned, code):
        record = owned['record']
        record.update(actualWaitReturned=True, exitCode=code,
                      elapsedMillis=round((time.monotonic() - owned['startTime']) * 1000))
        for stream in ('stdout', 'stderr'):
            path = owned[stream]
            info = path.lstat()
            check(stat.S_ISREG(info.st_mode) and not path.is_symlink(), 'private-child-log-kind')
            record[stream+'Bytes'] = info.st_size
        return code

    def wait(self, owned, seconds):
        check(owned['process'] is not None, 'actual-child-owner-required')
        end = min(time.monotonic()+seconds, self.deadline)
        while True:
            self.log_bounds()
            remaining = end - time.monotonic()
            if remaining <= 0:
                owned['record']['timeoutObserved'] = True
                raise Refusal('actual-child-wait-deadline')
            try:
                return self.settle(owned, owned['process'].wait(timeout=min(0.1, remaining)))
            except subprocess.TimeoutExpired:
                pass

    def marker(self, owned, expected, seconds):
        end = min(time.monotonic()+seconds, self.deadline)
        sought = expected.encode('ascii')
        while True:
            self.log_bounds()
            with owned['stdout'].open('rb') as handle:
                handle.seek(owned['markerOffset'])
                chunk = handle.read(4096)
            owned['markerOffset'] += len(chunk)
            whole = owned['markerTail'] + chunk
            lines = whole.split(b'\n')
            owned['markerTail'] = lines.pop()
            check(len(owned['markerTail']) <= 4096, 'service-control-line-bound')
            if any(line.rstrip(b'\r') == sought for line in lines):
                check(expected not in owned['record']['markers'], 'duplicate-service-control-marker')
                owned['record']['markers'].append(expected)
                return
            check(chunk or owned['process'].poll() is None, 'service-exited-before-marker')
            if time.monotonic() >= end:
                owned['record']['timeoutObserved'] = True
                raise Refusal('service-control-marker-deadline')
            time.sleep(0.02)

    def stop_service(self, owned, marker):
        record, process = owned['record'], owned['process']
        check(not record['normalStopAttempted'], 'normal-stop-already-attempted')
        record['normalStopAttempted'] = True
        check(process.stdin.write(b'STOP\n') == 5, 'normal-stop-short-write')
        record['privateStdinBytes'] += 5
        process.stdin.close()
        record['stdinClosed'] = True
        self.marker(owned, marker, 30)
        check(self.wait(owned, 30) == 0, 'normal-service-exit-refused')

    def retire_all(self):
        # Actual waits continue even after a log check or earlier cleanup operation failed.
        for owned in reversed(self.live):
            process, record = owned['process'], owned['record']
            if process is None:
                continue
            try:
                if not record['actualWaitReturned'] and process.poll() is None:
                    if owned['service'] and not record['normalStopAttempted']:
                        record['normalStopAttempted'] = True
                        try:
                            check(process.stdin.write(b'STOP\n') == 5, 'cleanup-stop-short-write')
                            record['privateStdinBytes'] += 5
                            process.stdin.close()
                            record['stdinClosed'] = True
                        except BaseException as error:
                            record['retirementFailures'].append(type(error).__name__)
                    if record['role'] == 'kdc' and not record['normalStopSignalSent']:
                        record['normalStopSignalSent'] = True
                        try:
                            os.killpg(process.pid, signal.SIGTERM)
                        except ProcessLookupError:
                            pass
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        record['timeoutObserved'] = True
                        record['termSent'] = True
                        try:
                            os.killpg(process.pid, signal.SIGTERM)
                        except ProcessLookupError:
                            pass
                        try:
                            process.wait(timeout=5)
                        except subprocess.TimeoutExpired:
                            record['killSent'] = True
                            try:
                                os.killpg(process.pid, signal.SIGKILL)
                            except ProcessLookupError:
                                pass
                if not record['actualWaitReturned']:
                    self.settle(owned, process.wait(timeout=5))
            except BaseException as error:
                record['retirementFailures'].append(type(error).__name__)
                # One independent direct final reap does not depend on diagnostic/marker success.
                try:
                    code = process.wait(timeout=5)
                    record.update(actualWaitReturned=True, exitCode=code,
                                  elapsedMillis=round((time.monotonic()-owned['startTime'])*1000))
                except BaseException as reap_error:
                    record['retirementFailures'].append(type(reap_error).__name__)
            finally:
                if process.stdin is not None and not process.stdin.closed:
                    try:
                        process.stdin.close()
                        record['stdinClosed'] = True
                    except BaseException as error:
                        record['retirementFailures'].append(type(error).__name__)


def java_arguments(cohort, role, main, heap):
    arguments = ['/opt/java/openjdk/bin/java', '-Xshare:off', '-Xms32m', '-Xmx'+heap,
        '-XX:ActiveProcessorCount=2', '-XX:+ExitOnOutOfMemoryError',
        '-XX:ErrorFile=/state/fixture/fatal-'+role+'.log',
        '-Djava.net.preferIPv4Stack=true', '-Djavax.security.auth.useSubjectCredsOnly=true',
        '-Dsun.security.jgss.native=false', '-Dsun.security.krb5.disableReferrals=true',
        '-Djava.security.krb5.conf=/state/fixture/krb5.conf', '-Dhadoop.log.dir=/state/fixture',
        '--add-modules', 'jdk.security.auth,jdk.security.jgss']
    paths = [str(CODE), str(CONF)]
    if role == 'dn':
        for module in ('java.security.jgss', 'jdk.security.jgss'):
            arguments += ['--patch-module', module+'=/input/modules/'+module+'-prototype.jar']
        paths += ['/input/server/dual-listener.jar', '/input/server/receiver-only.jar']
    return arguments + ['-classpath', ':'.join(paths + cohort['hadoop']['classpath']), main]


def class_facts():
    result = {}
    for path in CODE.rglob('*'):
        check(not path.is_symlink(), 'compiled-class-symlink')
        if path.is_file():
            raw, fact = read_file(path, 131072)
            check(raw[:4] == b'\xca\xfe\xba\xbe', 'compiled-java-class-magic')
            result[path.relative_to(CODE).as_posix()] = fact
    check(set(result) == {'prisena/fixture/'+name+'.class' for name in
          ('NormalServiceControl', 'NormalNameNodeService', 'NormalDataNodeService')},
          'only-three-server-wrapper-classes')
    return result


def public_rust_result(path, expected_passed):
    raw, fact = read_file(path, MAX_PUBLIC, 0o600)
    check(raw.count(b'\n') == 1 and raw.endswith(b'\n') and raw.strip() == raw[:-1]
          and b'\r' not in raw, 'rust-one-public-json-line')
    value = decoded(raw[:-1])
    if expected_passed is False:
        check(isinstance(value, dict) and set(value) == {'schema', 'passed', 'errorCode'},
              'rust-failure-public-fixed-fields')
        check(value['schema'] == 'prisena-app-auth-nn-directory-normal-v1'
              and value['passed'] is False and type(value['errorCode']) is str
              and value['errorCode'] in ('scope', 'account', 'authentication', 'namenode',
                                          'oracle', 'spending', 'retirement'),
              'rust-failure-public-fixed-value-types')
        return {'value': value, 'stdout': fact}
    check(expected_passed is True, 'rust-public-expected-outcome-required')
    fixed = {
        'schema': 'prisena-app-auth-nn-directory-normal-v1', 'passed': True,
        'callerClassificationRevision': 'b', 'selectedCallerKerberosOwnedCharged': True,
        'completeNativeKerberosClassificationAcceptance': False,
        'priorMacosCompleteWorkingProofInherited': False,
        'clientTarget': 'aarch64-unknown-linux-gnu', 'applicationAuthLeafUsed': True,
        'applicationNnLeafUsed': True, 'realOriginalOperationAccountUsed': True,
        'originalDeadlineUsed': True, 'selectedServices': 1,
        'allTicketAndSessionEnctypes20': True, 'nnMessageKeyEnctype': 20,
        'expectedEncryptionKeyBytes': 32, 'nnRequestedFlags': 62,
        'authConfSelected': True, 'checkApplicationRpcCalls': 0,
        'directoryApplicationRpcCalls': 2, 'directoryLiteralPathVerified': True,
        'entryLiteralPathVerified': True, 'entryCount': 1, 'entryFileBytes': 346300,
        'inspectedEntries': 1, 'streamOwnerReleased': True,
        'shutdownRequestedSuccessfully': True, 'kerberosLimitBytes': 16777216,
        'runtimeSelectedQuoteBytes': 2097152, 'workFutureSelectedQuoteBytes': 262144,
        'actualOwnedRootFutureCount': 1, 'operationReturnedToControlBaseline': True,
        'aggregateReturnedToOriginalBaseline': True, 'aggregateOriginalBaselineBytes': 0,
        'physicalAllocatorOrRssAcceptance': False, 'nativeApplicationAcceptance': False,
    }
    counters = {
        'keytabFileBytes': 46080, 'actualKdcExchanges': 8,
        'actualKdcSentBytes': 2097152, 'actualKdcReceivedBytes': 2097152,
        'kdcLogicalRequestBytes': 1048576, 'kdcLogicalReplyBytes': 1048576,
        'directoryFileId': 18446744073709551615,
        'directoryModifiedMillis': 18446744073709551615,
        'entryFileId': 18446744073709551615,
        'entryModifiedMillis': 18446744073709551615,
        'actualNnSentBytes': 4194304, 'actualNnReceivedBytes': 4194304,
        'admittedLogicalBytes': 1048576, 'deliveredLogicalBytes': 1048576,
        'nnPrivacyRecords': 8192, 'operationKerberosPeakBytes': 16777216,
        # Additional observed normal-case oracle, not a replacement for the real
        # account's distinct 16MiB Kerberos / 128MiB operation policy domains.
        'operationSelectedPeakBytes': 16777216,
        'concreteWorkFutureBytes': 262144,
    }
    dynamic = {'acceptorSubkeyObserved', 'entryPermission'}
    check(isinstance(value, dict) and set(value) == set(fixed) | set(counters) | dynamic,
          'rust-public-fixed-fields')
    check(all(type(value[name]) is type(expected) and value[name] == expected
              for name, expected in fixed.items()), 'rust-public-fixed-value-types')
    check(all(type(value[name]) is int and 0 < value[name] <= maximum
              for name, maximum in counters.items()), 'rust-public-counter-bounds')
    check(type(value['acceptorSubkeyObserved']) is bool
          and type(value['entryPermission']) is int and 0 <= value['entryPermission'] <= 4095,
          'rust-public-dynamic-value-types')
    check(value['keytabFileBytes'] >= 2
          and value['actualKdcSentBytes'] + value['actualKdcReceivedBytes']
              == value['kdcLogicalRequestBytes'] + value['kdcLogicalReplyBytes']
                 + 8 * value['actualKdcExchanges']
          and value['admittedLogicalBytes'] == value['deliveredLogicalBytes']
          and value['actualNnSentBytes'] + value['actualNnReceivedBytes'] <= 4194304,
          'rust-public-correlated-actual-counters')
    return {'value': value, 'stdout': fact,
            'requestedContextFlagsArePeerFlagsEvidence': False,
            'contextOrSocketReuseQualified': False,
            'nativeAllocatorRssOrJobAccountZeroQualified': False}


def fixed_failure(error):
    if isinstance(error, Refusal):
        return {'type': 'Refusal', 'code': error.code}
    # Messages, stack traces and dynamically populated exception fields stay private.
    return {'type': type(error).__name__ if type(error).__module__ == 'builtins' else 'ExternalFailure',
            'code': 'noncheck-exception'}


def main():
    os.umask(0o077)
    record = {'schema': 'prisena-app-auth-nn-directory-normal-hdfs-docker-runtime-v1', 'passed': False,
        'stage': 'input-admission', 'failure': None, 'cleanupFailures': [], 'children': [],
        'rustAuthenticationAndDirectoryObserved': False, 'javaSeederOnly': True,
        'rustPublic': None, 'rustFailureCode': None,
        'allOwnedChildrenWaited': False, 'allOwnedChildrenExitZero': False,
        'forcedChildTerminationObserved': False, 'privateStateRemoved': False,
        'privateCodeRemoved': False, 'privateConfigurationRemoved': False,
        'sourceBeforeAfterEqual': False, 'runtimeBeforeAfterEqual': False,
        'classesBeforeAfterEqual': False, 'applicationAcceptance': False,
        'macosRuntimeAcceptance': False, 'hostReaderBoundaryAcceptance': False,
        'actualPythonFlags': {'isolated': sys.flags.isolated, 'dontWriteBytecode': sys.dont_write_bytecode}}
    children = None
    contents = facts = manifest = cohort = before = compiled = None
    state_owned = conf_owned = code_owned = output_admitted = False
    try:
        check(sys.flags.isolated == 1 and sys.dont_write_bytecode is True and len(sys.argv) == 1,
              'isolated-no-bytecode-no-argument-invocation')
        check(OUTPUT.is_dir() and not OUTPUT.is_symlink() and not list(OUTPUT.iterdir()),
              'fresh-owned-output-required')
        output_admitted = True
        contents, facts, manifest = input_facts()
        record['inputBefore'] = facts
        record['manifestBefore'] = manifest
        cohort = source_admission(contents, facts)
        before = runtime_facts(cohort)
        record['runtimeBefore'] = before
        configuration = imported(contents['configuration.py'], '_prisena_pure_rust_configuration', INPUT/'configuration.py')
        helper = imported(contents['reused/normal-helper.py'], '_prisena_pure_rust_normal_helpers', INPUT/'reused/normal-helper.py')
        check(all(not path.exists() and not path.is_symlink() for path in (STATE, CONF, CODE)),
              'fresh-private-directories-required')
        STATE.mkdir(mode=0o700)
        state_owned = True
        CODE.mkdir(mode=0o700)
        code_owned = True
        children = Children(record['children'])
        record['stage'] = 'private-configuration'
        conf_owned = True  # Reserve the exact fresh name before the generator can partially create it.
        generated = configuration.prepare(secrets.token_hex(32))
        record['nonsecretConfiguration'] = [v for v in generated if Path(v['path']).name in
            ('krb5.conf', 'kdc.conf', 'core-site.xml', 'hdfs-site.xml')]
        check(configuration.REALM == REALM, 'configuration-realm')
        native = dict(cohort['nativeEnvironment'])
        java_environment = {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': '/state/fixture/empty-home'}
        record['stage'] = 'three-server-wrapper-compile'
        empty = STATE/'empty-source'
        empty.mkdir(mode=0o700)
        compiler = children.start('server-javac', ['/opt/java/openjdk/bin/javac', '-J-Xmx384m',
            '--release', '17', '-encoding', 'UTF-8', '-g:source,lines', '-proc:none', '-implicit:none',
            '-Xlint:all', '-Werror', '-sourcepath', str(empty), '-classpath', ':'.join(cohort['hadoop']['classpath']),
            '-d', str(CODE), *[str(INPUT/name) for name in JAVA_SOURCES]], java_environment)
        check(children.wait(compiler, 40) == 0 and compiler['record']['stdoutBytes'] == 0
              and compiler['record']['stderrBytes'] == 0, 'three-server-wrapper-compile-refused')
        compiled = class_facts()
        record['classesBefore'] = compiled
        record['stage'] = 'private-kdc-database'
        master = secrets.token_hex(32).encode('ascii')
        database = children.start('database-create', ['/usr/sbin/kdb5_util', '-r', REALM,
            '-d', str(STATE/'principal'), '-k', 'aes256-cts-hmac-sha384-192', '-sf', str(STATE/'stash'),
            'create', '-s'], native, master+b'\n'+master+b'\n')
        del master
        check(children.wait(database, 10) == 0, 'private-kdc-database-refused')
        for role, principal in cohort['principals'].items():
            base = ['/usr/sbin/kadmin.local', '-r', REALM, '-p', 'fixture-admin@'+REALM,
                    '-d', str(STATE/'principal')]
            creator = children.start(role.lower()+'-add', base + ['addprinc', '-randkey', '-e',
                'aes256-cts-hmac-sha384-192:normal', '+requires_preauth', '-allow_forwardable',
                '-allow_proxiable', principal], native)
            check(children.wait(creator, 10) == 0, 'explicit-principal-create-refused')
            extractor = children.start(role.lower()+'-export', base + ['ktadd', '-k', str(STATE/(role+'.keytab')),
                '-norandkey', principal], native)
            check(children.wait(extractor, 10) == 0, 'explicit-keytab-export-refused')
            metadata = helper.keytab_metadata(STATE/(role+'.keytab'), principal)
            check(metadata['entries'] == 1 and metadata['kvno'] == 1 and metadata['enctype'] == 20
                  and metadata['keyBytes'] == 32 and metadata['mode'] == '0o600',
                  'fresh-one-entry-kvno1-enctype20-keytab')
            record.setdefault('keytabMetadata', {})[role] = metadata
        record['stage'] = 'private-tls-store'
        tls = children.start('tls-keytool', ['/opt/java/openjdk/bin/keytool', '-genkeypair', '-alias', 'localhost',
            '-dname', 'CN=localhost', '-ext', 'SAN=dns:localhost,ip:127.0.0.1', '-keyalg', 'RSA', '-keysize', '2048',
            '-validity', '7', '-storetype', 'PKCS12', '-keystore', str(STATE/'localhost.p12'),
            '-storepass:file', str(STATE/'tls-password'), '-keypass:file', str(STATE/'tls-password'), '-noprompt'],
            java_environment)
        check(children.wait(tls, 20) == 0, 'private-tls-store-refused')
        record['stage'] = 'normal-kdc-start'
        kdc = children.start('kdc', ['/usr/sbin/krb5kdc', '-n', '-r', REALM, '-d', str(STATE/'principal')], native)
        record['kdcPidOwnedSockets'] = helper.kdc_ready(kdc)
        record['stage'] = 'one-nn-format'
        formatter = children.start('nn-format', java_arguments(cohort, 'format',
            'org.apache.hadoop.hdfs.server.namenode.NameNode', '384m') + ['-format', '-force', '-nonInteractive'],
            java_environment)
        check(children.wait(formatter, 40) == 0, 'one-nn-format-refused')
        record['stage'] = 'normal-nn-start'
        nn = children.start('nn', java_arguments(cohort, 'nn', 'prisena.fixture.NormalNameNodeService', '384m'),
                            java_environment, service=True)
        children.marker(nn, 'PRISENA_NORMAL_NN_CREATE_RETURNED', 40)
        record['stage'] = 'normal-dn-start'
        dn = children.start('dn', java_arguments(cohort, 'dn', 'prisena.fixture.NormalDataNodeService', '512m'),
                            java_environment, service=True)
        children.marker(dn, 'PRISENA_NORMAL_DN_CREATE_RETURNED', 40)
        for role, owner, ports in (('nn', nn, {19100, 19971}), ('dn', dn, {19965, 19966, 19967, 19968, 19969})):
            rows = helper.bound_sockets(owner['process'].pid)
            listening = [v for v in rows if v['protocol'] in ('tcp', 'tcp6') and v['state'] == '0A']
            check(len(listening) == len(ports) and all(v['protocol'] == 'tcp'
                  and v['local'].split(':')[0] == '0100007F' for v in listening)
                  and {int(v['local'].split(':')[1], 16) for v in listening} == ports,
                  'exact-pid-owned-loopback-service-listeners')
            record.setdefault('servicePidOwnedListeners', {})[role] = listening
        record['stage'] = 'seeder-infrastructure-kinit'
        seed_environment = dict(native)
        seed_environment['KRB5CCNAME'] = 'FILE:/state/fixture/seeder-ccache'
        seed_java_environment = dict(java_environment)
        seed_java_environment['KRB5CCNAME'] = seed_environment['KRB5CCNAME']
        seed_java_environment['KRB5_CONFIG'] = native['KRB5_CONFIG']
        seeder_login = children.start('seeder-kinit', ['/usr/bin/kinit', '-k', '-t', str(STATE/'coexist.keytab'),
            '-c', seed_environment['KRB5CCNAME'], cohort['principals']['coexist']], seed_environment)
        check(children.wait(seeder_login, 10) == 0, 'infrastructure-seeder-kinit-refused')
        record['stage'] = 'positive-nn-safemode-wait'
        admin = children.start('seeder-ready', java_arguments(cohort, 'seeder-ready',
            'org.apache.hadoop.hdfs.tools.DFSAdmin', '128m') + ['-conf', str(CONF/'core-site.xml'),
            '-conf', str(CONF/'hdfs-site.xml'),
            '-Dfs.hdfs.impl=org.apache.hadoop.hdfs.DistributedFileSystem',
            '-Dfs.file.impl=org.apache.hadoop.fs.LocalFileSystem', '-safemode', 'wait'], seed_java_environment)
        check(children.wait(admin, 30) == 0, 'positive-safemode-wait-refused')
        record['stage'] = 'one-owned-oracle-seed'
        shell = java_arguments(cohort, 'seeder', 'org.apache.hadoop.fs.FsShell', '128m')
        conf_args = ['-conf', str(CONF/'core-site.xml'), '-conf', str(CONF/'hdfs-site.xml'),
            '-Dfs.hdfs.impl=org.apache.hadoop.hdfs.DistributedFileSystem',
            '-Dfs.file.impl=org.apache.hadoop.fs.LocalFileSystem']
        mkdir = children.start('seeder-mkdir', shell + conf_args + ['-mkdir', '/fixture'], seed_java_environment)
        check(children.wait(mkdir, 15) == 0, 'one-owned-parent-create-refused')
        put = children.start('seeder-put', shell + conf_args + ['-put', '/input/oracle.parquet', '/fixture/pure-rust.parquet'],
                             seed_java_environment)
        check(children.wait(put, 30) == 0, 'one-owned-oracle-put-refused')
        cache_info = (STATE/'seeder-ccache').lstat()
        check(stat.S_ISREG(cache_info.st_mode) and not (STATE/'seeder-ccache').is_symlink()
              and stat.S_IMODE(cache_info.st_mode) == 0o600 and 0 < cache_info.st_size <= 65536,
              'private-seeder-cache-required')
        (STATE/'seeder-ccache').unlink()
        record['seederCacheRemovedAfterActualWait'] = True
        record['stage'] = 'pure-rust-authentication-directory'
        rust = children.start('rust-client', ['/input/rust-client', '--keytab', '/state/fixture/coexist.keytab',
            '--directory', '/fixture'],
            {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': '/state/fixture/empty-home'})
        rust_exit = children.wait(rust, 60)
        check(rust['record']['stderrBytes'] == 0, 'pure-rust-client-stderr-not-empty')
        check(rust_exit in (0, 1), 'pure-rust-client-exit-refused')
        record['rustPublic'] = public_rust_result(rust['stdout'], rust_exit == 0)
        if rust_exit == 1:
            record['rustFailureCode'] = record['rustPublic']['value']['errorCode']
            raise Refusal('pure-rust-client-reported-failure')
        record['rustAuthenticationAndDirectoryObserved'] = True
        record['stage'] = 'normal-dn-stop'
        children.stop_service(dn, 'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED')
        record['stage'] = 'normal-nn-stop-join'
        children.stop_service(nn, 'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED')
        record['stage'] = 'planned-kdc-stop'
        kdc['record']['normalStopSignalSent'] = True
        os.killpg(kdc['process'].pid, signal.SIGTERM)
        check(children.wait(kdc, 10) == 0, 'planned-kdc-stop-exit-refused')
        record['stage'] = 'normal-positive-observed'
    except BaseException as error:
        record['failure'] = fixed_failure(error)
    finally:
        if children is not None:
            children.retire_all()
            actual = [v for v in record['children'] if v['started']]
            record['allOwnedChildrenWaited'] = all(v['actualWaitReturned'] for v in actual)
            record['allOwnedChildrenExitZero'] = all(v['actualWaitReturned'] and v['exitCode'] == 0 for v in actual)
            record['forcedChildTerminationObserved'] = any(v['termSent'] or v['killSent'] for v in actual)
        else:
            record['allOwnedChildrenWaited'] = True
            record['allOwnedChildrenExitZero'] = True
        for operation, flag in ((lambda: input_facts(), 'source'),
                                (lambda: runtime_facts(cohort), 'runtime'),
                                (class_facts, 'classes')):
            if {'source': facts, 'runtime': before, 'classes': compiled}[flag] is None:
                continue
            try:
                after = operation()
                if flag == 'source':
                    record['inputAfter'], record['manifestAfter'] = after[1], after[2]
                    record['sourceBeforeAfterEqual'] = after[1] == facts and after[2] == manifest
                    check(record['sourceBeforeAfterEqual'], 'source-after-differs')
                elif flag == 'runtime':
                    record['runtimeAfter'] = after
                    record['runtimeBeforeAfterEqual'] = after == before
                    check(record['runtimeBeforeAfterEqual'], 'runtime-after-differs')
                else:
                    record['classesAfter'] = after
                    record['classesBeforeAfterEqual'] = after == compiled
                    check(record['classesBeforeAfterEqual'], 'classes-after-differs')
            except BaseException as error:
                record['cleanupFailures'].append({'operation': flag+'-postcheck', **fixed_failure(error)})
        # Preserve private artifacts if any actual child could still use them.
        if record['allOwnedChildrenWaited']:
            for path, owned, field in ((CONF, conf_owned, 'privateConfigurationRemoved'),
                                       (CODE, code_owned, 'privateCodeRemoved'),
                                       (STATE, state_owned, 'privateStateRemoved')):
                if not owned:
                    continue
                try:
                    check(path.is_dir() and not path.is_symlink(), 'owned-private-directory-kind')
                    shutil.rmtree(path)
                    record[field] = not path.exists() and not path.is_symlink()
                    check(record[field], 'owned-private-directory-removal')
                except BaseException as error:
                    record['cleanupFailures'].append({'operation': field, **fixed_failure(error)})
        record['seederCommandCounts'] = {role: sum(v['role'] == role and v['started']
            for v in record['children']) for role in
            ('seeder-kinit', 'seeder-ready', 'seeder-mkdir', 'seeder-put')}
        record['passed'] = bool(record['failure'] is None and not record['cleanupFailures']
            and record['rustAuthenticationAndDirectoryObserved'] and record['allOwnedChildrenWaited']
            and record['allOwnedChildrenExitZero'] and not record['forcedChildTerminationObserved']
            and record['privateStateRemoved'] and record['privateCodeRemoved'] and record['privateConfigurationRemoved']
            and record['sourceBeforeAfterEqual'] and record['runtimeBeforeAfterEqual'] and record['classesBeforeAfterEqual']
            and all(not v['retirementFailures'] and not v['timeoutObserved'] for v in record['children'])
            and all(count == 1 for count in record['seederCommandCounts'].values()))
        raw = (json.dumps(record, separators=(',', ':'), ensure_ascii=True)+'\n').encode('ascii')
        check(len(raw) <= MAX_RECEIPT, 'sanitized-runtime-receipt-byte-bound')
        if output_admitted:
            with (OUTPUT/'fixture-result.json').open('xb') as handle:
                handle.write(raw)
            (OUTPUT/'fixture-result.json').chmod(0o600)
    print(json.dumps({'passed': record['passed'],
                      'rustAuthenticationAndDirectoryObserved': record['rustAuthenticationAndDirectoryObserved']}))
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
