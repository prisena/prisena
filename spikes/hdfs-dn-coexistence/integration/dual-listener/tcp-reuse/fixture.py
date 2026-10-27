#!/usr/bin/env python3
"""Excluded finite fixture: one normal stock-TCP reuse observation.

No import-time filesystem, credential, subprocess or network operation. Never
invoke H.main, alter H globals, or replace H's exact /input snapshot. Frozen
source bindings and cohort checks precede private state. This fixture grants
no application HDFS acceptance or full authentication closure.
"""
import sys
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import stat
import subprocess
import time
import types

BASE = Path('/input')
EXTRA = Path('/reuse-input')
OUTPUT = Path('/owned-output')
BASE_DRIVER_SHA256 = '69613bd499347b37d6140c10625ab41f420aa7e2b5d9668b888092108d4b805f'
BASE_COHORT_SHA256 = 'bf7316112f5d1476f13b1ba150095f07a27865b21e302f976e6076b7ea08eb13'
BASE_MANIFEST_SHA256 = 'b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c'
EXTRA_COHORT_SHA256 = '61a0d88e86ab44c59d3be358af54cb58b03570905e6f5dc07ebee35cecfc5cfa'
READER_MAIN = 'prisena.fixture.OrdinaryTcpReuse'
LAYOUT_MAIN = 'prisena.fixture.TcpReadTraceLayout'
FILE = '/prisena-tests/coexistence-owned/proof.parquet'
TRACE = Path('/state/fixture/ordinary-tcp-reuse.trace')
LOG_PROPERTIES = Path('/state/fixture/reuse-log4j.properties')
FIRST = 'FIRST_READ_RETURNED'
SECOND = 'SECOND_READ_RETURNED'
CLIENT_PREFIX = 'DFSClient_prisena_tcp_reuse_v1_'
MAX_INPUT = 8388608

# Source-bound properties, with no asynchronous/remote appender or watcher.
# The original root diagnostics remain private. Only clienttrace reaches Layout.
LOGGING_PROPERTIES = '''log4j.rootLogger=INFO,PRIVATE_STDERR
log4j.appender.PRIVATE_STDERR=org.apache.log4j.ConsoleAppender
log4j.appender.PRIVATE_STDERR.Target=System.err
log4j.appender.PRIVATE_STDERR.layout=org.apache.log4j.PatternLayout
log4j.appender.PRIVATE_STDERR.layout.ConversionPattern=%p %c: %m%n
log4j.logger.org.apache.hadoop.hdfs.server.datanode.DataNode.clienttrace=DEBUG,REUSE
log4j.additivity.org.apache.hadoop.hdfs.server.datanode.DataNode.clienttrace=false
log4j.appender.REUSE=org.apache.log4j.FileAppender
log4j.appender.REUSE.File=/state/fixture/ordinary-tcp-reuse.trace
log4j.appender.REUSE.Append=false
log4j.appender.REUSE.BufferedIO=false
log4j.appender.REUSE.ImmediateFlush=true
log4j.appender.REUSE.Encoding=UTF-8
log4j.appender.REUSE.layout=prisena.fixture.TcpReadTraceLayout
'''


class Refusal(Exception):
    pass


def check(value, code):
    if not value:
        raise Refusal(code)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def unique(pairs):
    result = {}
    for key, value in pairs:
        check(key not in result, 'duplicate-json-field')
        result[key] = value
    return result


def json_bytes(raw):
    return json.loads(raw, object_pairs_hook=unique)


def read_file(path, maximum, mode=None):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input-parent-symlink')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink()
          and before.st_size <= maximum, 'bounded-regular-file-required')
    if mode is not None:
        check(stat.S_IMODE(before.st_mode) == mode, 'file-mode-differs')
    with path.open('rb') as stream:
        raw = stream.read(maximum + 1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_mode,
                              item.st_size, item.st_mtime_ns, item.st_ctime_ns)
    check(len(raw) == before.st_size and identity(before) == identity(after),
          'file-changed-during-read')
    return raw, {'sha256':sha(raw), 'bytes':len(raw),
                 'mode':oct(stat.S_IMODE(before.st_mode))}


def canonical(name):
    value = Path(name)
    check(name and not value.is_absolute() and value.as_posix() == name
          and all(part not in ('.', '..') for part in value.parts), 'canonical-extra-name')
    return value


