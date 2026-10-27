#!/usr/bin/env python3
"""One frozen normal-only real NN/DN cohort. Importing defines helpers only."""
import hashlib
import types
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
import zipfile

INPUT = Path('/input')
OUTPUT = Path('/owned-output')
STATE = Path('/state/fixture')
CONF = Path('/state/hdfs-conf')
CODE = Path('/tmp/normal-code')
COHORT_SHA256 = 'bf7316112f5d1476f13b1ba150095f07a27865b21e302f976e6076b7ea08eb13'
HELPER_SHA256 = '2f5f8c918cb721a406f5c04afa61584dd08faf706f86cdc523d0ec3e3dbea35d'
JARS = ('receiver-only.jar', 'dual-listener.jar')
SERVER_INPUTS = ('source-freeze.json', 'cohort.json', 'parent-audit.json', 'controller.json',
                 'result.json', 'artifact-before.json', 'artifact-after.json', *JARS)
MODULE_INPUTS = ('source-changes.json', 'parent-audit.json', 'controller.json', 'result.json',
                 'artifact-before.json', 'artifact-after.json',
                 'java.security.jgss-prototype.jar', 'jdk.security.jgss-prototype.jar')
TRUE_PUBLIC = ('oracleValidated','normalReadinessObserved','writerCloseReturned','ordinarySequential',
    'ordinaryPositioned','ordinaryPublicStreamReuse','ordinaryReadback','closedFileObserved',
    'filesystemCloseReturned','loginLogoutReturned','gssNegotiated','gssCleanEof','gssCloseReturned',
    'sameGssConnection')
FALSE_PUBLIC = ('ordinaryCloseUncertain','ordinaryTcpReuseQualified','actualNn20Qualified','applicationAcceptance')
COUNT_PUBLIC = ('blocks','ordinaryRangeReads','gssRangeReads','gssBlockReads','gssAckWrites',
    'gssPackets','gssChecksumChunks','gssWraps','gssUnwraps','maxReceivedToken','expectedFileBytes')
TEXT_PUBLIC = ('schema','stage','failureClass','expectedOracleSha256')


class Refusal(Exception):
    def __init__(self, code):
        self.code = code
        super().__init__(code)


def check(value, code):
    if not value:
        raise Refusal(code)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def unique(pairs):
    value = {}
    for name, item in pairs:
        check(name not in value, 'duplicate-json-field')
        value[name] = item
    return value


def decoded(data):
    return json.loads(data, object_pairs_hook=unique)


def relative(name):
    p = Path(name)
    check(not p.is_absolute() and p.as_posix() == name and name
          and all(part not in ('.','..') for part in p.parts), 'noncanonical-input-name')
    return p


def read_file(path, maximum=2097152, mode=None):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input-parent-symlink')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink()
          and before.st_size <= maximum, 'bounded-regular-input-required')
    if mode is not None:
        check(oct(stat.S_IMODE(before.st_mode)) == mode, 'input-mode-differs')
    with path.open('rb') as handle:
        data = handle.read(maximum + 1)
    after = path.lstat()
    identity = lambda v: (v.st_dev,v.st_ino,v.st_mode,v.st_size,v.st_mtime_ns,v.st_ctime_ns)
    check(identity(before) == identity(after) and len(data) == before.st_size, 'input-changed-during-read')
    return data


def fact(path, maximum=2097152):
    data = read_file(path, maximum)
    return data, {'sha256':sha(data),'bytes':len(data),'mode':oct(stat.S_IMODE(path.stat().st_mode))}


def jar_entries(data, expected):
    import io
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.infolist()
        check(len(entries) <= 512 and len({v.filename for v in entries}) == len(entries), 'jar-entry-count')
        total = 0
        actual = {}
        for entry in entries:
            relative(entry.filename.rstrip('/'))
            total += entry.file_size
            check(entry.file_size <= 1048576 and total <= 4194304
                  and not stat.S_ISLNK(entry.external_attr >> 16), 'jar-expanded-bound')
            if not entry.is_dir():
                actual[entry.filename] = sha(archive.read(entry))
        check(actual == expected, 'exact-jar-entries-differ')
    return actual


def ready_cohort(cohort):
    check(cohort['schema'] == 'prisena-two-tcp-normal-cohort-v1'
          and cohort['phase'] == 'normal-real-nn-dn', 'cohort-schema')
    check(cohort['status'] == 'bound-for-independent-review'
          and cohort['serverBuild']['status'] == 'bound'
          and cohort['moduleBuild']['status'] == 'bound'
          and cohort['additionalTools']['keytool']['status'] == 'bound', 'pending-artifact-cohort-refused')
    check(cohort['image'] == 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
          and (cohort['os'],cohort['architecture']) == ('linux','arm64'), 'exact-image-platform')
    check(set(cohort['serverBuild']['files']) == set(SERVER_INPUTS)
          and set(cohort['moduleBuild']['files']) == set(MODULE_INPUTS), 'producer-input-set')
    check(cohort['resources'] == {'memoryBytes':3221225472,'cpus':2,'pids':512,
          'stateTmpfsBytes':402653184,'tmpTmpfsBytes':134217728,'outerSeconds':360,'killAfterSeconds':10},
          'normal-resource-cohort')
    check(cohort['executionPolicy']['hostPython']['isolated'] is True
          and cohort['executionPolicy']['hostPython']['noBytecode'] is True
          and cohort['executionPolicy']['javaOptions'] == ['-Xshare:off'], 'normal-execution-policy')
    policy = cohort['diagnosticPolicy']
    check(policy['schema'] == 'prisena-normal-service-diagnostics-v1'
          and policy['roles'] == list(DIAGNOSTIC_ROLES) and policy['streams'] == list(DIAGNOSTIC_STREAMS)
          and policy['publicPackagePrefixes'] == list(PUBLIC_DIAGNOSTIC_PACKAGES)
          and (policy['exceptionClassesPerRole'],policy['framesPerRole'],policy['loggerEventsPerRole'],
               policy['parsedBytesPerRole'],policy['rawLogBytesPerFile'],policy['lineBytes'],policy['nnTimeoutMarkerBytes'])
              == (64,128,64,4194304,16777216,4096,65536)
          and policy['nnTimeoutPorts'] == [19100,19971], 'fixed-service-diagnostic-policy')


