#!/usr/bin/env python3
"""Author-only normal healthy-RED fixture. Execution needs separate root review."""
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import stat
import struct
import subprocess
import time
import zipfile

INPUT = Path('/input')
STATE = Path('/state/fixture')
CODE = Path('/tmp/fixture-code')
OUTPUT = Path('/owned-output')
PRIVATE_LOG_LIMIT = 1048576
FIXED_FAILURES = frozenset({
    'JAR entry refused',
    'JAR expanded-byte ceiling exceeded',
    'JAR names not unique/bounded',
    'KDC TCP socket not listening',
    'KDC UDP socket not bound',
    'KDC is not exact loopback-only',
    'RED context source is not pristine',
    'RED source-case gate differs',
    'actual fixture key metadata differs',
    'actual fixture principal differs',
    'actual loaded class/module origin differs',
    'consumer artifact symlink refused',
    'consumer class size exceeds bound',
    'consumer classes changed',
    'exact PID-owned loopback socket readiness not observed',
    'exact input snapshot differs',
    'exact phase-A JAR class entries differ',
    'exact phase-A JAR identity differs',
    'exact phase-A receipt differs',
    'exact public-consumer class set differs',
    'exact single fixture key entry differs',
    'finite Java diagnostic fields differ',
    'finite proc socket table ceiling exceeded',
    'fixture key payload boundary differs',
    'fixture keytab string bound differs',
    'fixture keytab truncated',
    'fixture keytab version differs',
    'fixture principal component count differs',
    'foreground KDC exited before readiness',
    'fresh bounded fixture keytab required',
    'fresh keytab entry length differs',
    'fresh private fixture state required',
    'genuine healthy missing-feature RED not observed',
    'local random fixture principal creation failed',
    'metadata query unexpectedly returned',
    'owned child deadline exceeded',
    'phase-A artifact source receipt differs',
    'phase-A source-change binding differs',
    'pinned runtime path differs',
    'pinned runtime size differs',
    'pinned runtime/tool file differs',
    'private class-load trace bound exceeded',
    'private database creation failed',
    'private diagnostic ceiling exceeded',
    'private fixture keytab extraction failed',
    'private pipe input exceeds selected bound',
    'public consumer compilation failed',
    'public consumer failed',
    'public consumer output shape differs',
    'public consumer result schema differs',
    'runtime input changed',
    'sanitized fixture receipt exceeds512KiB',
    'snapshot exceeds4MiB',
    'snapshot input changed',
    'source inventory differs',
    'source/artifact input changed',
    'static library candidate differs',
    'unexpected JAR directory',
    'unexpected SASL class loaded',
    'unsafe JAR path',
})


def sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(65536), b''):
            value.update(block)
    return value.hexdigest()


class FixtureFailure(Exception):
    def __init__(self, fixed_code):
        self.code = fixed_code if fixed_code in FIXED_FAILURES else "unclassified-check"
        super().__init__(self.code)


def check(condition, fixed_message):
    if not condition:
        raise FixtureFailure(fixed_message)


def jar_facts(path, expected):
    check(sha(path) == expected['sha256'], 'exact phase-A JAR identity differs')
    entries = {}
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        check(len(names) == len(set(names)) and len(names) <= 48, 'JAR names not unique/bounded')
        total = 0
        for info in archive.infolist():
            check(not info.filename.startswith('/') and '..' not in Path(info.filename).parts,
                  'unsafe JAR path')
            if info.is_dir():
                check(any(n.startswith(info.filename) for n in expected['entries']), 'unexpected JAR directory')
                continue
            check(info.file_size <= 262144 and not stat.S_ISLNK(info.external_attr >> 16), 'JAR entry refused')
            total += info.file_size
            check(total <= 524288, 'JAR expanded-byte ceiling exceeded')
            entries[info.filename] = hashlib.sha256(archive.read(info)).hexdigest()
    check(entries == expected['entries'], 'exact phase-A JAR class entries differ')
    return {'sha256': sha(path), 'entries': entries}


