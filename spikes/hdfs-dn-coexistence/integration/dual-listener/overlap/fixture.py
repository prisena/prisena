#!/usr/bin/env python3
"""Excluded finite normal four-peer fixture; no import-time target operations."""
import sys
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import stat
import time
import types

BASE = Path('/input')
EXTRA = Path('/overlap-input')
OUTPUT = Path('/owned-output')
BASE_DRIVER_SHA256 = '69613bd499347b37d6140c10625ab41f420aa7e2b5d9668b888092108d4b805f'
BASE_COHORT_SHA256 = 'bf7316112f5d1476f13b1ba150095f07a27865b21e302f976e6076b7ea08eb13'
BASE_MANIFEST_SHA256 = 'b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c'
EXTRA_COHORT_SHA256 = 'bb0b64e38cbe3d71428ab26607d928eff9823053c68849a4589825a0691eccc9'
ROLES = ('stock-1', 'stock-2', 'gss-1', 'gss-2')
FILE = '/prisena-tests/coexistence-owned/proof.parquet'
RESOURCES = {'memoryBytes':3221225472, 'cpus':2, 'pids':512,
    'stateTmpfsBytes':402653184, 'tmpTmpfsBytes':134217728,
    'outerSeconds':360, 'killAfterSeconds':10}
PHASE_POLICY = {'readySeconds':30, 'groupSeconds':2, 'perCensusSeconds':1,
    'readerWaitSeconds':10, 'maxFdEntries':1024, 'maxFdLinkChars':4096,
    'maxProcTcpBytes':65536, 'maxTcpRows':512}
FALSE_SCOPES = ('ordinaryTcpReuseQualified', 'actualNn20Qualified',
    'fullAuthenticationQualified', 'fullSourceNativeClosureQualified', 'fundingQualified',
    'readerCredentialBoundaryQualified', 'applicationAcceptance',
    'lastClientStatusWriteQualified', 'lastServerAckConsumptionQualified')


class BootstrapRefusal(Exception):
    pass


def bootstrap_check(condition, code):
    if not condition:
        raise BootstrapRefusal(code)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def bootstrap_read(path, maximum, mode=0o644):
    for parent in path.parents:
        bootstrap_check(not parent.is_symlink(), 'source-parent-symlink')
    before = path.lstat()
    bootstrap_check(stat.S_ISREG(before.st_mode) and not path.is_symlink()
        and before.st_size <= maximum and stat.S_IMODE(before.st_mode) == mode,
        'bounded-source-file-required')
    with path.open('rb') as stream:
        raw = stream.read(maximum+1)
    after = path.lstat()
    identity = lambda x: (x.st_dev,x.st_ino,x.st_mode,x.st_size,x.st_mtime_ns,x.st_ctime_ns)
    bootstrap_check(len(raw) == before.st_size and identity(before) == identity(after),
                    'source-changed-during-read')
    return raw, {'sha256':digest(raw), 'bytes':len(raw), 'mode':oct(mode)}


def unique(pairs):
    result = {}
    for key, value in pairs:
        bootstrap_check(key not in result, 'duplicate-source-json-field')
        result[key] = value
    return result


def canonical(name):
    bootstrap_check(isinstance(name,str) and name and name != '.', 'source-name-required')
    value = Path(name)
    bootstrap_check(not value.is_absolute() and value.as_posix() == name
        and all(part not in ('.','..') for part in value.parts), 'canonical-source-name-required')
    return value