def producer_checks(contents, cohort):
    ready_cohort(cohort)
    for prefix, spec in (('server/',cohort['serverBuild']),('modules/',cohort['moduleBuild'])):
        for name, expected in spec['files'].items():
            raw = contents[prefix+name]
            check(sha(raw) == expected['sha256'] and len(raw) == expected['bytes'], 'producer-bytes-differ')
    s = {n:decoded(contents['server/'+n]) for n in SERVER_INPUTS if n.endswith('.json')}
    parent, host, result = s['parent-audit.json'], s['controller.json'], s['result.json']
    freeze, compiler = s['source-freeze.json'], s['cohort.json']
    check(parent['schema'] == 'prisena-hdfs-dual-listener-compile-parent-audit-v1'
          and result['schema'] == 'prisena-hdfs-dual-listener-compile-result-v1'
          and freeze['schema'] == 'prisena-hdfs-dual-listener-compile-source-freeze-v1'
          and parent['passed'] is True and host['passed'] is True and result['passed'] is True,
          'successful-real-server-compiler-required')
    check(parent['sourceFreezeSha256'] == sha(contents['server/source-freeze.json'])
          and parent['cohortSha256'] == sha(contents['server/cohort.json'])
          and parent['sourceFiles'] == {n:v['sha256'] for n,v in freeze['files'].items()}
          and parent['sourceFiles'] == {n:v['sha256'] for n,v in host['sourceBefore'].items()}
          and host['sourceBefore'] == host['sourceAfter'], 'server-source-receipt-binding')
    for key in ('sourceBeforeAfterEqual','snapshotBeforeAfterEqual','allOwnedCliChildrenWaited',
                'privateDockerConfigRemoved','normalContainerExit','ownedDockerWaitRemoveExplicitAbsence',
                'sourceToolsJarsModulesBeforeAfterEqual','allOwnedCompilerToolsWaited'):
        check(parent[key] is True, 'server-parent-postcheck')
    check(host['ownedCleanupSucceeded'] is True and host['ownedContainerAbsent'] is True
          and host['image']['Id'] == cohort['image']
          and s['artifact-before.json'] == s['artifact-after.json'], 'server-host-artifact-postcheck')
    for name in ('controller.json','result.json','artifact-before.json','artifact-after.json'):
        check(parent['receiptsSha256'][name] == sha(contents['server/'+name]), 'server-receipt-hash')
    check(result['sourceToolsJarsModulesBeforeAfterEqual'] is True and result['allOwnedCompilerToolsWaited'] is True
          and all(v['actualWaitReturned'] is True and v['exitCode'] == 0 and not v['killSent'] for v in result['commands']),
          'server-compiler-tools-retirement')
    check(all(result[k] is False for k in ('hadoopBootstrapExecuted','classInitializationProbeExecuted',
          'authenticationExecuted','credentialOperationExecuted','dataNetworkTrafficExecuted','servicesStarted')),
          'server-producer-compile-only-scope')
    check(compiler['classpath'] == cohort['hadoop']['classpath']
          and compiler['jarsSha256'] == cohort['hadoop']['jarsSha256']
          and compiler['image'] == cohort['image'], 'compiler-runtime-hadoop-cohort')
    for module, jar in cohort['moduleBuild']['jars'].items():
        check(compiler['moduleJars'][module] == jar, 'compiler-module-cohort')
    check(parent['serverJars'] == result['serverJars'] == cohort['serverBuild']['jars'], 'exact-server-jar-producer')
    class_names = set()
    for name, expected in cohort['serverBuild']['jars'].items():
        raw = contents['server/'+name]
        check(sha(raw) == expected['sha256'] and len(raw) == expected['bytes'], 'server-jar-bytes')
        entries = jar_entries(raw, expected['entries'])
        classes = {n for n in entries if n.endswith('.class')}
        check(not classes & class_names and not any('/datatransfer/sasl/' in n for n in classes),
              'server-runtime-classes-must-be-disjoint')
        class_names.update(classes)
    m = {n:decoded(contents['modules/'+n]) for n in MODULE_INPUTS if n.endswith('.json')}
    mp, mr, mh = m['parent-audit.json'], m['result.json'], m['controller.json']
    check(mp['passed'] is True and mp['phase'] == 'metadata-build' and mr['passed'] is True
          and mr['metadataCaseCompiledButNotExecuted'] is True and mr['artifactBeforeAfterEqual'] is True
          and mp['ownedDockerWaitRemoveExplicitAbsence'] is True
          and mh['ownedCleanupSucceeded'] is True and mh['ownedContainerAbsent'] is True
          and mh['sourceBefore'] == mh['sourceAfter']
          and m['artifact-before.json'] == m['artifact-after.json'], 'real-module-producer-postchecks')
    for name in ('controller.json','result.json','artifact-before.json','artifact-after.json'):
        check(mp['receiptsSha256'][name] == sha(contents['modules/'+name]), 'module-receipt-hash')
    check(mp['jars'] == mr['productionJars'] == cohort['moduleBuild']['jars'], 'module-pair-producer')
    check(mp['source14']['source-changes.json'] == sha(contents['modules/source-changes.json'])
          and compiler['moduleSourceChangesSha256'] == sha(contents['modules/source-changes.json'])
          and mh['image']['Id'] == cohort['image'], 'module-source-server-cohort-binding')
    check(all(mr[k] is False for k in ('authenticationExecuted','credentialApiExecuted','gssSaslExecuted',
          'servicesStarted','dataNetworkTrafficExecuted')), 'module-compile-only-scope')
    for module, expected in cohort['moduleBuild']['jars'].items():
        raw = contents['modules/'+module+'-prototype.jar']
        check(sha(raw) == expected['sha256'], 'module-jar-hash')
        jar_entries(raw, expected['entries'])
    for alias, producer_name in cohort['serverBuild']['currentSourceBindings'].items():
        check(sha(contents[alias]) == parent['sourceFiles'][producer_name], 'current-server-source-differs-from-build')