def extra_inputs():
    # This is the first gate. Missing bindings refuse before private state,
    # H definitions, compilation, authentication or child launch.
    check(re.fullmatch('[0-9a-f]{64}', EXTRA_COHORT_SHA256) is not None,
          'unbound-extra-cohort-refused')
    raw, _ = read_file(EXTRA/'cohort.json', 262144, 0o644)
    check(sha(raw) == EXTRA_COHORT_SHA256, 'reviewed-extra-cohort-hash')
    cohort = json_bytes(raw)
    check(cohort['schema'] == 'prisena-ordinary-tcp-reuse-cohort-v1'
          and cohort['status'] == 'bound-for-independent-review'
          and cohort['baseDriverSha256'] == BASE_DRIVER_SHA256
          and cohort['baseCohortSha256'] == BASE_COHORT_SHA256
          and cohort['baseManifestSha256'] == BASE_MANIFEST_SHA256,
          'extra-base-cohort-binding')
    check(cohort['resources'] == {'memoryBytes':3221225472, 'cpus':2, 'pids':512,
          'stateTmpfsBytes':402653184, 'tmpTmpfsBytes':134217728,
          'outerSeconds':360, 'killAfterSeconds':10}, 'unchanged-runtime-caps')
    check(cohort['compilerHome'] == {'path':'/state/fixture/compiler-home',
          'mode':'0o700', 'fresh':True, 'secret':False}, 'fresh-private-compiler-home-policy')
    check(cohort['phasePolicy'] == {'firstMarkerSeconds':30, 'perObservationSeconds':1,
          'firstToSecondObservationSeconds':2, 'maxFdEntries':1024,
          'maxFdLinkChars':4096, 'maxProcTcpBytes':65536, 'maxTraceBytes':16384,
          'maxTraceLineBytes':2048, 'maxTargetRows':2}, 'fixed-observation-policy')
    # Defaults must be backed by exact official source/constant inventory, never
    # inferred from a version string or enlarged to make this observation pass.
    check(cohort['stockCache']['sourceBound'] is True
          and type(cohort['stockCache']['expiryMs']) is int
          and cohort['stockCache']['expiryMs'] == 3000
          and type(cohort['stockCache']['capacity']) is int
          and cohort['stockCache']['capacity'] == 16
          and cohort['stockCache']['configurationChanged'] is False
          and cohort['dnKeepaliveMs'] == 5000, 'frozen-cache-source-facts-required')
    manifest_raw, _ = read_file(EXTRA/'input-manifest.json', 131072, 0o644)
    manifest = json_bytes(manifest_raw)
    check(not set(cohort['repositoryInputs']) & {'fixture.py','run_fixture.py','cohort.json'},
          'driver-cohort-hash-cycle-refused')
    names = set(cohort['repositoryInputs']) | {'fixture.py', 'run_fixture.py', 'cohort.json'}
    check(set(manifest) == names and len(names) <= 128, 'exact-extra-input-set')
    actual = set()
    for path in EXTRA.rglob('*'):
        check(not path.is_symlink(), 'extra-snapshot-symlink')
        if path.is_file(): actual.add(str(path.relative_to(EXTRA)))
    check(actual == names | {'input-manifest.json'}, 'unexpected-extra-input')
    facts = {}
    for name in names:
        canonical(name)
        _, facts[name] = read_file(EXTRA/name, 2097152)
        check(facts[name] == manifest[name] and facts[name]['mode'] in ('0o644', '0o755'),
              'extra-input-hash-size-mode')
    check(all(facts[name] == {key:expected[key] for key in ('sha256','bytes','mode')}
              for name, expected in cohort['repositoryInputs'].items()),
          'reviewed-extra-source-differs')
    check(sha(LOGGING_PROPERTIES.encode()) == cohort['loggingProperties']['sha256'],
          'reviewed-logging-properties-differ')
    return cohort, {'files':facts, 'manifestSha256':sha(manifest_raw),
                    'bytesIncludingManifest':sum(v['bytes'] for v in facts.values())+len(manifest_raw)}


def load_base():
    raw, _ = read_file(BASE/'fixture.py', 65536, 0o644)
    check(sha(raw) == BASE_DRIVER_SHA256, 'reviewed-H-driver-hash')
    module = types.ModuleType('_prisena_immutable_H_definitions')
    module.__file__ = str(BASE/'fixture.py')
    exec(compile(raw, module.__file__, 'exec', dont_inherit=True), module.__dict__)
    # __name__ is not __main__. No H.main and no write to module globals.
    return module


class Probe:
    """A real PIPE child, distinct from H's STOP-controlled service owners."""
    def __init__(self, children, state):
        self.children = children
        self.state = state
        self.owner = None
        self.phase = 0
        self.attempted = set()

    def start(self, arguments, environment):
        check(self.owner is None, 'one-probe-child-required')
        record = {'role':'tcp-reader', 'started':False, 'actualWaitReturned':False,
                  'exitCode':None, 'timedOut':False, 'killSent':False,
                  'normalStopPipeSent':False, 'privateStdinBytes':0,
                  'probeCommands':[], 'observedMarkers':[]}
        self.owner = {'process':None, 'record':record,
            'stdout':self.state/'tcp-reader.stdout', 'stderr':self.state/'tcp-reader.stderr',
            'service':False, 'markerOffset':0, 'markerTail':b'', 'stdinCloseAttempted':False}
        # Register ownership before Popen and retain its result before any
        # fallible post-creation setup. No service flag flip or inherited STOP.
        self.children.records.append(record)
        # H.retire_all retries an unclosed stdin at its end. This independent
        # owner is deliberately absent from H.live, so uncertain pipe close
        # cannot be retried by another cleanup layer. Its actual wait still
        # belongs to the combined records and must precede service retirement.
        with self.owner['stdout'].open('xb') as out, self.owner['stderr'].open('xb') as err:
            process = subprocess.Popen(arguments, env=environment, cwd=self.state,
                stdin=subprocess.PIPE, stdout=out, stderr=err,
                start_new_session=True, bufsize=0)
            self.owner['process'] = process
            record.update(started=True, pid=process.pid, processGroup=process.pid)
        return self.owner

    def marker(self, expected, deadline):
        polls = 0
        while True:
            polls += 1
            check(polls <= 6000, 'probe-marker-poll-limit')
            check(time.monotonic() < deadline, 'probe-phase-marker-deadline')
            self.children.bounds()
            owner = self.owner
            with owner['stdout'].open('rb') as stream:
                stream.seek(owner['markerOffset'])
                raw = stream.read(8192)
            owner['markerOffset'] += len(raw)
            lines = (owner['markerTail']+raw).split(b'\n')
            owner['markerTail'] = lines.pop()
            check(len(owner['markerTail']) <= 4096, 'probe-output-line-bound')
            for line in lines:
                if line == expected.encode('ascii'):
                    check((expected, self.phase) in ((FIRST, 0), (SECOND, 1)),
                          'probe-marker-phase-order')
                    self.phase += 1
                    owner['record']['observedMarkers'].append(expected)
                    return
            check(owner['process'].poll() is None, 'probe-exited-before-phase-marker')
            time.sleep(0.005)

    def release(self, command):
        check(command in ('CONTINUE', 'FINISH'), 'fixed-probe-command-required')
        required_phase = 1 if command == 'CONTINUE' else 2
        check(self.phase == required_phase and command not in self.attempted,
              'probe-command-phase-or-retry-refused')
        self.attempted.add(command)  # Unknown partial sends are never repeated.
        event = {'command':command, 'attempted':True, 'writeReturned':False,
                 'stdinCloseAttempted':False, 'stdinCloseReturned':False}
        self.owner['record']['probeCommands'].append(event)
        raw = (command+'\n').encode('ascii')
        check(self.owner['process'].stdin.write(raw) == len(raw), 'probe-command-write-incomplete')
        event['writeReturned'] = True
        self.owner['record']['privateStdinBytes'] += len(raw)
        if command == 'FINISH':
            event['stdinCloseAttempted'] = True
            self.owner['stdinCloseAttempted'] = True
            try:
                self.owner['process'].stdin.close()
            except BaseException:
                self.owner['record']['probePipeCloseUncertain'] = True
                raise
            event['stdinCloseReturned'] = True

    def settle_after_failure(self):
        """Release only known nominal phases; otherwise retain unknown for reap."""
        if self.owner is None or self.owner['process'] is None:
            return
        if self.owner['process'].poll() is not None:
            self.children.wait(self.owner, 1)
            return
        # A known first barrier means its one CONTINUE is the planned release.
        if self.phase == 1 and 'CONTINUE' not in self.attempted:
            self.release('CONTINUE')
        if self.phase == 1 and 'CONTINUE' in self.attempted:
            # Do not resend an uncertain write; only observe a second marker.
            self.marker(SECOND, time.monotonic()+1)
        if self.phase == 2 and 'FINISH' not in self.attempted:
            self.release('FINISH')
        self.children.wait(self.owner, 2)

    def retire(self):
        """Actually reap this separate owner; uncertain stdin close is not retried."""
        if self.owner is None or self.owner['process'] is None:
            return
        process, record = self.owner['process'], self.owner['record']
        if process.poll() is None:
            try:
                self.children.wait(self.owner, 5)
            except BaseException:
                if process.poll() is None:
                    record['forcedTermination'] = True
                    os.killpg(process.pid, signal.SIGTERM)
                try:
                    self.children.wait(self.owner, 5)
                except BaseException:
                    if process.poll() is None:
                        record['killSent'] = True
                        os.killpg(process.pid, signal.SIGKILL)
        if not record['actualWaitReturned']:
            record['exitCode'] = process.wait(timeout=5)
            record['actualWaitReturned'] = True
        if not self.owner['stdinCloseAttempted']:
            self.owner['stdinCloseAttempted'] = True
            try:
                process.stdin.close()
            except BaseException:
                record['probePipeCloseUncertain'] = True
                raise