def extra_inputs():
    # Missing binding refuses before input reads, module definitions or state creation.
    bootstrap_check(re.fullmatch('[0-9a-f]{64}',EXTRA_COHORT_SHA256) is not None,
                    'unbound-overlap-source-refused')
    raw, _ = bootstrap_read(EXTRA/'cohort.json',262144)
    bootstrap_check(digest(raw) == EXTRA_COHORT_SHA256, 'reviewed-extra-cohort-sha')
    cohort = json.loads(raw,object_pairs_hook=unique)
    bootstrap_check(cohort['schema'] == 'prisena-four-peer-overlap-cohort-v1'
        and cohort['status'] == 'bound-for-independent-review'
        and cohort['baseDriverSha256'] == BASE_DRIVER_SHA256
        and cohort['baseCohortSha256'] == BASE_COHORT_SHA256
        and cohort['baseManifestSha256'] == BASE_MANIFEST_SHA256,
        'exact-overlap-base-cohort-required')
    bootstrap_check(cohort['resources'] == RESOURCES and cohort['phasePolicy'] == PHASE_POLICY,
                    'exact-resource-and-phase-policy-required')
    bootstrap_check(cohort['compilerHome'] == {'path':'/state/fixture/compiler-home',
        'mode':'0o700','fresh':True,'secret':False}, 'private-presecret-compiler-home-required')
    table = cohort['repositoryInputs']
    bootstrap_check(isinstance(table,dict) and not set(table) &
        {'fixture.py','run_fixture.py','cohort.json','input-manifest.json'}, 'acyclic-extra-input-set')
    names = set(table) | {'fixture.py','run_fixture.py','cohort.json'}
    bootstrap_check(len(names) <= 128 and {'codec.py','contracts.py','group.py','observer.py'} <= names,
                    'bounded-complete-extra-input-set')
    manifest_raw, _ = bootstrap_read(EXTRA/'input-manifest.json',131072)
    manifest = json.loads(manifest_raw,object_pairs_hook=unique)
    bootstrap_check(set(manifest) == names, 'exact-extra-manifest-required')
    actual = set()
    entries = 0
    for path in EXTRA.rglob('*'):
        entries += 1
        bootstrap_check(entries <= 512 and not path.is_symlink(), 'bounded-private-snapshot-required')
        if path.is_file():
            actual.add(str(path.relative_to(EXTRA)))
    bootstrap_check(actual == names | {'input-manifest.json'}, 'unexpected-extra-snapshot-file')
    facts = {}
    for name in names:
        canonical(name)
        expected = manifest[name]
        bootstrap_check(expected['mode'] in ('0o644','0o755'), 'preserved-source-mode-required')
        _, facts[name] = bootstrap_read(EXTRA/name,2097152,int(expected['mode'],8))
        bootstrap_check(facts[name] == expected, 'actual-extra-source-fact-differs')
        if name in table:
            bootstrap_check(facts[name] == {k:table[name][k] for k in ('sha256','bytes','mode')},
                            'reviewed-extra-source-fact-differs')
    return cohort, {'files':facts,'manifestSha256':digest(manifest_raw),
        'bytesIncludingManifest':sum(v['bytes'] for v in facts.values())+len(manifest_raw)}


def own_module(alias, name, admitted):
    bootstrap_check(name not in sys.modules, 'own-module-name-must-be-fresh')
    raw, fact = bootstrap_read(EXTRA/alias,2097152)
    bootstrap_check(fact == admitted['files'][alias], 'admitted-module-bytes-differ')
    module = types.ModuleType(name)
    module.__file__ = str(EXTRA/alias)
    # Only the hash-admitted own helper is registered; no loader or bytecode cache.
    sys.modules[name] = module
    exec(compile(raw,module.__file__,'exec',dont_inherit=True),module.__dict__)
    return module


def load_base():
    raw, _ = bootstrap_read(BASE/'fixture.py',65536)
    bootstrap_check(digest(raw) == BASE_DRIVER_SHA256, 'immutable-H-driver-sha')
    module = types.ModuleType('_prisena_immutable_H_overlap_definitions')
    module.__file__ = str(BASE/'fixture.py')
    exec(compile(raw,module.__file__,'exec',dont_inherit=True),module.__dict__)
    return module


OBSERVER_CODES = frozenset(('actual-positive-pid-required','pid-fd-entry-limit',
    'numeric-fd-name-required','fd-link-character-limit','one-fd-per-observed-socket-required',
    'proc-tcp-byte-limit','proc-tcp-row-limit','proc-tcp-header-differs','proc-tcp-fixed-fields',
    'actual-positive-network-pid-required','network-namespace-link-bound',
    'canonical-numeric-network-namespace-required','fixed-group-census-deadline-required',
    'four-held-alive-readers-required','actual-live-owned-datanode-required',
    'five-distinct-owned-pids-required','shared-network-namespace-required',
    'group-census-live-deadline','group-fd-or-network-namespace-changed',
    'exact-one-held-mode-peer-per-reader','positive-client-ephemeral-port-required',
    'exact-one-dn-owned-reverse-peer-required','distinct-reverse-endpoint-inodes-required',
    'selected-fd-number-bound','four-distinct-mixed-reversed-peers-required'))