def input_checks(root, expected_cohort_sha=None):
    cohort_bytes = read_file(root/'cohort.json', 262144)
    if expected_cohort_sha is not None:
        check(sha(cohort_bytes) == expected_cohort_sha, 'reviewed-cohort-hash')
    cohort = decoded(cohort_bytes)
    ready_cohort(cohort)  # Refuse pending fields before helper import, compiler or native child.
    manifest_bytes = read_file(root/'input-manifest.json', 131072, '0o644')
    manifest = decoded(manifest_bytes)
    expected_names = set(cohort['repositoryInputs']) | {'fixture.py','run_fixture.py','cohort.json','oracle.parquet'}
    expected_names |= {'server/'+n for n in SERVER_INPUTS} | {'modules/'+n for n in MODULE_INPUTS}
    check(set(manifest) == expected_names and len(manifest) <= 512, 'exact-normal-input-set')
    actual = set()
    for path in root.rglob('*'):
        check(not path.is_symlink(), 'snapshot-symlink')
        if path.is_file(): actual.add(str(path.relative_to(root)))
    check(actual == expected_names | {'input-manifest.json'}, 'unexpected-normal-snapshot-input')
    contents, facts = {}, {}
    for name, expected in manifest.items():
        relative(name)
        data, observed = fact(root/name)
        check(observed == expected and observed['mode'] in ('0o644','0o755'), 'normal-input-hash-mode')
        contents[name], facts[name] = data, observed
    check(sum(v['bytes'] for v in facts.values()) + len(manifest_bytes) <= 8388608, 'normal-input-aggregate')
    for alias, declared in cohort['repositoryInputs'].items():
        check(facts[alias] == {k:declared[k] for k in ('sha256','bytes','mode')}, 'reviewed-repository-input')
    check(facts['oracle.parquet']['sha256'] == cohort['oracle']['sha256']
          and facts['oracle.parquet']['bytes'] == cohort['oracle']['bytes'] == 346300, 'independent-oracle-input')
    check(sha(contents['reused/normal-helper.py']) == HELPER_SHA256, 'audited-normal-definitions-only')
    producer_checks(contents, cohort)
    return cohort, {'manifestSha256':sha(manifest_bytes),'sourceFiles':facts,
                    'inputCount':len(facts),'inputBytesIncludingManifest':sum(v['bytes'] for v in facts.values())+len(manifest_bytes)}


def runtime_facts(cohort, helper):
    result = {'toolsAndLibraries':helper.runtime_facts(cohort),'hadoopJars':{}}
    tool = cohort['additionalTools']['keytool']
    path = Path(tool['path'])
    info = path.lstat()
    check(stat.S_ISREG(info.st_mode) and not path.is_symlink() and path.resolve().as_posix() == tool['resolved']
          and oct(stat.S_IMODE(info.st_mode)) == tool['mode'] and info.st_size == tool['bytes']
          and helper.sha(path) == tool['sha256'], 'actual-keytool-file-cohort')
    result['keytoolMetadata'] = {k:tool[k] for k in ('path','resolved','mode','bytes','sha256')}
    expected = cohort['hadoop']
    check(len(expected['classpath']) == len(set(expected['classpath'])) == 328
          and set(expected['classpath']) == set(expected['jarsSha256']), 'ordered-hadoop-classpath')
    for name in expected['classpath']:
        p = Path(name)
        check(p.is_absolute() and name.startswith('/opt/hadoop/share/hadoop/') and p.suffix == '.jar'
              and not any(c in name for c in ':*\n\r'), 'exact-hadoop-jar-path')
        actual = helper.sha(p)
        check(actual == expected['jarsSha256'][name], 'actual-hadoop-jar-changed')
        result['hadoopJars'][name] = actual
    return result