def input_facts(cohort):
    declared = json.loads((INPUT/'input-manifest.json').read_text())
    actual = {str(p.relative_to(INPUT)) for p in INPUT.rglob('*') if p.is_file()}
    check(actual == set(declared)|{'input-manifest.json'}, 'exact input snapshot differs')
    for name, expected in declared.items():
        path = INPUT/name
        check(not path.is_symlink() and path.is_file() and sha(path) == expected['sha256']
              and path.stat().st_size == expected['bytes'], 'snapshot input changed')
    check(sum(v['bytes'] for v in declared.values()) <= 4194304, 'snapshot exceeds4MiB')
    check(sha(INPUT/'source-inventory.json') == cohort['sourceInventorySha256'], 'source inventory differs')
    for name, expected in cohort['phaseAReceipts'].items():
        check(sha(INPUT/'phase-a'/name) == expected, 'exact phase-A receipt differs')
    check(sha(INPUT/'phase-a/source-changes.json') == cohort['phaseACoreInputs']['source-changes.json'],
          'phase-A source-change binding differs')
    parent_result = json.loads((INPUT/'phase-a/result.json').read_text())
    check(parent_result['passed'] is True and parent_result['artifactBeforeAfterEqual'] is True
          and parent_result['productionJars'] == cohort['phaseAJars'], 'phase-A artifact source receipt differs')
    changes = json.loads((INPUT/'phase-a/source-changes.json').read_text())
    check(cohort['phase'] == 'healthy-red' and cohort['metadataCaseImplemented'] is False
          and changes['metadataCaseImplemented'] is False and changes['selectorImplemented'] is True
          and changes['selectedPrototypeSelector'] == cohort['metadataSelector'], 'RED source-case gate differs')
    context = next(v for v in changes['files'] if v['modulePath'].startswith('java.security.jgss/'))
    check(context['originalSha256'] == context['modifiedSha256'] ==
          '035837d2f9f6040113bc4403d94ae0f7802b6d8c738f116078b2a6030e54bb64'
          and context['changed'] is False, 'RED context source is not pristine')
    jars = {module: jar_facts(INPUT/'phase-a'/(module+'-prototype.jar'), expected)
            for module, expected in cohort['phaseAJars'].items()}
    return {'snapshotManifestSha256': sha(INPUT/'input-manifest.json'), 'jars': jars,
            'sourceInventorySha256': sha(INPUT/'source-inventory.json')}


def runtime_facts(cohort):
    tools = {}
    for name, expected in cohort['tools'].items():
        path = Path(name)
        check(path.is_file() and sha(path) == expected['sha256'], 'pinned runtime/tool file differs')
        if 'resolved' in expected:
            check(str(path.resolve()) == expected['resolved'], 'pinned runtime path differs')
        if 'bytes' in expected:
            check(path.stat().st_size == expected['bytes'], 'pinned runtime size differs')
        tools[name] = {'sha256': expected['sha256'], 'bytes': path.stat().st_size}
    libraries = {}
    for name, expected in cohort['staticLibraryCandidates'].items():
        check(Path(name).is_file() and sha(Path(name)) == expected, 'static library candidate differs')
        libraries[name] = expected
    return {'tools': tools, 'staticLibraryCandidatesNotRuntimeClosure': libraries}