def fd_sockets(pid):
    check(type(pid) is int and pid > 0, 'actual-positive-pid-required')
    directory = Path('/proc')/str(pid)/'fd'
    entries = []
    with os.scandir(directory) as scan:
        for entry in scan:
            check(len(entries) < 1024, 'pid-fd-entry-limit')
            entries.append(entry.name)
    sockets = {}
    for name in entries:
        check(re.fullmatch('[0-9]{1,10}', name) is not None, 'numeric-fd-name-required')
        link = os.readlink(directory/name)
        check(len(link) <= 4096, 'fd-link-character-limit')
        match = re.fullmatch(r'socket:\[([0-9]{1,20})\]', link)
        if match:
            inode = int(match.group(1))
            check(inode > 0 and inode not in sockets, 'one-fd-per-observed-socket-required')
            sockets[inode] = int(name)
    return sockets, len(entries)


def proc_tcp(pid):
    path = Path('/proc')/str(pid)/'net/tcp'
    with path.open('rb') as stream:
        raw = stream.read(65537)
    check(len(raw) <= 65536, 'proc-tcp-byte-limit')
    lines = raw.decode('ascii').splitlines()
    check(1 <= len(lines) <= 513 and all(len(line) <= 2048 for line in lines), 'proc-tcp-row-limit')
    check('local_address' in lines[0] and 'rem_address' in lines[0] and 'inode' in lines[0],
          'proc-tcp-header-differs')
    rows = []
    for line in lines[1:]:
        fields = line.split()
        check(10 <= len(fields) <= 32 and re.fullmatch('[0-9A-F]{8}:[0-9A-F]{4}', fields[1])
              and re.fullmatch('[0-9A-F]{8}:[0-9A-F]{4}', fields[2])
              and re.fullmatch('[0-9A-F]{2}', fields[3])
              and re.fullmatch('[0-9]{1,20}', fields[9]), 'proc-tcp-fixed-fields')
        rows.append({'local':fields[1], 'remote':fields[2], 'state':fields[3], 'inode':int(fields[9])})
    return rows, {'bytes':len(raw), 'sha256':sha(raw), 'rowCount':len(rows)}


def socket_pair(client_pid, dn_pid):
    result = {}
    for role, pid in (('client', client_pid), ('dn', dn_pid)):
        before, count = fd_sockets(pid)
        rows, metadata = proc_tcp(pid)
        after, after_count = fd_sockets(pid)
        check(before == after and count == after_count, 'fd-table-changed-during-observation')
        result[role] = {'pid':pid, 'fdCount':count, 'tcpTable':metadata,
            'rows':[row for row in rows if row['inode'] in before and row['state'] == '01']}
    candidates = [row for row in result['client']['rows']
        if row['remote'] == '0100007F:4DFE' and row['local'].startswith('0100007F:')]
    check(len(candidates) == 1, 'one-established-client-stock-peer-required')
    client = candidates[0]
    reverse = [row for row in result['dn']['rows']
        if row['local'] == client['remote'] and row['remote'] == client['local']]
    check(len(reverse) == 1, 'one-reversed-dn-stock-peer-required')
    # Never equate the two endpoints' distinct inodes.
    return {'client':{**client, 'inode':str(client['inode']), 'pid':client_pid, 'fdCount':result['client']['fdCount'],
                       'tcpTable':result['client']['tcpTable']},
            'dn':{**reverse[0], 'inode':str(reverse[0]['inode']), 'pid':dn_pid, 'fdCount':result['dn']['fdCount'],
                   'tcpTable':result['dn']['tcpTable']}}