class Children:
    """Normal child ownership; hold Popen before all fallible pipe/collector setup."""
    def __init__(self, records):
        self.records, self.live = records, []

    def bounds(self):
        total = 0
        for p in STATE.rglob('*'):
            if p.is_file() and p.suffix in ('.stdout','.stderr','.log'):
                size = p.stat().st_size
                check(size <= 16777216, 'private-log-file-bound')
                total += size
        check(total <= 67108864, 'private-log-aggregate-bound')

    def start(self, role, args, environment, private_input=None, service=False):
        record = {'role':role,'started':False,'actualWaitReturned':False,'exitCode':None,
                  'timedOut':False,'killSent':False,'normalStopPipeSent':False,'privateStdinBytes':0}
        self.records.append(record)
        out, err = STATE/(role+'.stdout'), STATE/(role+'.stderr')
        owned = {'process':None,'record':record,'stdout':out,'stderr':err,'service':service,'markerOffset':0,'markerTail':b''}
        self.live.append(owned)
        with out.open('xb') as stdout, err.open('xb') as stderr:
            p = subprocess.Popen(args, env=environment, cwd=STATE, stdin=subprocess.PIPE if service or private_input is not None
                else subprocess.DEVNULL, stdout=stdout, stderr=stderr, start_new_session=True, bufsize=0)
            owned['process'] = p
            record.update(started=True,pid=p.pid,processGroup=p.pid)
        if private_input is not None:
            check(len(private_input) <= 256, 'private-pipe-input-bound')
            check(p.stdin.write(private_input) == len(private_input), 'actual-private-pipe-write-incomplete')
            p.stdin.close()
            record['privateStdinBytes'] += len(private_input)
        return owned

    def wait(self, owned, seconds):
        deadline = time.monotonic() + seconds
        while True:
            self.bounds()
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                owned['record']['timedOut'] = True
                raise Refusal('actual-child-wait-deadline')
            try:
                code = owned['process'].wait(timeout=min(0.1, remaining))
                owned['record'].update(actualWaitReturned=True,exitCode=code)
                return code
            except subprocess.TimeoutExpired:
                pass

    def marker(self, owned, expected, seconds):
        deadline = time.monotonic()+seconds
        expected = expected.encode('ascii')
        while True:
            check(time.monotonic() < deadline, 'normal-service-marker-deadline')
            self.bounds()
            with owned['stdout'].open('rb') as handle:
                handle.seek(owned['markerOffset'])
                data = handle.read(65536)
            owned['markerOffset'] += len(data)
            parts = (owned['markerTail']+data).split(b'\n')
            owned['markerTail'] = parts.pop()
            check(len(owned['markerTail']) <= 4096, 'normal-service-output-line-bound')
            for line in parts:
                if line == expected:
                    owned['record'].setdefault('observedMarkers',[]).append(expected.decode())
                    return
            check(owned['process'].poll() is None, 'normal-service-exited-before-marker')
            time.sleep(0.05)

    def stop_service(self, owned, marker):
        if not owned['record']['normalStopPipeSent']:
            owned['record']['normalStopPipeSent'] = True  # A failed send is never retried as clean.
            check(owned['process'].stdin.write(b'STOP\n') == 5, 'actual-normal-stop-pipe-write-incomplete')
            owned['process'].stdin.close()
            owned['record']['privateStdinBytes'] += 5
        self.marker(owned, marker, 30)
        check(self.wait(owned, 30) == 0, 'normal-service-stop-exit')

    def retire_all(self):
        for owned in reversed(self.live):
            p, r = owned['process'], owned['record']
            if p is None:
                continue
            if p.poll() is None:
                if owned['service'] and not r['normalStopPipeSent']:
                    try:
                        r['normalStopPipeSent'] = True
                        check(p.stdin.write(b'STOP\n') == 5, 'actual-cleanup-stop-pipe-write-incomplete')
                        p.stdin.close(); r['privateStdinBytes'] += 5
                    except BaseException:
                        r['normalStopPipeFailure'] = True
                try:
                    self.wait(owned, 5)
                except BaseException:
                    if p.poll() is None:
                        r['forcedTermination'] = True
                        os.killpg(p.pid, signal.SIGTERM)
                    try:
                        self.wait(owned, 5)
                    except BaseException:
                        if p.poll() is None:
                            r['killSent'] = True
                            os.killpg(p.pid, signal.SIGKILL)
            if not r['actualWaitReturned']:
                code = p.wait(timeout=5)
                r.update(actualWaitReturned=True,exitCode=code)
            if p.stdin is not None and not p.stdin.closed:
                p.stdin.close()
        return all(not r['started'] or r['actualWaitReturned'] for r in self.records)



def export_normal_javac(children, record):
    """Preserve only public source-only javac diagnostics after actual process wait."""
    candidates = [v for v in children.live if v['record']['role'] == 'normal-javac']
    check(len(candidates) <= 1, 'one-normal-javac-owner-required')
    result = {'started':False,'actualWaitReturned':False,'exitCode':None,'exported':False,'files':{}}
    record['publicJavacDiagnostics'] = result
    if not candidates or not candidates[0]['record']['started']:
        return
    owner = candidates[0]
    actual = owner['record']
    result.update(started=True,actualWaitReturned=actual['actualWaitReturned'],exitCode=actual['exitCode'])
    check(record['allOwnedChildrenWaited'] and actual['actualWaitReturned'], 'javac-diagnostics-require-actual-wait')
    for stream in ('stdout','stderr'):
        name = 'normal-javac.'+stream
        source = owner[stream]
        result.setdefault('observedBytes',{})[name] = source.stat().st_size
        data = read_file(source,1048576,'0o600')
        with (OUTPUT/name).open('xb') as target:
            target.write(data)
        result['files'][name] = {'bytes':len(data),'sha256':sha(data),'mode':'0o600'}
    result['exported'] = True


DIAGNOSTIC_ROLES = ('nn','dn','client')
DIAGNOSTIC_STREAMS = ('stdout','stderr')
PUBLIC_DIAGNOSTIC_PACKAGES = (
    'java.','javax.','jdk.internal.','sun.security.','com.sun.security.',
    'org.ietf.jgss.','org.apache.hadoop.','org.eclipse.jetty.','org.apache.commons.',
    'org.apache.http.','org.slf4j.','org.apache.log4j.','org.apache.logging.log4j.','prisena.fixture.',
)
NN_DIAGNOSTIC_MARKERS = ('PRISENA_NORMAL_NN_CREATE_RETURNED','PRISENA_NORMAL_NN_STOP_JOIN_RETURNED')


def public_diagnostic_class(value):
    return (len(value) <= 255 and any(value.startswith(p) for p in PUBLIC_DIAGNOSTIC_PACKAGES)
            and re.fullmatch(r'(?:[A-Za-z_$][A-Za-z0-9_$]*\.)+[A-Za-z_$][A-Za-z0-9_$]*',value) is not None)