class Children:
    """Own actual Popen handles and their private descriptors through real wait."""
    def __init__(self, records):
        self.records = records
        self.live = []

    def start(self, role, arguments, environment, input_bytes=None):
        record = {'role': role, 'arguments': arguments, 'started': False,
                  'actualWaitReturned': False, 'exitCode': None, 'timedOut': False,
                  'stdinPrivateBytes': 0 if input_bytes is None else len(input_bytes)}
        self.records.append(record)
        stdout = STATE/(role+'.stdout')
        stderr = STATE/(role+'.stderr')
        with stdout.open('xb') as out, stderr.open('xb') as err:
            process = subprocess.Popen(arguments, env=environment, cwd=STATE,
                stdin=subprocess.PIPE if input_bytes is not None else subprocess.DEVNULL,
                stdout=out, stderr=err, start_new_session=True)
        record.update(started=True, pid=process.pid, processGroup=process.pid)
        owned = {'process': process, 'record': record, 'stdout': stdout, 'stderr': stderr}
        self.live.append(owned)
        if input_bytes is not None:
            try:
                check(len(input_bytes) <= 256, 'private pipe input exceeds selected bound')
                process.stdin.write(input_bytes)
                process.stdin.close()
            except BaseException:
                if process.stdin and not process.stdin.closed:
                    process.stdin.close()
                raise
        return owned

    def diagnostic_bound(self, owned):
        check(all(p.stat().st_size <= PRIVATE_LOG_LIMIT for p in STATE.iterdir()
                  if p.is_file() and p.suffix in ('.stdout','.stderr','.log')),
              'private diagnostic ceiling exceeded')

    def wait(self, owned, seconds):
        process = owned['process']
        end = time.monotonic()+seconds
        while True:
            self.diagnostic_bound(owned)
            remaining = end-time.monotonic()
            if remaining <= 0:
                owned['record']['timedOut'] = True
                raise FixtureFailure('owned child deadline exceeded')
            try:
                code = process.wait(timeout=min(0.1, remaining))
                owned['record'].update(actualWaitReturned=True, exitCode=code)
                owned['record']['privateDiagnosticsEmpty'] = all(
                    p.stat().st_size == 0 for p in [owned['stdout'],owned['stderr']])
                return code
            except subprocess.TimeoutExpired:
                pass

    def retire_all(self):
        success = True
        for owned in reversed(self.live):
            process = owned['process']
            record = owned['record']
            try:
                if process.poll() is None:
                    record['termSent'] = True
                    os.killpg(process.pid, signal.SIGTERM)
                try:
                    code = process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    record['killSent'] = True
                    os.killpg(process.pid, signal.SIGKILL)
                    code = process.wait(timeout=5)
                record.update(actualWaitReturned=True, exitCode=code)
            except BaseException as error:
                record['retirementFailureType'] = type(error).__name__
                success = False
        return success and all(v['record']['actualWaitReturned'] for v in self.live)


def profiles(cohort):
    realm = cohort['realm']
    krb = f'''[libdefaults]
 default_realm = {realm}
 dns_lookup_kdc = false
 dns_lookup_realm = false
 dns_canonicalize_hostname = false
 canonicalize = false
 rdns = false
 forwardable = false
 proxiable = false
 default_tkt_enctypes = aes256-cts-hmac-sha384-192
 default_tgs_enctypes = aes256-cts-hmac-sha384-192
 permitted_enctypes = aes256-cts-hmac-sha384-192
 kdc_timeout = 2000
 max_retries = 1
 udp_preference_limit = 1
[realms]
 {realm} = {{
  kdc = 127.0.0.1:61189
 }}
[logging]
 default = FILE:/state/fixture/native-private.log
 admin_server = FILE:/state/fixture/native-private.log
 kdc = FILE:/state/fixture/native-private.log
'''
    kdc = f'''[realms]
 {realm} = {{
  database_module = fixture_db
  database_name = /state/fixture/principal
  key_stash_file = /state/fixture/stash
  master_key_type = aes256-cts-hmac-sha384-192
  supported_enctypes = aes256-cts-hmac-sha384-192:normal
  kdc_listen = 127.0.0.1:61189
  kdc_tcp_listen = 127.0.0.1:61189
  iprop_enable = false
 }}
[dbmodules]
 fixture_db = {{
  db_library = db2
  database_name = /state/fixture/principal
 }}
'''
    result = {}
    for name, content in [('krb5.conf',krb),('kdc.conf',kdc)]:
        path = STATE/name
        path.write_text(content)
        path.chmod(0o600)
        result[name] = {'sha256': sha(path), 'bytes': path.stat().st_size, 'mode': '0o600'}
    return result