TRACE_FIELDS = {'schema','valid','targetOrdinal','threadId','plainThread','sameFirstThread',
    'serverHost','serverPort','clientHost','clientPort','blockSenderTransferBytes','offset',
    'clientId','serverId','blockIdentifier','durationNs','tcpReuseQualified'}


def trace_rows(expected_count):
    raw, metadata = read_file(TRACE, 16384, 0o600)
    lines = raw.splitlines()
    check(len(lines) == expected_count and all(0 < len(line) <= 2048 for line in lines),
          'exact-target-trace-row-count')
    rows = [json_bytes(line) for line in lines]
    for ordinal, row in enumerate(rows, 1):
        check(set(row) == TRACE_FIELDS and row['schema'] == 'prisena-ordinary-tcp-read-trace-v1'
              and row['valid'] is True and row['targetOrdinal'] == ordinal
              and row['plainThread'] is True and row['tcpReuseQualified'] is False,
              'fixed-accepted-trace-schema')
        check(type(row['targetOrdinal']) is int and type(row['threadId']) is int
              and 0 < row['threadId'] <= 9223372036854775807
              and type(row['durationNs']) is int and 0 <= row['durationNs'] <= 9223372036854775807
              and type(row['sameFirstThread']) is bool, 'trace-thread-and-duration-types')
        check(row['serverHost'] == row['clientHost'] == '127.0.0.1'
              and type(row['serverPort']) is int and row['serverPort'] == 19966
              and type(row['clientPort']) is int and 1 <= row['clientPort'] <= 65535
              and type(row['blockSenderTransferBytes']) is int and row['blockSenderTransferBytes'] == 66048
              and type(row['offset']) is int and row['offset'] == 0,
              'trace-stock-endpoint-and-data-crc-bytes')
        check(isinstance(row['clientId'], str) and len(row['clientId']) <= 160
              and re.fullmatch(r'DFSClient_prisena_tcp_reuse_v1_-?(?:0|[1-9][0-9]{0,9})_[1-9][0-9]{0,18}', row['clientId'])
              and isinstance(row['serverId'], str)
              and re.fullmatch(r'[A-Za-z0-9_-]{1,64}', row['serverId'])
              and isinstance(row['blockIdentifier'], str)
              and re.fullmatch(r'[A-Za-z0-9_.:-]{1,256}', row['blockIdentifier']),
              'bounded-public-trace-identifiers')
        suffix = row['clientId'][len(CLIENT_PREFIX):].rsplit('_', 1)
        check(-2147483648 <= int(suffix[0]) <= 2147483647
              and 0 < int(suffix[1]) <= 9223372036854775807, 'trace-client-id-number-bounds')
    return rows, metadata


# Exact fixed Refusal codes from the owned read/trace/FD/socket predicates.
# Arbitrary exception messages never enter diagnostic deadline suffixes.
OBSERVATION_REFUSAL_CODES = frozenset(('actual-positive-pid-required', 'bounded-public-trace-identifiers', 'bounded-regular-file-required', 'duplicate-json-field', 'exact-target-trace-row-count', 'fd-link-character-limit', 'fd-table-changed-during-observation', 'file-changed-during-read', 'file-mode-differs', 'fixed-accepted-trace-schema', 'input-parent-symlink', 'numeric-fd-name-required', 'observation-work-exceeded-deadline', 'one-established-client-stock-peer-required', 'one-fd-per-observed-socket-required', 'one-reversed-dn-stock-peer-required', 'pid-fd-entry-limit', 'proc-tcp-byte-limit', 'proc-tcp-fixed-fields', 'proc-tcp-header-differs', 'proc-tcp-row-limit', 'trace-client-id-number-bounds', 'trace-peer-versus-pid-socket-differs', 'trace-stock-endpoint-and-data-crc-bytes', 'trace-thread-and-duration-types'))


def observation(probe, dn, expected_count, deadline):
    # The public read marker can precede the synchronous finally logger by a
    # small scheduling interval. Poll only the fixed private trace, never issue
    # another READ or extend cache/server deadlines.
    last_refusal = 'not-observed'
    for attempt in range(200):
        if time.monotonic() >= deadline:
            break
        try:
            rows, meta = trace_rows(expected_count)
            pair = socket_pair(probe.owner['process'].pid, dn['process'].pid)
            check(time.monotonic() < deadline, 'observation-work-exceeded-deadline')
            for row in rows:
                check(row['clientPort'] == int(pair['client']['local'].split(':')[1], 16),
                      'trace-peer-versus-pid-socket-differs')
            return {'rows':rows, 'trace':meta, 'sockets':pair}
        except (Refusal, OSError) as error:
            if isinstance(error,Refusal):
                code = error.args[0] if len(error.args) == 1 else None
                last_refusal = (code if isinstance(code,str) and code in OBSERVATION_REFUSAL_CODES
                                else 'unlisted-refusal')
            else:
                last_refusal = 'os-error'
            time.sleep(0.005)
    raise Refusal('stock-peer-observation-deadline-'+last_refusal)


def trace_failure_shape():
    # Counts describe the bounded diagnostic file only, never accepted transfers.
    # No row, identifier, source message or exception text leaves this function.
    raw, metadata = read_file(TRACE,16384,0o600)
    lines = raw.splitlines()
    counts = {'lineCount':len(lines), 'validSchemaRows':0, 'fixedRefusalRows':0, 'otherRows':0}
    text_fields = ('schema','serverHost','clientHost','clientId','serverId','blockIdentifier')
    int_fields = ('targetOrdinal','threadId','serverPort','clientPort','blockSenderTransferBytes','offset','durationNs')
    bool_fields = ('valid','plainThread','sameFirstThread','tcpReuseQualified')
    for line in lines:
        row = None
        if 0 < len(line) <= 2048:
            try:
                row = json_bytes(line)
            except (Refusal,ValueError,TypeError):
                pass
        if (isinstance(row,dict) and set(row) == TRACE_FIELDS
                and row['schema'] == 'prisena-ordinary-tcp-read-trace-v1' and row['valid'] is True
                and row['plainThread'] is True and row['tcpReuseQualified'] is False
                and all(isinstance(row[name],str) for name in text_fields)
                and all(type(row[name]) is int for name in int_fields)
                and all(type(row[name]) is bool for name in bool_fields)):
            counts['validSchemaRows'] += 1
        elif (isinstance(row,dict) and set(row) == {'schema','valid','reason','tcpReuseQualified'}
                and row['schema'] == 'prisena-ordinary-tcp-read-trace-v1'
                and row['valid'] is False and row['reason'] == 'target-trace-refused'
                and row['tcpReuseQualified'] is False):
            counts['fixedRefusalRows'] += 1
        else:
            counts['otherRows'] += 1
    return {**metadata, **counts}