def diagnostic_line(raw, result):
    """Only anchored public identifiers are retained; no message/thread/module/path text."""
    text = raw.decode('utf-8',errors='replace').strip(' \t\r')
    exception = re.match(r'^(?:(?:Caused by:|Suppressed:)\s+|Exception in thread "[^"\r\n]{0,128}"\s+)?'
                         r'([A-Za-z_$][A-Za-z0-9_$.]{0,254})(?=[:(\s]|$)',text)
    if exception:
        name = exception.group(1)
        if public_diagnostic_class(name) and name.endswith(('Exception','Error','Throwable')):
            if name not in result['exceptionClasses']:
                if len(result['exceptionClasses']) < 64: result['exceptionClasses'].append(name)
                else: result['classLimitReached'] = True
    frame = re.fullmatch(r'at ([A-Za-z0-9_$.@/<>-]{1,512})\(([^()\r\n]{1,192})\)',text)
    if frame:
        owner, _, method = frame.group(1).rsplit('/',1)[-1].rpartition('.')
        method_valid = re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_$]{0,127}|<init>|<clinit>',method) is not None
        source = re.fullmatch(r'([A-Za-z_$][A-Za-z0-9_$-]{0,122}\.java):([0-9]{1,10})',frame.group(2))
        location = None
        if source and int(source.group(2)) <= 2147483647:
            location = {'sourceFile':source.group(1),'line':int(source.group(2))}
        elif frame.group(2) in ('Unknown Source','Native Method'):
            location = {'sourceFile':None,'line':None}
        if public_diagnostic_class(owner) and method_valid and location is not None:
            if len(result['frames']) < 128:
                result['frames'].append({'className':owner,'methodName':method,**location})
            else: result['frameLimitReached'] = True
    logger = re.match(r'^(?:[0-9]{4}-[0-9]{2}-[0-9]{2}[ T][0-9:.,+Z-]{8,32}\s+)?'
                      r'(?:\[[^\]\r\n]{0,128}\]\s+)?'
                      r'(TRACE|DEBUG|INFO|WARN|ERROR|FATAL)\s+([A-Za-z_$][A-Za-z0-9_$.]{0,254})(?::|\s+-)',text)
    if logger and public_diagnostic_class(logger.group(2)):
        event = {'loggerClass':logger.group(2),'level':logger.group(1)}
        if event not in result['loggerEvents']:
            if len(result['loggerEvents']) < 64: result['loggerEvents'].append(event)
            else: result['loggerLimitReached'] = True


def diagnostic_log(path, budget, role, result):
    """Hash under the existing16MiB/file bound; parse at most4MiB/role total."""
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink()
          and stat.S_IMODE(before.st_mode) == 0o600 and before.st_size <= 16777216,
          'service-diagnostic-raw-file-bound')
    digest = hashlib.sha256()
    total = scanned = 0
    tail = b''
    discard_line = False
    with path.open('rb') as handle:
        while True:
            raw = handle.read(65536)
            if not raw: break
            total += len(raw)
            check(total <= 16777216,'service-diagnostic-raw-file-bound')
            digest.update(raw)
            selected = raw[:budget[role]]
            budget[role] -= len(selected)
            scanned += len(selected)
            if not selected: continue
            lines = (tail+selected).split(b'\n')
            tail = lines.pop()
            for line in lines:
                if discard_line:
                    discard_line = False
                    continue
                if len(line) > 4096: result['longLinesSkipped'] += 1
                else: diagnostic_line(line,result)
            if discard_line: tail = b''
            elif len(tail) > 4096:
                result['longLinesSkipped'] += 1
                discard_line = True
                tail = b''
    after = path.lstat()
    identity = lambda v:(v.st_dev,v.st_ino,v.st_mode,v.st_size,v.st_mtime_ns,v.st_ctime_ns)
    check(identity(before) == identity(after) and total == before.st_size,'service-diagnostic-raw-file-changed')
    if scanned == total and tail and not discard_line: diagnostic_line(tail,result)
    result['scanTruncated'] |= scanned < total
    return {'bytes':total,'sha256':digest.hexdigest(),'scannedBytes':scanned}


def collect_service_diagnostics(children,record,budget):
    diagnostics = {'schema':'prisena-normal-service-diagnostics-v1','complete':False,'roles':{}}
    record['sanitizedServiceDiagnostics'] = diagnostics
    for role in DIAGNOSTIC_ROLES:
        diagnostics['roles'][role] = {'started':False,'actualWaitReturned':False,'exitCode':None,
            'collected':False,'rawLogs':{},'scannedBytes':4194304-budget[role],
            'exceptionClasses':[],'frames':[],'loggerEvents':[],
            'classLimitReached':False,'frameLimitReached':False,'loggerLimitReached':False,
            'scanTruncated':False,'longLinesSkipped':0}
    check(record['allOwnedChildrenWaited'],'service-diagnostics-require-all-actual-waits')
    for role in DIAGNOSTIC_ROLES:
        result = diagnostics['roles'][role]
        candidates = [v for v in children.live if v['record']['role'] == role]
        check(len(candidates) <= 1,'one-known-service-owner-required')
        if candidates and candidates[0]['record']['started']:
            owner = candidates[0]
            actual = owner['record']
            result.update(started=True,actualWaitReturned=actual['actualWaitReturned'],exitCode=actual['exitCode'])
            check(actual['actualWaitReturned'],'service-diagnostics-require-actual-owner-wait')
            try:
                for stream in DIAGNOSTIC_STREAMS:
                    result['rawLogs'][stream] = diagnostic_log(owner[stream],budget,role,result)
            finally:
                result['scannedBytes'] = 4194304-budget[role]
        result['scannedBytes'] = 4194304-budget[role]
        result['collected'] = True
    diagnostics['complete'] = True


def nn_marker_timeout_observation(owner,helper,budget,record):
    """Fixed PID/port/marker observations only; this never retries a service operation."""
    result = {'schema':'prisena-normal-nn-marker-timeout-v1','processExited':False,
        'portsObservationComplete':False,'pidOwnedTcp19100':False,'pidOwnedTcp19971':False,
        'markerCountsComplete':False,'markerScanBytes':0,'stdoutBytesAtObservation':0,
        'knownMarkerCounts':{name:0 for name in NN_DIAGNOSTIC_MARKERS}}
    record['nnStartupTimeoutObservation'] = result
    result['processExited'] = owner['process'].poll() is not None
    if not result['processExited']:
        try:
            sockets = helper.bound_sockets(owner['process'].pid)
            ports = {int(v['local'].split(':')[1],16) for v in sockets if v['protocol'] == 'tcp'
                     and v['state'] == '0A' and v['local'].split(':')[0] == '0100007F'}
            result.update(portsObservationComplete=True,pidOwnedTcp19100=19100 in ports,pidOwnedTcp19971=19971 in ports)
        except (OSError,helper.FixtureFailure):
            pass  # Unknown is explicit in portsObservationComplete; no raw error/path is retained.
    path = owner['stdout']
    before = path.lstat()
    result['stdoutBytesAtObservation'] = before.st_size
    check(stat.S_ISREG(before.st_mode) and not path.is_symlink() and before.st_size <= 16777216,
          'nn-marker-observation-file-bound')
    limit = min(65536,budget['nn'])
    with path.open('rb') as handle: raw = handle.read(limit)
    budget['nn'] -= len(raw)
    result['markerScanBytes'] = len(raw)
    after = path.lstat()
    identity = lambda v:(v.st_dev,v.st_ino,v.st_mode,v.st_size,v.st_mtime_ns,v.st_ctime_ns)
    result.update(processExited=owner['process'].poll() is not None,markerScanBytes=len(raw),
        stdoutBytesAtObservation=before.st_size,
        markerCountsComplete=before.st_size <= limit and identity(before) == identity(after))
    lines = raw.splitlines()
    if before.st_size > len(raw) and raw and not raw.endswith(b'\n'): lines = lines[:-1]
    for name in NN_DIAGNOSTIC_MARKERS: result['knownMarkerCounts'][name] = lines.count(name.encode('ascii'))
    return result