def keytab_metadata(path, principal):
    """Read only fresh fixture framing/attributes; seek past secret key payload."""
    check(path.is_file() and not path.is_symlink() and path.stat().st_size <= 2048,
          'fresh bounded fixture keytab required')
    with path.open('rb') as stream:
        def take(size):
            data = stream.read(size)
            check(len(data) == size, 'fixture keytab truncated')
            return data
        def u16():
            return struct.unpack('>H', take(2))[0]
        def text():
            size = u16()
            check(0 < size <= 128, 'fixture keytab string bound differs')
            return take(size).decode('ascii')
        check(take(2) == b'\x05\x02', 'fixture keytab version differs')
        size = struct.unpack('>i', take(4))[0]
        check(0 < size <= 2042, 'fresh keytab entry length differs')
        end = stream.tell()+size
        count = u16()
        check(count in (1,2), 'fixture principal component count differs')
        realm = text()
        components = [text() for _ in range(count)]
        name_type = struct.unpack('>I', take(4))[0]
        take(4)  # Nonsecret write timestamp is not an identity/algorithm oracle.
        kvno = take(1)[0]
        enctype = u16()
        key_bytes = u16()
        check(enctype == 20 and key_bytes == 32 and name_type == 1, 'actual fixture key metadata differs')
        check(stream.tell()+key_bytes <= end, 'fixture key payload boundary differs')
        stream.seek(key_bytes, os.SEEK_CUR)  # Never read/hash/log the key payload.
        if stream.tell()+4 == end:
            full_kvno = struct.unpack('>I', take(4))[0]
            if full_kvno:
                kvno = full_kvno
        check(stream.tell() == end and not stream.read(1) and kvno > 0, 'exact single fixture key entry differs')
        actual = '/'.join(components)+'@'+realm
        check(actual == principal, 'actual fixture principal differs')
        return {'principal': actual, 'nameType': name_type, 'enctype': enctype,
                'keyBytes': key_bytes, 'kvno': kvno, 'entries': 1,
                'keyPayloadReadOrHashed': False, 'mode': oct(stat.S_IMODE(path.stat().st_mode))}


def bound_sockets(pid):
    owned = set()
    for fd in (Path('/proc')/str(pid)/'fd').iterdir():
        try:
            target = os.readlink(fd)
        except FileNotFoundError:
            continue
        match = re.fullmatch(r'socket:\[(\d+)\]', target)
        if match:
            owned.add(match.group(1))
    rows = []
    for protocol in ['udp','tcp','udp6','tcp6']:
        path = Path('/proc/net')/protocol
        raw = path.read_bytes()
        check(len(raw) <= 65536, 'finite proc socket table ceiling exceeded')
        for line in raw.decode('ascii').splitlines()[1:]:
            fields = line.split()
            if len(fields)>9 and fields[9] in owned:
                rows.append({'protocol': protocol, 'local': fields[1], 'remote': fields[2],
                             'state': fields[3], 'inode': fields[9]})
    return rows


def kdc_ready(owned):
    end = time.monotonic()+5
    while time.monotonic() < end:
        check(owned['process'].poll() is None, 'foreground KDC exited before readiness')
        rows = bound_sockets(owned['process'].pid)
        target = '0100007F:'+format(61189,'04X')
        if len(rows) == 2 and {r['protocol'] for r in rows} == {'udp','tcp'}:
            check(all(r['local'] == target for r in rows), 'KDC is not exact loopback-only')
            check(next(r['state'] for r in rows if r['protocol']=='tcp') == '0A', 'KDC TCP socket not listening')
            check(next(r['state'] for r in rows if r['protocol']=='udp') == '07', 'KDC UDP socket not bound')
            return rows
        time.sleep(0.02)
    raise FixtureFailure('exact PID-owned loopback socket readiness not observed')