def reader_result(path, require_success=True):
    raw, _ = read_file(path, 16777216, 0o600)
    prefix = b'PRISENA_ORDINARY_TCP_REUSE '
    lines = [line[len(prefix):] for line in raw.splitlines() if line.startswith(prefix)]
    check(len(lines) == 1 and len(lines[0]) <= 4096, 'one-bounded-reader-result')
    value = json_bytes(lines[0])
    true_flags = ('passed','localOracleValidated','loginReturned','closedFileObserved','sixBlockShapeObserved',
        'inputOpenReturned','firstReadReturned','firstOracleMatched','firstBarrierReported','continueReceived',
        'secondReadReturned','secondOracleMatched','secondBarrierReported','finishAndEofReceived',
        'inputCloseAttempted','inputCloseReturned','filesystemCloseAttempted','filesystemCloseReturned',
        'logoutAttempted','logoutReturned')
    false_flags = ('inputCloseUncertain','filesystemCloseUncertain','logoutUncertain','hierarchyCloseSkipped',
        'uncertainOwnerRetained','loginCreationUncertain','filesystemCreationUncertain','inputCreationUncertain',
        'ordinaryTcpReuseQualified','actualNn20Qualified','applicationAcceptance')
    counts = ('firstLogicalReadBytes','secondLogicalReadBytes')
    positions = ('initialPosition','positionAfterFirst','positionAfterSecond')
    texts = ('schema','firstBlockName','stage','failureStage','failureClass')
    check(isinstance(value,dict) and set(value) == set(true_flags+false_flags+counts+positions+texts)
          and len(value) == 41
          and value['schema'] == 'prisena-ordinary-first-block-reread-v1', 'fixed-reader-result-fields')
    check(all(type(value[name]) is bool for name in true_flags+false_flags), 'reader-boolean-fields')
    check(all(type(value[name]) is int and value[name] in (0,65536) for name in counts),
          'reader-logical-read-bounds')
    check(all(type(value[name]) is int and -1 <= value[name] <= 346300 for name in positions),
          'reader-position-bounds')
    block = value['firstBlockName']
    check(isinstance(block,str) and (block == ''
          or re.fullmatch(r'blk_-?(?:0|[1-9][0-9]{0,18})',block) is not None), 'reader-block-name-bound')
    if block:
        number = int(block.removeprefix('blk_'))
        check(-(2**63) <= number < 2**63 and block == 'blk_'+str(number), 'reader-canonical-block-name')
    stages = {'arguments','explicit-keytab-login','filesystem-create','closed-file-witness','input-open',
        'first-positioned-read','first-barrier','second-positioned-read','second-barrier','input-close',
        'filesystem-close','logout','public-reads-and-close-complete'}
    check(isinstance(value['stage'],str) and isinstance(value['failureStage'],str)
          and value['stage'] in stages and value['failureStage'] in stages | {''}, 'reader-stage-bound')
    failure = value['failureClass']
    check(isinstance(failure,str) and len(failure) <= 128
          and (failure == '' or re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$-]*',failure) is not None),
          'reader-fixed-failure-class-bound')
    check(all(value[name] is False for name in ('ordinaryTcpReuseQualified','actualNn20Qualified',
          'applicationAcceptance')), 'reader-cannot-qualify-transport-or-application')
    if value['passed']:
        check(all(value[name] is True for name in true_flags) and all(value[name] is False for name in false_flags)
              and value['failureStage'] == value['failureClass'] == ''
              and value['firstLogicalReadBytes'] == value['secondLogicalReadBytes'] == 65536
              and value['initialPosition'] == value['positionAfterFirst'] == value['positionAfterSecond'] == 0
              and value['stage'] == 'public-reads-and-close-complete' and bool(block),
              'successful-public-reader-observation')
    if require_success:
        check(value['passed'] is True, 'successful-public-reader-required')
    return value


def correlate(first, second, public):
    one, two = first['rows'][0], second['rows'][1]
    check(second['rows'][0] == one and one['sameFirstThread'] is True and two['sameFirstThread'] is True
          and one['threadId'] == two['threadId'], 'same-actual-worker-object-not-observed')
    for role in ('client','dn'):
        for field in ('pid','local','remote','state','inode'):
            check(first['sockets'][role][field] == second['sockets'][role][field],
                  'same-endpoint-owned-stock-peer-not-observed')
    check(all(one[name] == two[name] for name in ('serverHost','serverPort','clientHost','clientPort',
          'clientId','serverId','blockIdentifier')), 'same-worker-peer-block-fields-differ')
    # ExtendedBlock.toString includes the pool and generation stamp; the public
    # reader blockName is only blk_<id>. Never compare these as identical aliases.
    identity = re.fullmatch(r'([A-Za-z0-9._-]{1,160}):(blk_-?[0-9]{1,19})_([0-9]{1,19})',
                            one['blockIdentifier'])
    check(identity is not None and identity.group(2) == public['firstBlockName']
          and 0 < int(identity.group(3)) <= 9223372036854775807,
          'public-first-block-versus-trace-differs')
    return {'sameActualWorkerWeakReferenceObserved':True, 'sameClientSocketInodeObserved':True,
        'sameDnSocketInodeObserved':True, 'sameReversedFourTupleObserved':True,
        'twoFullLogicalReadsOracleMatched':True, 'firstAckConsumedBeforeSecondReadInferred':True,
        'lastClientStatusWriteQualified':False, 'lastServerAckConsumptionQualified':False,
        'privatePeerOrStatusGetterUsed':False}