def imported(path, name, expected):
    source = read_file(path)
    check(sha(source) == expected, 'audited-definition-hash')
    check(name != '__main__', 'definition-module-must-not-run-main')
    module = types.ModuleType(name)
    module.__file__ = str(path)
    exec(compile(source, str(path), 'exec', dont_inherit=True), module.__dict__)
    return module


def class_facts():
    result = {}
    for p in sorted(CODE.rglob('*')):
        check(not p.is_symlink(), 'normal-class-symlink')
        if p.is_file():
            data = read_file(p, 262144)
            check(p.suffix == '.class' and len(result) < 64, 'normal-class-file-bound')
            result[str(p.relative_to(CODE))] = {'sha256':sha(data),'bytes':len(data)}
    check(result and sum(v['bytes'] for v in result.values()) <= 1048576, 'normal-class-aggregate')
    return result


def public_result(path):
    data = read_file(path, 16777216)
    rows = [v[len(b'PRISENA_NORMAL_CLIENT '):] for v in data.splitlines() if v.startswith(b'PRISENA_NORMAL_CLIENT ')]
    check(len(rows) == 1 and len(rows[0]) <= 8192, 'one-bounded-public-client-result')
    value = decoded(rows[0])
    check(set(value) == set(TRUE_PUBLIC+FALSE_PUBLIC+COUNT_PUBLIC+TEXT_PUBLIC+('passed',)), 'public-client-schema-fields')
    check(all(type(value[n]) is bool for n in TRUE_PUBLIC+FALSE_PUBLIC+('passed',))
          and all(type(value[n]) is int and 0 <= value[n] <= 1048576 for n in COUNT_PUBLIC), 'public-client-field-types')
    check(value['schema'] == 'prisena-two-tcp-normal-client-v1' and value['passed'] is True
          and all(value[n] is True for n in TRUE_PUBLIC) and all(value[n] is False for n in FALSE_PUBLIC)
          and value['failureClass'] == '' and value['stage'] == 'normal-public-coexistence-complete'
          and value['expectedOracleSha256'] == '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
          and value['expectedFileBytes'] == 346300 and value['blocks'] == 6
          and value['ordinaryRangeReads'] == value['gssRangeReads'] == 5
          and value['gssBlockReads'] == value['gssAckWrites'] == 7
          and 14 <= value['gssPackets'] <= 3584 and 0 < value['gssChecksumChunks'] <= 458752
          and 0 < value['gssWraps'] <= 4096 and 0 < value['gssUnwraps'] <= 4096
          and 0 < value['maxReceivedToken'] <= 512, 'normal-public-client-not-observed')
    return value


def class_origins(cohort):
    observed = {}
    for role, classes in cohort['runtimeClasses'].items():
        raw = read_file(STATE/('classes-'+role+'.log'), 16777216).decode('utf-8')
        actual = {}
        for name, source in classes.items():
            rows = [line.split(' source:',1)[1].strip() for line in raw.splitlines()
                    if name+' source:' in line and line.split(' source:',1)[0].endswith(name)]
            check(rows == [source], 'actual-runtime-class-origin')
            actual[name] = source
        observed[role] = actual
    return observed


def java_arguments(cohort, role, main, heap):
    args = ['/opt/java/openjdk/bin/java','-Xshare:off','-Xms32m','-Xmx'+heap,'-XX:ActiveProcessorCount=2',
        '-XX:+ExitOnOutOfMemoryError','-XX:ErrorFile=/state/fixture/fatal-'+role+'.log',
        '-Xlog:class+load=info:file=/state/fixture/classes-'+role+'.log:uptime,level,tags',
        '-Djava.net.preferIPv4Stack=true','-Djavax.security.auth.useSubjectCredsOnly=true',
        '-Dsun.security.jgss.native=false','-Dsun.security.krb5.disableReferrals=true',
        '-Djava.security.krb5.conf=/state/fixture/krb5.conf','-Dhadoop.log.dir=/state/fixture',
        '--add-modules','jdk.security.auth,jdk.security.jgss']
    paths = [str(CODE),str(CONF)]
    if role == 'dn':
        for module in ('java.security.jgss','jdk.security.jgss'):
            args += ['--patch-module',module+'=/input/modules/'+module+'-prototype.jar']
        paths += ['/input/server/dual-listener.jar','/input/server/receiver-only.jar']
    paths += cohort['hadoop']['classpath']
    return args+['-classpath',':'.join(paths),main]