def class_facts(cohort):
    result = {}
    for path in sorted(CODE.rglob('*')):
        check(not path.is_symlink(), 'consumer artifact symlink refused')
        if path.is_file():
            check(path.stat().st_size <= 65536, 'consumer class size exceeds bound')
            result[str(path.relative_to(CODE))] = {'sha256': sha(path), 'bytes': path.stat().st_size}
    check(set(result) == set(cohort['publicConsumerClasses']), 'exact public-consumer class set differs')
    return result


def class_origins():
    path = STATE/'class-load.log'
    check(path.stat().st_size <= PRIVATE_LOG_LIMIT, 'private class-load trace bound exceeded')
    text = path.read_text()
    expected = {
        'sun.security.jgss.krb5.Krb5Context': 'file:/input/phase-a/java.security.jgss-prototype.jar',
        'com.sun.security.jgss.InquireType': 'file:/input/phase-a/jdk.security.jgss-prototype.jar',
        'sun.security.jgss.GSSManagerImpl': 'jrt:/java.security.jgss',
        'sun.security.jgss.krb5.Krb5MechFactory': 'jrt:/java.security.jgss',
        'com.sun.security.auth.module.Krb5LoginModule': 'jrt:/jdk.security.auth',
    }
    result = {}
    for name, origin in expected.items():
        rows = [line.split(' source:',1)[1].strip() for line in text.splitlines()
                if name+' source:' in line and line.split(' source:',1)[0].endswith(name)]
        check(rows == [origin], 'actual loaded class/module origin differs')
        result[name] = origin
    check('com.sun.security.sasl.gsskerb.GssKrb5Server source:' not in text, 'unexpected SASL class loaded')
    return result