def capture(observer, codec, readers, dn, deadline):
    last_code = 'not-observed'
    for _ in range(200):
        if time.monotonic() >= deadline:
            break
        try:
            value = observer.capture_group(readers,dn,deadline)
            codec.check(time.monotonic() < deadline, 'group-capture-deadline')
            return value
        except codec.Refusal as error:
            code = error.args[0] if len(error.args) == 1 else None
            last_code = code if isinstance(code,str) and code in OBSERVER_CODES else 'unlisted-refusal'
        except OSError:
            last_code = 'os-error'
        time.sleep(0.005)
    raise codec.Refusal('group-observation-deadline-'+last_code)


def same_peers(first, second, codec):
    codec.check(first['networkNamespaceId'] == second['networkNamespaceId'],
                'observed-network-namespace-changed')
    for role in ROLES:
        for end in ('client','dn'):
            a,b = first['peers'][role][end],second['peers'][role][end]
            codec.check(all(a[k] == b[k] for k in ('local','remote','state','inode','pid','fd')),
                        'observed-mixed-endpoint-changed')


def extra_class_origins(cohort, h, codec):
    observed = {}
    for role, classes in cohort['extraRuntimeClasses'].items():
        raw, _ = codec.read_file(h.STATE/('classes-'+role+'.log'),16777216,0o600)
        lines = raw.decode('utf-8').splitlines()
        found = {}
        for name, expected in classes.items():
            rows = [line.split(' source:',1)[1].strip() for line in lines
                if name+' source:' in line and line.split(' source:',1)[0].endswith(name)]
            codec.check(rows == [expected], 'actual-extra-runtime-class-origin')
            found[name] = expected
        observed[role] = found
    return observed