def extra_class_origins(cohort, h):
    observed = {}
    for role, classes in cohort['extraRuntimeClasses'].items():
        raw, _ = read_file(h.STATE/('classes-'+role+'.log'), 16777216, 0o600)
        lines = raw.decode('utf-8').splitlines()
        found = {}
        for name, expected in classes.items():
            rows = [line.split(' source:', 1)[1].strip() for line in lines
                if name+' source:' in line and line.split(' source:', 1)[0].endswith(name)]
            check(rows == [expected], 'actual-extra-runtime-class-origin')
            found[name] = expected
        observed[role] = found
    return observed


def main():
    record = {'schema':'prisena-ordinary-tcp-reuse-runtime-v1', 'passed':False,
        'stage':'source-admission', 'children':[], 'baseNormalConsumerObserved':False,
        'tcpReuseEvidenceObserved':False, 'ordinaryTcpReuseQualified':False,
        'actualNn20Qualified':False, 'fullAuthenticationQualified':False,
        'fullSourceNativeClosureQualified':False, 'fundingQualified':False,
        'readerCredentialBoundaryQualified':False, 'applicationAcceptance':False,
        'allOwnedChildrenWaited':False, 'credentialStateRemoved':False,
        'forcedChildTerminationObserved':False}
    h = helper = children = probe = None
    extra = extra_before = base_cohort = base_before = runtime_before = classes_before = None
    state_owned = code_owned = conf_owned = False
    try:
        check(sys.flags.isolated == 1 and sys.dont_write_bytecode is True and len(sys.argv) == 1,
              'isolated-no-bytecode-no-argument-entry-required')
        extra, extra_before = extra_inputs()  # Missing binding refuses before mutations.
        h = load_base()
        base_cohort, base_before = h.input_checks(BASE, BASE_COHORT_SHA256)
        check(base_before['inputCount'] == 105 and base_before['manifestSha256'] == BASE_MANIFEST_SHA256
              and base_before['inputBytesIncludingManifest']+extra_before['bytesIncludingManifest'] <= MAX_INPUT,
              'immutable-H-snapshot-and-combined-input-cap')
        record.update(baseInputBefore=base_before, extraInputBefore=extra_before)
        helper = h.imported(BASE/'reused/normal-helper.py', '_prisena_tcp_H_helper', h.HELPER_SHA256)
        runtime_before = h.runtime_facts(base_cohort, helper)
        record['runtimeBefore'] = runtime_before
        check(all(not p.exists() and not p.is_symlink() for p in (h.STATE,h.CONF,h.CODE)), 'fresh-private-state-required')
        os.umask(0o077)
        h.STATE.mkdir(mode=0o700); state_owned = True
        h.CODE.mkdir(mode=0o700); code_owned = True
        children = h.Children(record['children'])
        record['stage'] = 'strict-normal-and-extra-compile'
        compiler_home = h.STATE/'compiler-home'; compiler_home.mkdir(mode=0o700)
        compiler_environment = {'PATH':'/usr/bin:/bin', 'LANG':'C', 'HOME':str(compiler_home)}
        empty = h.STATE/'empty-source'; empty.mkdir(mode=0o700)
        sources = [str(BASE/name) for name in base_cohort['javaSources']]
        sources += [str(EXTRA/name) for name in extra['javaSources']]
        javac = children.start('normal-javac', ['/opt/java/openjdk/bin/javac','-J-Xmx384m','--release','17',
            '-encoding','UTF-8','-g:source,lines','-proc:none','-implicit:none','-Xlint:all','-Werror',
            '-sourcepath',str(empty),'-classpath',':'.join(base_cohort['hadoop']['classpath']),
            '-d',str(h.CODE),*sources], compiler_environment)
        check(children.wait(javac,40) == 0 and javac['stdout'].stat().st_size == javac['stderr'].stat().st_size == 0,
              'strict-public-source-compile-refused')
        classes_before = h.class_facts(); record['consumerClassesBefore'] = classes_before
        check(set(classes_before) == set(base_cohort['expectedConsumerClasses']) | set(extra['expectedExtraClasses']),
              'exact-normal-and-extra-class-set')
        # No fixture secret RNG call, TLS password/private file, credential, or configuration
        # preparation occurs before the complete strict compile/class-set gate.
        record['stage'] = 'private-configuration-after-compile'
        import secrets
        configuration = h.imported(BASE/'configuration.py', '_prisena_tcp_H_configuration',
            base_cohort['repositoryInputs']['configuration.py']['sha256'])
        conf_owned = True
        generated = configuration.prepare(secrets.token_hex(32))
        record['nonsecretConfiguration'] = [item for item in generated if Path(item['path']).name in
            ('krb5.conf','kdc.conf','core-site.xml','hdfs-site.xml')]
        check(configuration.REALM == base_cohort['realm'], 'unchanged-fixture-realm')
        with TRACE.open('xb') as stream: pass
        TRACE.chmod(0o600)
        with LOG_PROPERTIES.open('xb') as stream: stream.write(LOGGING_PROPERTIES.encode('utf-8'))
        LOG_PROPERTIES.chmod(0o600)
        record['loggingConfiguration'] = read_file(LOG_PROPERTIES, 4096, 0o600)[1]
        native = dict(base_cohort['nativeEnvironment'])
        environment = {'PATH':'/usr/bin:/bin', 'LANG':'C', 'HOME':'/state/fixture/empty-home'}
        record['stage'] = 'private-database-and-keytabs'
        master = secrets.token_hex(32).encode('ascii')
        database = children.start('database-create', ['/usr/sbin/kdb5_util','-r',base_cohort['realm'],
            '-d',str(h.STATE/'principal'),'-k','aes256-cts-hmac-sha384-192','-sf',str(h.STATE/'stash'),
            'create','-s'], native, master+b'\n'+master+b'\n')
        del master
        check(children.wait(database,10) == 0, 'private-database-create-refused')
        for role, principal in base_cohort['principals'].items():
            args = ['/usr/sbin/kadmin.local','-r',base_cohort['realm'],'-p','fixture-admin@'+base_cohort['realm'],
                    '-d',str(h.STATE/'principal')]
            created = children.start(role+'-add', args+['addprinc','-randkey','-e','aes256-cts-hmac-sha384-192:normal',
                '+requires_preauth','-allow_forwardable','-allow_proxiable',principal], native)
            check(children.wait(created,10) == 0, 'private-principal-create-refused')
            extracted = children.start(role+'-export', args+['ktadd','-k',str(h.STATE/(role+'.keytab')),
                '-norandkey',principal], native)
            check(children.wait(extracted,10) == 0, 'private-keytab-export-refused')
            record.setdefault('keytabMetadata',{})[role] = helper.keytab_metadata(h.STATE/(role+'.keytab'),principal)
        tls = children.start('tls-keytool', ['/opt/java/openjdk/bin/keytool','-genkeypair','-alias','localhost',
            '-dname','CN=localhost','-ext','SAN=dns:localhost,ip:127.0.0.1','-keyalg','RSA','-keysize','2048',
            '-validity','7','-storetype','PKCS12','-keystore',str(h.STATE/'localhost.p12'),
            '-storepass:file',str(h.STATE/'tls-password'),'-keypass:file',str(h.STATE/'tls-password'),'-noprompt'], environment)
        check(children.wait(tls,20) == 0, 'private-tls-create-refused')
        kdc = children.start('kdc', ['/usr/sbin/krb5kdc','-n','-r',base_cohort['realm'],
            '-d',str(h.STATE/'principal')], native)
        record['actualKdcPidOwnedSockets'] = helper.kdc_ready(kdc)
        record['stage'] = 'normal-nn-format-and-start'
        formatter = children.start('nn-format', h.java_arguments(base_cohort,'format',
            'org.apache.hadoop.hdfs.server.namenode.NameNode','384m')+['-format','-force','-nonInteractive'], environment)
        check(children.wait(formatter,40) == 0, 'normal-nn-format-refused')
        nn = children.start('nn', h.java_arguments(base_cohort,'nn','prisena.fixture.NormalNameNodeService','384m'),
                            environment, service=True)
        children.marker(nn,'PRISENA_NORMAL_NN_CREATE_RETURNED',40)
        record['stage'] = 'normal-dual-dn-start'
        args = h.java_arguments(base_cohort,'dn','prisena.fixture.NormalDataNodeService','512m')
        args.insert(1, '-Dlog4j.configuration=file:'+str(LOG_PROPERTIES))
        dn = children.start('dn',args,environment,service=True)
        children.marker(dn,'PRISENA_NORMAL_DN_CREATE_RETURNED',40)
        for role, owner, ports in [('nn',nn,{19100,19971}), ('dn',dn,{19965,19966,19967,19968,19969})]:
            sockets = helper.bound_sockets(owner['process'].pid)
            record.setdefault('actualServicePidOwnedSockets',{})[role] = sockets
            listeners = [item for item in sockets if item['protocol'] in ('tcp','tcp6') and item['state'] == '0A']
            check(all(item['protocol'] == 'tcp' and item['local'].split(':')[0] == '0100007F' for item in listeners)
                  and {int(item['local'].split(':')[1],16) for item in listeners} == ports,
                  'exact-H-loopback-service-listeners-required')
        record['stage'] = 'unchanged-normal-seed-consumer'
        seed = children.start('client', h.java_arguments(base_cohort,'client','prisena.fixture.CoexistenceNormal','256m')
            + ['/input/oracle.parquet',FILE,base_cohort['principals']['coexist'],str(h.STATE/'coexist.keytab')], environment)
        check(children.wait(seed,90) == 0, 'normal-seed-consumer-refused')
        record['basePublicConsumer'] = h.public_result(seed['stdout'])
        record['baseClassOrigins'] = h.class_origins(base_cohort)
        record['baseNormalConsumerObserved'] = True
        record['stage'] = 'two-normal-stock-first-block-reads'
        probe = Probe(children,h.STATE)
        probe.start(h.java_arguments(base_cohort,'tcp-reader',READER_MAIN,'256m')
            + ['/input/oracle.parquet',FILE,base_cohort['principals']['coexist'],str(h.STATE/'coexist.keytab')], environment)
        probe.marker(FIRST,time.monotonic()+30)
        first_marker_at = time.monotonic()
        total_deadline = first_marker_at+2
        first = observation(probe,dn,1,min(first_marker_at+1,total_deadline))
        first_observed_at = time.monotonic()
        record['firstObservation'] = first
        probe.release('CONTINUE')
        probe.marker(SECOND,total_deadline)
        second_marker_at = time.monotonic()
        second = observation(probe,dn,2,min(second_marker_at+1,total_deadline))
        second_observed_at = time.monotonic()
        record['secondObservation'] = second
        check(time.monotonic() < total_deadline, 'two-observations-exceeded-cache-budget')
        record['phaseTiming'] = {'firstObservationMillis':int((first_observed_at-first_marker_at)*1000),
            'secondObservationMillis':int((second_observed_at-second_marker_at)*1000),
            'firstToSecondObservationMillis':int((second_observed_at-first_marker_at)*1000),
            'cacheExpiryMillis':extra['stockCache']['expiryMs'], 'dnKeepaliveMillis':5000}
        probe.release('FINISH')
        check(children.wait(probe.owner,10) == 0, 'normal-reader-close-and-exit-refused')
        public = reader_result(probe.owner['stdout'])
        evidence = correlate(first,second,public)
        record.update(firstObservation=first, secondObservation=second, publicReader=public,
                      correlation=evidence, tcpReuseEvidenceObserved=True)
        record['extraClassOrigins'] = extra_class_origins(extra,h)
        record['stage'] = 'normal-owned-services-stop'
        children.stop_service(dn,'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED')
        children.stop_service(nn,'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED')
        kdc['record']['normalStopSignalSent'] = True
        os.killpg(kdc['process'].pid, signal.SIGTERM)
        check(children.wait(kdc,10) == 0, 'normal-kdc-stop-exit')
        record['passed'] = True
        record['stage'] = 'normal-tcp-reuse-observed'
    except BaseException as error:
        record['failure'] = {'type':type(error).__name__,
            'code':str(error) if isinstance(error,Refusal) else 'noncheck-exception'}
        record['passed'] = False
    finally:
        if probe is not None:
            try: probe.settle_after_failure()
            except BaseException as error:
                record['probeRetirementFailureType'] = type(error).__name__
                record['passed'] = False
            try: probe.retire()
            except BaseException as error:
                record['probeActualReapFailureType'] = type(error).__name__
                record['passed'] = False
            # Only the actual waited probe can supply bounded structured facts.
            # Failed outcomes expose fixed fields and class names, never log text.
            if (probe.owner is not None and probe.owner['record']['actualWaitReturned']
                    and 'publicReader' not in record):
                try:
                    record['publicReader'] = reader_result(probe.owner['stdout'],require_success=False)
                except BaseException as error:
                    record['readerObservationFailureType'] = type(error).__name__
                    record['passed'] = False
        if children is not None:
            try:
                record['allOwnedChildrenWaited'] = children.retire_all()
                record['forcedChildTerminationObserved'] = any(item.get('forcedTermination') or item['killSent']
                                                               for item in record['children'])
                record['allOwnedChildrenExitedZero'] = all(item['actualWaitReturned'] and item['exitCode'] == 0
                                                           for item in record['children'])
            except BaseException as error:
                record['retirementFailureType'] = type(error).__name__; record['passed'] = False
            try:
                if (not record['passed'] and record['allOwnedChildrenWaited'] and TRACE.exists()):
                    record['traceObservationFailureShape'] = trace_failure_shape()
                h.collect_service_diagnostics(children,record,{role:4194304 for role in h.DIAGNOSTIC_ROLES})
                h.export_normal_javac(children,record)
                if probe is not None and probe.owner is not None and probe.owner['record']['actualWaitReturned']:
                    record['readerPrivateLogMetadata'] = {stream:read_file(probe.owner[stream],16777216,0o600)[1]
                                                          for stream in ('stdout','stderr')}
            except BaseException as error:
                record['diagnosticFailureType'] = type(error).__name__; record['passed'] = False
        try:
            if runtime_before is not None:
                record['runtimeAfter'] = h.runtime_facts(base_cohort,helper)
                check(record['runtimeAfter'] == runtime_before, 'runtime-before-after-changed')
            if base_before is not None:
                after_cohort, record['baseInputAfter'] = h.input_checks(BASE,BASE_COHORT_SHA256)
                check(base_cohort == after_cohort and base_before == record['baseInputAfter'], 'immutable-H-input-changed')
            if extra_before is not None:
                after_extra, record['extraInputAfter'] = extra_inputs()
                check(extra == after_extra and extra_before == record['extraInputAfter'], 'extra-input-changed')
            if classes_before is not None:
                record['consumerClassesAfter'] = h.class_facts()
                check(classes_before == record['consumerClassesAfter'], 'compiled-class-bytes-changed')
            if record['tcpReuseEvidenceObserved']:
                final_rows, record['finalTraceMetadata'] = trace_rows(2)
                check(final_rows == record['secondObservation']['rows'], 'target-trace-changed-after-second-phase')
                check(read_file(LOG_PROPERTIES,4096,0o600)[0] == LOGGING_PROPERTIES.encode('utf-8'),
                      'logging-configuration-changed')
        except BaseException as error:
            record['postcheckFailureType'] = type(error).__name__; record['passed'] = False
        try:
            if record['allOwnedChildrenWaited']:
                for owned, path in ((state_owned,h.STATE),(code_owned,h.CODE),(conf_owned,h.CONF)):
                    if owned and path.exists(): shutil.rmtree(path)
                record['credentialStateRemoved'] = all(not path.exists() and not path.is_symlink()
                                                       for path in (h.STATE,h.CODE,h.CONF))
        except BaseException as error:
            record['stateRemovalFailureType'] = type(error).__name__; record['passed'] = False
        record['passed'] = bool(record['passed'] and record['baseNormalConsumerObserved']
            and record['tcpReuseEvidenceObserved'] and record['allOwnedChildrenWaited']
            and record.get('allOwnedChildrenExitedZero') is True and not record['forcedChildTerminationObserved']
            and not any(item['timedOut'] or item['killSent'] or item.get('probePipeCloseUncertain')
                        for item in record['children'])
            and record['credentialStateRemoved'] and record.get('sanitizedServiceDiagnostics',{}).get('complete') is True
            and record.get('publicJavacDiagnostics',{}).get('exported') is True)
        record['ordinaryTcpReuseQualified'] = record['passed']
        # Host independently validates this fixed DTO, exact sources, Docker
        # exit/wait/remove/absence and cleanup before publishing its final flag.
        data = (json.dumps(record,indent=2)+'\n').encode('utf-8')
        check(len(data) <= 1048576, 'bounded-runtime-receipt')
        # Refuse before source binding even if no output directory exists.
        if EXTRA_COHORT_SHA256 != 'UNBOUND':
            check(OUTPUT.is_dir() and not OUTPUT.is_symlink(), 'owned-output-directory-required')
            (OUTPUT/'fixture-result.json').write_bytes(data)
    print(json.dumps({'passed':record['passed'], 'ordinaryTcpReuseQualified':record['ordinaryTcpReuseQualified']}))
    sys.exit(0 if record['passed'] else 1)


if __name__ == '__main__':
    main()