def main():
    os.umask(0o077)
    record = {'schema':'prisena-two-tcp-normal-runtime-v1','passed':False,'phase':'normal-real-nn-dn',
        'stage':'input-admission','children':[],'normalStorageCoexistenceObserved':False,
        'allOwnedChildrenWaited':False,'credentialStateRemoved':False,'forcedChildTerminationObserved':False,
        'actualNn20Qualified':False,'ordinaryTcpReuseQualified':False,'fullAuthenticationQualified':False,
        'fullSourceNativeClosureQualified':False,'fundingQualified':False,'applicationAcceptance':False,
        'actualPythonFlags':{'isolated':sys.flags.isolated,'dontWriteBytecode':sys.dont_write_bytecode}}
    children = helper = None
    cohort = before = inputs_before = classes_before = None
    state_owned = code_owned = conf_owned = False
    nn = dn = kdc = None
    diagnostic_budget = {role:4194304 for role in DIAGNOSTIC_ROLES}
    try:
        check(sys.flags.isolated == 1 and sys.dont_write_bytecode is True, 'isolated-no-bytecode-python-required')
        check(len(sys.argv) == 1, 'driver-takes-no-arguments')
        cohort, inputs_before = input_checks(INPUT, COHORT_SHA256)
        record['inputBefore'] = inputs_before
        helper = imported(INPUT/'reused/normal-helper.py','_prisena_owned_normal_definitions',HELPER_SHA256)
        before = runtime_facts(cohort, helper)
        record['runtimeBefore'] = before
        check(all(not p.exists() and not p.is_symlink() for p in (STATE,CONF,CODE)), 'fresh-owned-private-directories-required')
        STATE.mkdir(mode=0o700); state_owned = True
        CODE.mkdir(mode=0o700); code_owned = True
        children = Children(record['children'])
        configuration = imported(INPUT/'configuration.py','_prisena_normal_configuration',
            cohort['repositoryInputs']['configuration.py']['sha256'])
        record['stage'] = 'private-configuration'
        conf_owned = True  # Exclusive fresh namespace reserved before partial generator creation.
        generated = configuration.prepare(secrets.token_hex(32))
        # TLS password and password-bearing SSL XML identities stay private too.
        record['nonsecretConfiguration'] = [v for v in generated if Path(v['path']).name in
            ('krb5.conf','kdc.conf','core-site.xml','hdfs-site.xml')]
        check(configuration.REALM == cohort['realm'], 'normal-fixture-realm')
        native = dict(cohort['nativeEnvironment'])
        environment = {'PATH':'/usr/bin:/bin','LANG':'C','HOME':'/state/fixture/empty-home'}
        record['stage'] = 'normal-consumer-compile'
        empty = STATE/'empty-source'; empty.mkdir(mode=0o700)
        javac = children.start('normal-javac',['/opt/java/openjdk/bin/javac','-J-Xmx384m','--release','17',
            '-encoding','UTF-8','-g:source,lines','-proc:none','-implicit:none','-Xlint:all','-Werror',
            '-sourcepath',str(empty),'-classpath',':'.join(cohort['hadoop']['classpath']),'-d',str(CODE),
            *[str(INPUT/name) for name in cohort['javaSources']]], environment)
        check(children.wait(javac, 40) == 0 and javac['stderr'].stat().st_size == 0
              and javac['stdout'].stat().st_size == 0, 'actual-normal-java-compile-refused')
        classes_before = class_facts(); record['consumerClassesBefore'] = classes_before
        check(set(classes_before) == set(cohort['expectedConsumerClasses']), 'actual-normal-class-set')
        record['stage'] = 'private-native-database'
        master = secrets.token_hex(32).encode('ascii')
        database = children.start('database-create',['/usr/sbin/kdb5_util','-r',cohort['realm'],'-d',str(STATE/'principal'),
            '-k','aes256-cts-hmac-sha384-192','-sf',str(STATE/'stash'),'create','-s'],native,master+b'\n'+master+b'\n')
        del master
        check(children.wait(database, 10) == 0, 'private-normal-database-create-refused')
        for role, principal in cohort['principals'].items():
            base = ['/usr/sbin/kadmin.local','-r',cohort['realm'],'-p','fixture-admin@'+cohort['realm'],
                    '-d',str(STATE/'principal')]
            creation = children.start(role+'-add',base+['addprinc','-randkey','-e','aes256-cts-hmac-sha384-192:normal',
                '+requires_preauth','-allow_forwardable','-allow_proxiable',principal],native)
            check(children.wait(creation, 10) == 0, 'private-normal-principal-create-refused')
            extraction = children.start(role+'-export',base+['ktadd','-k',str(STATE/(role+'.keytab')),'-norandkey',principal],native)
            check(children.wait(extraction, 10) == 0, 'private-normal-keytab-export-refused')
            record.setdefault('keytabMetadata',{})[role] = helper.keytab_metadata(STATE/(role+'.keytab'),principal)
        record['stage'] = 'private-normal-tls-store'
        tls = children.start('tls-keytool',['/opt/java/openjdk/bin/keytool','-genkeypair','-alias','localhost',
            '-dname','CN=localhost','-ext','SAN=dns:localhost,ip:127.0.0.1','-keyalg','RSA','-keysize','2048',
            '-validity','7','-storetype','PKCS12','-keystore',str(STATE/'localhost.p12'),
            '-storepass:file',str(STATE/'tls-password'),'-keypass:file',str(STATE/'tls-password'),'-noprompt'],environment)
        check(children.wait(tls, 20) == 0, 'private-normal-tls-create-refused')
        record['stage'] = 'normal-kdc'
        kdc = children.start('kdc',['/usr/sbin/krb5kdc','-n','-r',cohort['realm'],'-d',str(STATE/'principal')],native)
        record['actualKdcPidOwnedSockets'] = helper.kdc_ready(kdc)
        record['stage'] = 'normal-nn-format'
        formatter = children.start('nn-format',java_arguments(cohort,'format','org.apache.hadoop.hdfs.server.namenode.NameNode','384m')
            + ['-format','-force','-nonInteractive'],environment)
        check(children.wait(formatter, 40) == 0, 'normal-nn-format-refused')
        record['stage'] = 'normal-nn-start'
        nn = children.start('nn',java_arguments(cohort,'nn','prisena.fixture.NormalNameNodeService','384m'),environment,service=True)
        try:
            children.marker(nn,'PRISENA_NORMAL_NN_CREATE_RETURNED',40)
        except Refusal as failure:
            if failure.code == 'normal-service-marker-deadline':
                try:
                    nn_marker_timeout_observation(nn,helper,diagnostic_budget,record)
                except BaseException as observation_error:
                    record['nnTimeoutObservationFailureType'] = type(observation_error).__name__
            raise
        record['stage'] = 'normal-dual-dn-start'
        dn = children.start('dn',java_arguments(cohort,'dn','prisena.fixture.NormalDataNodeService','512m'),environment,service=True)
        children.marker(dn,'PRISENA_NORMAL_DN_CREATE_RETURNED',40)
        for role, owned, ports in [('nn',nn,{19100,19971}),('dn',dn,{19965,19966,19967,19968,19969})]:
            sockets = helper.bound_sockets(owned['process'].pid)
            record.setdefault('actualServicePidOwnedSockets',{})[role] = sockets
            listening = [v for v in sockets if v['protocol'] in ('tcp','tcp6') and v['state'] == '0A']
            check(all(v['protocol'] == 'tcp' and v['local'].split(':')[0] == '0100007F' for v in listening),
                  'unexpected-nonloopback-service-listener')
            observed_ports = {int(v['local'].split(':')[1],16) for v in listening}
            check(ports == observed_ports, 'actual-loopback-service-listeners-not-observed')
        record['stage'] = 'normal-public-client'
        client = children.start('client',java_arguments(cohort,'client','prisena.fixture.CoexistenceNormal','256m')
            + ['/input/oracle.parquet','/prisena-tests/coexistence-owned/proof.parquet',
               cohort['principals']['coexist'],str(STATE/'coexist.keytab')],environment)
        check(children.wait(client, 90) == 0, 'normal-public-client-refused')
        record['publicConsumer'] = public_result(client['stdout'])
        record['actualClassOrigins'] = class_origins(cohort)
        record['stage'] = 'normal-dn-shutdown'
        children.stop_service(dn,'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED')
        record['stage'] = 'normal-nn-stop-join'
        children.stop_service(nn,'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED')
        record['stage'] = 'normal-kdc-stop'
        kdc['record']['normalStopSignalSent'] = True
        os.killpg(kdc['process'].pid, signal.SIGTERM)
        check(children.wait(kdc, 10) == 0, 'normal-kdc-stop-exit')
        record['normalStorageCoexistenceObserved'] = True
        record['passed'] = True
        record['stage'] = 'normal-storage-coexistence-observed'
    except BaseException as error:
        record['failure'] = {'type':type(error).__name__,'code':error.code if isinstance(error,Refusal) else 'noncheck-exception'}
        record['passed'] = False
    finally:
        if children is not None:
            try:
                record['allOwnedChildrenWaited'] = children.retire_all()
                record['forcedChildTerminationObserved'] = any(v.get('forcedTermination') or v['killSent'] for v in record['children'])
                record['allOwnedChildrenExitedZero'] = all(v['actualWaitReturned'] and v['exitCode'] == 0 for v in record['children'])
            except BaseException as error:
                record['retirementFailureType'] = type(error).__name__
                record['passed'] = False
        try:
            if children is not None:
                collect_service_diagnostics(children,record,diagnostic_budget)
        except BaseException as diagnostic_error:
            record['serviceDiagnosticsFailureType'] = type(diagnostic_error).__name__
            record['serviceDiagnosticsFailureCode'] = diagnostic_error.code if isinstance(diagnostic_error,Refusal) else 'noncheck-exception'
            record['passed'] = False
        try:
            if children is not None:
                export_normal_javac(children,record)
        except BaseException as error:
            record['compileDiagnosticsExportFailureType'] = type(error).__name__
            record['passed'] = False
        try:
            if before is not None:
                record['runtimeAfter'] = runtime_facts(cohort,helper)
                check(before == record['runtimeAfter'], 'runtime-before-after-changed')
            if inputs_before is not None:
                after_cohort, record['inputAfter'] = input_checks(INPUT,COHORT_SHA256)
                check(cohort == after_cohort and inputs_before == record['inputAfter'], 'source-before-after-changed')
            if classes_before is not None:
                record['consumerClassesAfter'] = class_facts()
                check(record['consumerClassesAfter'] == classes_before, 'consumer-classes-changed')
        except BaseException as error:
            record['postcheckFailureType'] = type(error).__name__
            record['passed'] = False
        try:
            if record['allOwnedChildrenWaited']:
                if state_owned and STATE.exists(): shutil.rmtree(STATE)
                if code_owned and CODE.exists(): shutil.rmtree(CODE)
                if conf_owned and CONF.exists(): shutil.rmtree(CONF)
                record['credentialStateRemoved'] = all(not p.exists() and not p.is_symlink() for p in (STATE,CODE,CONF))
        except BaseException as error:
            record['stateRemovalFailureType'] = type(error).__name__
            record['passed'] = False
        record['passed'] = bool(record['passed'] and record.get('sanitizedServiceDiagnostics',{}).get('complete') is True
            and record.get('publicJavacDiagnostics',{}).get('exported') is True
            and record['publicJavacDiagnostics']['actualWaitReturned'] is True
            and record['publicJavacDiagnostics']['exitCode'] == 0
            and record['normalStorageCoexistenceObserved']
            and record['allOwnedChildrenWaited'] and record.get('allOwnedChildrenExitedZero') is True
            and not record['forcedChildTerminationObserved'] and record['credentialStateRemoved'])
        data = (json.dumps(record,indent=2)+'\n').encode()
        check(len(data) <= 1048576, 'sanitized-normal-receipt-bound')
        (OUTPUT/'fixture-result.json').write_bytes(data)
    print(json.dumps({'passed':record['passed'],'normalStorageCoexistenceObserved':record['normalStorageCoexistenceObserved']}))
    sys.exit(0 if record['passed'] else 1)


if __name__ == '__main__':
    main()