def main():
    os.umask(0o077)
    record = {'schema': 'prisena-jdk-genuine-healthy-red-fixture-v1', 'phase': 'healthy-red',
              'passed': False, 'children': [], 'credentialStateRemoved': False,
              'allOwnedChildrenWaited': False, 'metadataCaseImplemented': False,
              'greenMessageExecuted': False, 'saslHdfsExecuted': False,
              'expectedFailingQueryHarness': True, 'stage': 'input-binding',
              'fullRuntimeNativeClosureQualified': False, 'credentialErasureQualified': False}
    children = Children(record['children'])
    cohort = None
    before = None
    inputs_before = None
    state_owned = False
    code_owned = False
    try:
        cohort = json.loads((INPUT/'fixture-cohort.json').read_text())
        inputs_before = input_facts(cohort)
        record['stage'] = 'runtime-before'
        before = runtime_facts(cohort)
        record['inputBefore'] = inputs_before
        record['runtimeBefore'] = before
        check(not STATE.exists() and not CODE.exists(), 'fresh private fixture state required')
        STATE.mkdir(mode=0o700)
        state_owned = True
        (STATE/'home').mkdir(mode=0o700)
        CODE.mkdir(mode=0o700)
        code_owned = True
        record['stage'] = 'private-profiles'
        record['nonsecretProfiles'] = profiles(cohort)
        environment = dict(cohort['nativeEnvironment'])
        realm = cohort['realm']
        db = '/state/fixture/principal'
        record['stage'] = 'consumer-compile'
        compiler = children.start('consumer-compile', ['/opt/java/openjdk/bin/javac',
            '-J-Xmx128m','-source','17','-target','17','--system','/opt/java/openjdk',
            '--add-modules','jdk.security.auth,jdk.security.jgss','-proc:none','-implicit:none',
            '-encoding','UTF-8','-g:source,lines','-Xlint:all','-Werror',
            '--patch-module','jdk.security.jgss=/input/phase-a/jdk.security.jgss-prototype.jar',
            '-classpath',str(CODE),'-d',str(CODE),'/input/HealthyMetadataRed.java'],
            {'PATH':'/usr/bin:/bin','LANG':'C','HOME':str(STATE/'home')})
        check(children.wait(compiler,20) == 0 and compiler['record']['privateDiagnosticsEmpty'], 'public consumer compilation failed')
        record['consumerClassesBefore'] = class_facts(cohort)
        # The only plaintext credential input stays in a bounded private child pipe.
        record['stage'] = 'database-create'
        master = secrets.token_hex(32).encode('ascii')
        creation = children.start('database-create', ['/usr/sbin/kdb5_util','-r',realm,'-d',db,
            '-k','aes256-cts-hmac-sha384-192','-sf','/state/fixture/stash','create','-s'],
            environment, master+b'\n'+master+b'\n')
        del master
        check(children.wait(creation,10) == 0, 'private database creation failed')
        base = ['/usr/sbin/kadmin.local','-r',realm,'-p',cohort['adminPrincipal'],'-d',db]
        for role, principal in [('client',cohort['clientPrincipal']),('acceptor',cohort['acceptorPrincipal'])]:
            record['stage'] = role+'-add'
            creation = children.start(role+'-add', base+['addprinc','-randkey','-e',
                'aes256-cts-hmac-sha384-192:normal','+requires_preauth','-allow_forwardable',
                '-allow_proxiable',principal], environment)
            check(children.wait(creation,10) == 0, 'local random fixture principal creation failed')
            record['stage'] = role+'-export'
            extraction = children.start(role+'-export', base+['ktadd','-k',
                '/state/fixture/'+role+'.keytab','-norandkey',principal], environment)
            check(children.wait(extraction,10) == 0, 'private fixture keytab extraction failed')
            record.setdefault('keytabAttributes',{})[role] = keytab_metadata(STATE/(role+'.keytab'),principal)
        record['stage'] = 'kdc-start-and-bind'
        kdc = children.start('kdc', ['/usr/sbin/krb5kdc','-n','-r',realm,'-d',db], environment)
        record['actualKdcPidOwnedSockets'] = kdc_ready(kdc)
        record['stage'] = 'healthy-java'
        java = children.start('healthy-java', ['/opt/java/openjdk/bin/java','-Xms16m','-Xmx192m',
            '-XX:+ExitOnOutOfMemoryError','-XX:ErrorFile=/state/fixture/java-fatal.log',
            '-Xlog:class+load=info:file=/state/fixture/class-load.log:uptime,level,tags',
            '--add-modules','jdk.security.auth,jdk.security.jgss',
            '--patch-module','java.security.jgss=/input/phase-a/java.security.jgss-prototype.jar',
            '--patch-module','jdk.security.jgss=/input/phase-a/jdk.security.jgss-prototype.jar',
            '-Djavax.security.auth.useSubjectCredsOnly=true',
            '-Djava.security.krb5.conf=/state/fixture/krb5.conf',
            '-Dsun.security.krb5.disableReferrals=true',
            '-classpath',str(CODE),'HealthyMetadataRed'],
            {'PATH':'/usr/bin:/bin','LANG':'C','HOME':str(STATE/'home')})
        code = children.wait(java,45)
        # Only this exact producer's finite, nonsecret JSON can enter host output.
        check(java['stdout'].stat().st_size <= 4096 and java['stderr'].stat().st_size == 0,
              'public consumer output shape differs')
        observed = json.loads(java['stdout'].read_text())
        allowed = {'schema','passed','healthyEstablished','featureRed','cleanupReturned','stage',
                   'failureType','inquiryReturned','inquiryMajor','inquiryMinor','processingCalls','aggregateTokenBytes'}
        check(set(observed) == allowed and observed['schema'] == 'prisena-healthy-metadata-red-v1',
              'public consumer result schema differs')
        check(observed['stage'] in {'preconditions','client-login','acceptor-login','explicit-credentials',
              'public-contexts','normal-handshake','healthy-inquiry','feature-red-observed'}
              and (observed['failureType'] == '' or re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$]{0,127}',observed['failureType']))
              and all(type(observed[n]) is bool for n in ['passed','healthyEstablished','featureRed','cleanupReturned','inquiryReturned'])
              and all(type(observed[n]) is int for n in ['inquiryMajor','inquiryMinor','processingCalls','aggregateTokenBytes'])
              and -1 <= observed['inquiryMajor'] <= 100 and -(2**31) <= observed['inquiryMinor'] < 2**31
              and 0 <= observed['processingCalls'] <= 8 and 0 <= observed['aggregateTokenBytes'] <= 524288,
              'finite Java diagnostic fields differ')
        record['publicConsumer'] = observed
        check(observed['inquiryReturned'] is False, 'metadata query unexpectedly returned')
        check(observed['failureType'] == '' and observed['stage'] == 'feature-red-observed'
              and observed['passed'] is True and observed['healthyEstablished'] is True
              and observed['featureRed'] is True and observed['cleanupReturned'] is True
              and 1 <= observed['processingCalls'] <= 8 and 0 < observed['aggregateTokenBytes'] <= 524288,
              'genuine healthy missing-feature RED not observed')
        check(code == 0, 'public consumer failed')
        record['stage'] = 'class-origin-and-stability'
        record['actualClassModuleOrigins'] = class_origins()
        record['consumerClassesAfter'] = class_facts(cohort)
        check(record['consumerClassesBefore'] == record['consumerClassesAfter'], 'consumer classes changed')
        record['stage'] = 'healthy-feature-red-observed'
        record['passed'] = True
    except BaseException as error:
        # No exception message/cause/raw native diagnostic can expose credentials.
        record['failureType'] = type(error).__name__
        record['failureCode'] = error.code if isinstance(error,FixtureFailure) else 'noncheck-exception'
        record['passed'] = False
    finally:
        record['stateDirectoryCreatedByController'] = state_owned
        record['codeDirectoryCreatedByController'] = code_owned
        record['allOwnedChildrenWaited'] = children.retire_all()
        record['forcedChildTerminationObserved'] = any(v.get('killSent',False) for v in record['children'])
        if not record['allOwnedChildrenWaited'] or record['forcedChildTerminationObserved']:
            record['passed'] = False
        try:
            if cohort is not None and before is not None:
                record['runtimeAfter'] = runtime_facts(cohort)
                check(record['runtimeAfter'] == before, 'runtime input changed')
            if cohort is not None and inputs_before is not None:
                record['inputAfter'] = input_facts(cohort)
                check(record['inputAfter'] == inputs_before, 'source/artifact input changed')
        except BaseException as error:
            record['postCheckFailureType'] = type(error).__name__
            record['postCheckFailureStage'] = 'input-runtime-recheck'
            record['postCheckFailureCode'] = error.code if isinstance(error,FixtureFailure) else 'noncheck-exception'
            record['passed'] = False
        try:
            if record['allOwnedChildrenWaited']:
                if state_owned and STATE.exists():
                    shutil.rmtree(STATE)
                if code_owned and CODE.exists():
                    shutil.rmtree(CODE)
                record['credentialStateRemoved'] = not STATE.exists() and not CODE.exists()
            if not record['credentialStateRemoved']:
                record['passed'] = False
        except BaseException as error:
            record['privateStateCleanupFailureType'] = type(error).__name__
            record['privateStateCleanupFailureCode'] = 'private-state-cleanup-failed'
            record['passed'] = False
        data = (json.dumps(record,indent=2)+'\n').encode()
        check(len(data) <= 524288, 'sanitized fixture receipt exceeds512KiB')
        (OUTPUT/'fixture-result.json').write_bytes(data)
    print(json.dumps({'passed':record['passed'],'allOwnedChildrenWaited':record['allOwnedChildrenWaited'],
                      'credentialStateRemoved':record['credentialStateRemoved']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