def main():
    record = {'schema':'prisena-four-peer-overlap-runtime-v1','passed':False,
        'stage':'source-admission','children':[], 'baseNormalConsumerObserved':False,
        'overlapEvidenceObserved':False,'fourEstablishedMixedPeersAfterValidReadsObserved':False,
        'allOwnedChildrenWaited':False,'credentialStateRemoved':False,
        'forcedChildTerminationObserved':False, **{key:False for key in FALSE_SCOPES}}
    extra = extra_before = h = helper = codec = contracts = group = observer = None
    base_cohort = base_before = runtime_before = classes_before = children = readers = None
    nn = dn = kdc = None
    state_owned = code_owned = conf_owned = False
    try:
        bootstrap_check(sys.flags.isolated == 1 and sys.dont_write_bytecode is True
            and len(sys.argv) == 1, 'isolated-no-bytecode-no-arguments-required')
        extra, extra_before = extra_inputs()
        codec = own_module('codec.py','overlap_codec',extra_before)
        contracts = own_module('contracts.py','overlap_contracts',extra_before)
        group = own_module('group.py','overlap_group',extra_before)
        observer = own_module('observer.py','overlap_observer',extra_before)
        h = load_base()
        base_cohort, base_before = h.input_checks(BASE,BASE_COHORT_SHA256)
        codec.check(base_before['inputCount'] == 105
            and base_before['manifestSha256'] == BASE_MANIFEST_SHA256
            and base_before['inputBytesIncludingManifest']+extra_before['bytesIncludingManifest'] <= 8388608,
            'immutable-H-and-combined-source-bound')
        record.update(baseInputBefore=base_before,extraInputBefore=extra_before)
        helper = h.imported(BASE/'reused/normal-helper.py','_prisena_overlap_H_helper',h.HELPER_SHA256)
        runtime_before = h.runtime_facts(base_cohort,helper)
        record['runtimeBefore'] = runtime_before
        codec.check(all(not p.exists() and not p.is_symlink() for p in (h.STATE,h.CONF,h.CODE)),
                    'fresh-private-state-required')
        os.umask(0o077)
        h.STATE.mkdir(mode=0o700); state_owned = True
        h.CODE.mkdir(mode=0o700); code_owned = True
        children = h.Children(record['children'])
        record['stage'] = 'strict-normal-and-extra-compile'
        compiler_home = h.STATE/'compiler-home'; compiler_home.mkdir(mode=0o700)
        compiler_environment = {'PATH':'/usr/bin:/bin','LANG':'C','HOME':str(compiler_home)}
        empty = h.STATE/'empty-source'; empty.mkdir(mode=0o700)
        sources = [str(BASE/name) for name in base_cohort['javaSources']]
        sources += [str(EXTRA/name) for name in extra['javaSources']]
        javac = children.start('normal-javac',['/opt/java/openjdk/bin/javac','-J-Xmx384m',
            '--release','17','-encoding','UTF-8','-g:source,lines','-proc:none','-implicit:none',
            '-Xlint:all','-Werror','-sourcepath',str(empty),'-classpath',
            ':'.join(base_cohort['hadoop']['classpath']),'-d',str(h.CODE),*sources],compiler_environment)
        codec.check(children.wait(javac,40) == 0
            and javac['stdout'].stat().st_size == javac['stderr'].stat().st_size == 0,
            'strict-public-source-compile-refused')
        classes_before = h.class_facts(); record['consumerClassesBefore'] = classes_before
        codec.check(set(classes_before) == set(base_cohort['expectedConsumerClasses'])
            | set(extra['expectedExtraClasses']), 'exact-normal-and-extra-class-set')
        # Fixture secret RNG/configuration/keytab work starts only after strict compilation.
        record['stage'] = 'private-configuration-after-compile'
        import secrets
        configuration = h.imported(BASE/'configuration.py','_prisena_overlap_H_configuration',
            base_cohort['repositoryInputs']['configuration.py']['sha256'])
        conf_owned = True
        generated = configuration.prepare(secrets.token_hex(32))
        record['nonsecretConfiguration'] = [it for it in generated if Path(it['path']).name in
            ('krb5.conf','kdc.conf','core-site.xml','hdfs-site.xml')]
        codec.check(configuration.REALM == base_cohort['realm'], 'unchanged-private-fixture-realm')
        native = dict(base_cohort['nativeEnvironment'])
        environment = {'PATH':'/usr/bin:/bin','LANG':'C','HOME':'/state/fixture/empty-home'}
        record['stage'] = 'private-database-and-keytabs'
        master = secrets.token_hex(32).encode('ascii')
        database = children.start('database-create',['/usr/sbin/kdb5_util','-r',base_cohort['realm'],
            '-d',str(h.STATE/'principal'),'-k','aes256-cts-hmac-sha384-192','-sf',str(h.STATE/'stash'),
            'create','-s'],native,master+b'\n'+master+b'\n')
        del master
        codec.check(children.wait(database,10) == 0, 'private-database-create-refused')
        for role, principal in base_cohort['principals'].items():
            args = ['/usr/sbin/kadmin.local','-r',base_cohort['realm'],'-p',
                'fixture-admin@'+base_cohort['realm'],'-d',str(h.STATE/'principal')]
            created = children.start(role+'-add',args+['addprinc','-randkey','-e',
                'aes256-cts-hmac-sha384-192:normal','+requires_preauth','-allow_forwardable',
                '-allow_proxiable',principal],native)
            codec.check(children.wait(created,10) == 0, 'private-principal-create-refused')
            extracted = children.start(role+'-export',args+['ktadd','-k',str(h.STATE/(role+'.keytab')),
                '-norandkey',principal],native)
            codec.check(children.wait(extracted,10) == 0, 'private-keytab-export-refused')
            record.setdefault('keytabMetadata',{})[role] = helper.keytab_metadata(h.STATE/(role+'.keytab'),principal)
        tls = children.start('tls-keytool',['/opt/java/openjdk/bin/keytool','-genkeypair','-alias',
            'localhost','-dname','CN=localhost','-ext','SAN=dns:localhost,ip:127.0.0.1','-keyalg',
            'RSA','-keysize','2048','-validity','7','-storetype','PKCS12','-keystore',
            str(h.STATE/'localhost.p12'),'-storepass:file',str(h.STATE/'tls-password'),
            '-keypass:file',str(h.STATE/'tls-password'),'-noprompt'],environment)
        codec.check(children.wait(tls,20) == 0, 'private-tls-create-refused')
        kdc = children.start('kdc',['/usr/sbin/krb5kdc','-n','-r',base_cohort['realm'],
            '-d',str(h.STATE/'principal')],native)
        record['actualKdcPidOwnedSockets'] = helper.kdc_ready(kdc)
        record['stage'] = 'normal-nn-format-and-start'
        formatter = children.start('nn-format',h.java_arguments(base_cohort,'format',
            'org.apache.hadoop.hdfs.server.namenode.NameNode','384m')+
            ['-format','-force','-nonInteractive'],environment)
        codec.check(children.wait(formatter,40) == 0, 'normal-nn-format-refused')
        nn = children.start('nn',h.java_arguments(base_cohort,'nn',
            'prisena.fixture.NormalNameNodeService','384m'),environment,service=True)
        children.marker(nn,'PRISENA_NORMAL_NN_CREATE_RETURNED',40)
        record['stage'] = 'normal-dual-dn-start'
        dn = children.start('dn',h.java_arguments(base_cohort,'dn',
            'prisena.fixture.NormalDataNodeService','512m'),environment,service=True)
        children.marker(dn,'PRISENA_NORMAL_DN_CREATE_RETURNED',40)
        for role, owner, ports in [('nn',nn,{19100,19971}),('dn',dn,{19965,19966,19967,19968,19969})]:
            sockets = helper.bound_sockets(owner['process'].pid)
            record.setdefault('actualServicePidOwnedSockets',{})[role] = sockets
            listening = [row for row in sockets if row['protocol'] in ('tcp','tcp6') and row['state'] == '0A']
            codec.check(all(row['protocol'] == 'tcp' and row['local'].split(':')[0] == '0100007F'
                for row in listening) and {int(row['local'].split(':')[1],16) for row in listening} == ports,
                'exact-H-loopback-service-listeners')
        record['stage'] = 'unchanged-normal-seed-consumer'
        seed = children.start('client',h.java_arguments(base_cohort,'client',
            'prisena.fixture.CoexistenceNormal','256m')+['/input/oracle.parquet',FILE,
            base_cohort['principals']['coexist'],str(h.STATE/'coexist.keytab')],environment)
        codec.check(children.wait(seed,90) == 0, 'normal-seed-consumer-refused')
        record['basePublicConsumer'] = h.public_result(seed['stdout'])
        record['baseClassOrigins'] = h.class_origins(base_cohort)
        record['baseNormalConsumerObserved'] = True
        record['stage'] = 'four-normal-readers-ready'
        readers = group.OwnedReaders(children,h.STATE)
        specs = {}
        for role in ROLES:
            main_class = ('prisena.fixture.OverlapStockReader' if role.startswith('stock-')
                          else 'prisena.fixture.OverlapGssReader')
            specs[role] = {'arguments':h.java_arguments(base_cohort,role,main_class,'256m')+
                ['/input/oracle.parquet',FILE,base_cohort['principals']['coexist'],
                 str(h.STATE/'coexist.keytab'),role], 'environment':dict(environment)}
        readers.start_all(specs)
        readers.await_ready(30)
        record['stage'] = 'four-valid-reads-and-two-censuses'
        deadline = readers.go_all()
        readers.await_held(deadline)
        first_started = time.monotonic()
        first = capture(observer,codec,readers,dn,min(deadline,first_started+1))
        first_returned = time.monotonic()
        record['firstObservation'] = first
        second_started = time.monotonic()
        second = capture(observer,codec,readers,dn,min(deadline,second_started+1))
        second_returned = time.monotonic()
        same_peers(first,second,codec)
        record['secondObservation'] = second
        codec.check(readers.held_alive(), 'all-four-held-until-final-census')
        readers.finish_all(deadline)
        finished = time.monotonic()
        record['phaseTiming'] = {'firstCensusMillis':int((first_returned-first_started)*1000),
            'secondCensusMillis':int((second_returned-second_started)*1000),
            'firstGoThroughFinishMillis':int((finished-readers.go_started_at)*1000),
            'groupDeadlineMillis':2000,'perCensusDeadlineMillis':1000,
            'cacheExpiryMillis':3000,'dnKeepaliveMillis':5000}
        record['stage'] = 'four-reader-close-and-wait'
        codec.check(readers.wait_all(10), 'all-four-actual-reader-waits-required')
        record['publicReaders'] = {}
        for role in ROLES:
            owner = readers.owners[role]
            codec.check(owner['record']['actualWaitReturned'] and owner['record']['exitCode'] == 0,
                        'actual-normal-reader-zero-exit-required')
            value, _ = contracts.parse_leaf(owner['stdout'],role,require_success=True)
            record['publicReaders'][role] = value
        codec.check(len({row['firstBlockName'] for row in record['publicReaders'].values()}) == 1,
                    'same-closed-first-block-witness-required')
        record['extraClassOrigins'] = extra_class_origins(extra,h,codec)
        record['overlapEvidenceObserved'] = True
        record['stage'] = 'normal-owned-services-stop'
        children.stop_service(dn,'PRISENA_NORMAL_DN_SHUTDOWN_RETURNED')
        children.stop_service(nn,'PRISENA_NORMAL_NN_STOP_JOIN_RETURNED')
        kdc['record']['normalStopSignalSent'] = True
        os.killpg(kdc['process'].pid,signal.SIGTERM)
        codec.check(children.wait(kdc,10) == 0, 'normal-kdc-stop-exit')
        record['passed'] = True
        record['stage'] = 'normal-four-peer-overlap-observed'
    except BaseException as error:
        known = (BootstrapRefusal,)
        if codec is not None:
            known += (codec.Refusal,)
        if h is not None:
            known += (h.Refusal,)
        code = error.args[0] if isinstance(error,known) and len(error.args) == 1 else None
        record['failure'] = {'type':type(error).__name__, 'code':code if isinstance(code,str)
            and re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$-]{0,127}',code) else 'noncheck-exception'}
        record['passed'] = False
    finally:
        if readers is not None:
            try:
                readers.settle_failure()
            except BaseException as error:
                record['readerRetirementFailureType'] = type(error).__name__; record['passed'] = False
            try:
                readers.retire_all()
            except BaseException as error:
                record['readerActualReapFailureType'] = type(error).__name__; record['passed'] = False
            for role in ROLES:
                owner = readers.owners[role]
                if owner['record']['actualWaitReturned']:
                    try:
                        if role not in record.get('publicReaders',{}):
                            value, _ = contracts.parse_leaf(owner['stdout'],role,require_success=False)
                            record.setdefault('publicReaders',{})[role] = value
                        record.setdefault('readerPrivateLogMetadata',{})[role] = {
                            'stdout':codec.read_file(owner['stdout'],16384,0o600)[1],
                            'stderr':codec.read_file(owner['stderr'],4194304,0o600)[1]}
                    except BaseException as error:
                        record['readerObservationFailureType'] = type(error).__name__; record['passed'] = False
        if children is not None:
            # Planned KDC stop also covers a failed observation after reader reap.
            # It does not turn the failed measurement into successful qualification.
            if kdc is not None and not kdc['record'].get('normalStopSignalSent'):
                try:
                    if kdc['process'].poll() is None:
                        kdc['record']['normalStopSignalSent'] = True
                        os.killpg(kdc['process'].pid,signal.SIGTERM)
                        children.wait(kdc,10)
                except BaseException as error:
                    record['retirementFailureType'] = type(error).__name__; record['passed'] = False
            try:
                record['allOwnedChildrenWaited'] = children.retire_all()
                record['forcedChildTerminationObserved'] = any(row.get('forcedTermination') or row['killSent']
                    for row in record['children'])
                record['allOwnedChildrenExitedZero'] = all(row['started'] and
                    row['actualWaitReturned'] and row['exitCode'] == 0 for row in record['children'])
            except BaseException as error:
                record['retirementFailureType'] = type(error).__name__; record['passed'] = False
            try:
                h.collect_service_diagnostics(children,record,{role:4194304 for role in h.DIAGNOSTIC_ROLES})
                h.export_normal_javac(children,record)
            except BaseException as error:
                record['diagnosticFailureType'] = type(error).__name__; record['passed'] = False
        # Summaries describe actual recorded owners even after an earlier collector
        # failure. Unstarted records need no wait, but cannot claim a zero exit.
        record['allOwnedChildrenWaited'] = all(not row['started'] or row['actualWaitReturned']
            for row in record['children'])
        record['forcedChildTerminationObserved'] = any(row['killSent'] or row.get('forcedTermination',False)
            for row in record['children'])
        if children is not None:
            record['allOwnedChildrenExitedZero'] = all(row['started'] and row['actualWaitReturned']
                and row['exitCode'] == 0 for row in record['children'])
        try:
            if runtime_before is not None:
                record['runtimeAfter'] = h.runtime_facts(base_cohort,helper)
                codec.check(record['runtimeAfter'] == runtime_before, 'runtime-before-after-changed')
            if base_before is not None:
                after_base,record['baseInputAfter'] = h.input_checks(BASE,BASE_COHORT_SHA256)
                codec.check(after_base == base_cohort and record['baseInputAfter'] == base_before,
                            'immutable-H-inputs-changed')
            if extra_before is not None:
                after_extra,record['extraInputAfter'] = extra_inputs()
                codec.check(after_extra == extra and record['extraInputAfter'] == extra_before,
                            'extra-inputs-changed')
            if classes_before is not None:
                record['consumerClassesAfter'] = h.class_facts()
                codec.check(record['consumerClassesAfter'] == classes_before, 'compiled-classes-changed')
        except BaseException as error:
            record['postcheckFailureType'] = type(error).__name__; record['passed'] = False
        try:
            if h is not None and record['allOwnedChildrenWaited']:
                for owned,path in ((state_owned,h.STATE),(code_owned,h.CODE),(conf_owned,h.CONF)):
                    if owned and path.exists():
                        shutil.rmtree(path)
                record['credentialStateRemoved'] = all(not path.exists() and not path.is_symlink()
                    for path in (h.STATE,h.CODE,h.CONF))
        except BaseException as error:
            record['stateRemovalFailureType'] = type(error).__name__; record['passed'] = False
        record['passed'] = bool(record['passed'] and record['baseNormalConsumerObserved']
            and record['overlapEvidenceObserved'] and record['allOwnedChildrenWaited']
            and record.get('allOwnedChildrenExitedZero') is True
            and not record['forcedChildTerminationObserved']
            and not any(row['timedOut'] or row['killSent'] or row.get('pipeCloseUncertain')
                        for row in record['children'])
            and record['credentialStateRemoved']
            and record.get('sanitizedServiceDiagnostics',{}).get('complete') is True
            and record.get('publicJavacDiagnostics',{}).get('exported') is True)
        record['fourEstablishedMixedPeersAfterValidReadsObserved'] = record['passed']
        raw = (json.dumps(record,indent=2)+'\n').encode('utf-8')
        bootstrap_check(len(raw) <= 1048576, 'bounded-overlap-runtime-receipt')
        if EXTRA_COHORT_SHA256 != 'UNBOUND':
            bootstrap_check(OUTPUT.is_dir() and not OUTPUT.is_symlink(), 'owned-output-directory-required')
            with (OUTPUT/'fixture-result.json').open('xb') as stream:
                os.fchmod(stream.fileno(),0o600)
                stream.write(raw)
    print(json.dumps({'passed':record['passed'],
        'fourEstablishedMixedPeersAfterValidReadsObserved':record['fourEstablishedMixedPeersAfterValidReadsObserved']}))
    sys.exit(0 if record['passed'] else 1)


if __name__ == '__main__':
    main()
