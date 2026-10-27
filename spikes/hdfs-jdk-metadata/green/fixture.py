#!/usr/bin/env python3
"""Authored/unrun GREEN driver with exact compile-only B artifacts; never call RED main."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import zipfile

INPUT = Path('/input')
OUTPUT = Path('/owned-output')
STATE = Path('/state/fixture')
CODE = Path('/tmp/fixture-code')
FIXED_FAILURES = frozenset({
    'module-artifacts-unbound', 'module-source-case-mismatch', 'module-source-origin-mismatch',
    'module-source-selector-mismatch', 'module-build-receipt-mismatch', 'module-jar-mismatch',
    'module-entry-mismatch', 'module-entry-bound', 'module-entry-path',
    'input-manifest-mismatch', 'input-file-mismatch', 'input-byte-bound',
    'red-helper-mismatch', 'red-proof-mismatch', 'fresh-private-state-required',
    'public-consumer-compile-failed', 'native-database-create-failed',
    'native-principal-create-failed', 'native-keytab-export-failed',
    'green-public-output-shape', 'green-public-field-domain', 'green-not-observed',
    'green-consumer-failed', 'green-class-origin-mismatch', 'green-class-trace-bound',
    'unexpected-sasl-class', 'consumer-artifacts-changed', 'runtime-inputs-changed',
    'source-inputs-changed', 'fixture-receipt-bound', 'baseline-setup-drift', 'additional-source-mismatch',
})


class GreenFailure(Exception):
    def __init__(self, code):
        self.code = code if code in FIXED_FAILURES else 'unclassified-green-check'
        super().__init__(self.code)


def check(condition, code):
    if not condition:
        raise GreenFailure(code)


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as stream:
        for part in iter(lambda: stream.read(65536), b''):
            digest.update(part)
    return digest.hexdigest()


def is_sha(value):
    return isinstance(value,str) and re.fullmatch('[0-9a-f]{64}',value) is not None


def inputs(cohort):
    # This gate deliberately refuses before importing helpers or running any child.
    build = cohort['moduleBuild']
    check(build['status'] == 'bound' and is_sha(build['sourceChanges']['sha256'])
          and is_sha(build['parentReceipt']['sha256'])
          and set(build['receipts']) == {'controller.json','result.json','artifact-before.json','artifact-after.json'}
          and all(is_sha(v['sha256']) for v in build['receipts'].values())
          and set(build['moduleJars']) == {'java.security.jgss','jdk.security.jgss'}
          and all(is_sha(v['sha256']) and isinstance(v['entries'],dict) and v['entries']
                  for v in build['moduleJars'].values()), 'module-artifacts-unbound')
    declared = json.loads((INPUT/'input-manifest.json').read_text())
    actual = {str(p.relative_to(INPUT)) for p in INPUT.rglob('*') if p.is_file()}
    check(set(declared) == set(cohort['inputFiles']) and len(declared) == len(cohort['inputFiles'])
          and actual == set(declared)|{'input-manifest.json'}, 'input-manifest-mismatch')
    check(sum(v['bytes'] for v in declared.values()) <= 4194304, 'input-byte-bound')
    for name, fact in declared.items():
        p = INPUT/name
        check(not Path(name).is_absolute() and '..' not in Path(name).parts, 'input-file-mismatch')
        check(not p.is_symlink() and p.is_file() and p.stat().st_size == fact['bytes']
              and sha(p) == fact['sha256'], 'input-file-mismatch')
    check(sha(INPUT/'additional-source.json') == cohort['additionalSourceInventorySha256'], 'additional-source-mismatch')
    additional = json.loads((INPUT/'additional-source.json').read_text())
    for item in additional['files']:
        data = (INPUT/item['path']).read_bytes()
        check(len(data) == item['bytes'] and hashlib.sha256(data).hexdigest() == item['sha256']
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'additional-source-mismatch')
    reuse = cohort['reuse']
    for path_key,hash_key in [('normalHelperInput','normalHelperSha256'),
                              ('redCohortInput','redCohortSha256'),
                              ('healthyRedRecordInput','healthyRedRecordSha256')]:
        check(sha(INPUT/reuse[path_key]) == reuse[hash_key], 'red-helper-mismatch')
    baseline = json.loads((INPUT/reuse['redCohortInput']).read_text())
    for key in ['image','os','architecture','tools','staticLibraryCandidates','resources','nativeEnvironment',
                'realm','clientPrincipal','acceptorPrincipal','adminPrincipal','kdcAddress','kdcPort','metadataSelector']:
        check(cohort[key] == baseline[key], 'baseline-setup-drift')
    red = json.loads((INPUT/reuse['healthyRedRecordInput']).read_text())
    check(red['actualPublicConsumer']['healthyEstablished'] is True
          and red['actualPublicConsumer']['featureRed'] is True
          and red['actualPublicConsumer']['inquiryMajor'] == 16
          and red['actualPublicConsumer']['inquiryReturned'] is False
          and red['historicalRun']['receipts']['parent-audit.json']['sha256'] == reuse['actualRedParentAuditSha256'],
          'red-proof-mismatch')
    source_path = INPUT/build['sourceChanges']['path']
    receipt_path = INPUT/build['parentReceipt']['path']
    check(sha(source_path) == build['sourceChanges']['sha256']
          and sha(receipt_path) == build['parentReceipt']['sha256'], 'module-build-receipt-mismatch')
    source = json.loads(source_path.read_text())
    check(source['metadataCaseImplemented'] is True and source['selectorImplemented'] is True,
          'module-source-case-mismatch')
    check(source['originCommit'] == '20a272cada273ceeec432dc027ddb62a93304143', 'module-source-origin-mismatch')
    check(source['selectedPrototypeSelector'] == cohort['metadataSelector'], 'module-source-selector-mismatch')
    context = next(v for v in source['files'] if v['modulePath'].startswith('java.security.jgss/'))
    check(context['changed'] is True and context['originalSha256'] ==
          '035837d2f9f6040113bc4403d94ae0f7802b6d8c738f116078b2a6030e54bb64'
          and context['modifiedSha256'] == build['contextSourceSha256'] and context['modifiedSha256'] != context['originalSha256'],
          'module-source-case-mismatch')
    jars = {}
    for module, expected in build['moduleJars'].items():
        check(expected['path'] == 'modules/'+module+'-prototype.jar', 'module-entry-path')
        p = INPUT/expected['path']
        check(sha(p) == expected['sha256'], 'module-jar-mismatch')
        entries = {}
        with zipfile.ZipFile(p) as archive:
            infos = archive.infolist()
            check(len(infos) <= 48 and len({v.filename for v in infos}) == len(infos), 'module-entry-bound')
            total = 0
            for item in infos:
                check(not item.filename.startswith('/') and '..' not in Path(item.filename).parts,
                      'module-entry-path')
                if item.is_dir():
                    check(any(n.startswith(item.filename) for n in expected['entries']), 'module-entry-path')
                    continue
                total += item.file_size
                check(item.file_size <= 262144 and total <= 524288
                      and not stat.S_ISLNK(item.external_attr >> 16), 'module-entry-bound')
                entries[item.filename] = hashlib.sha256(archive.read(item)).hexdigest()
        check(entries == expected['entries'], 'module-entry-mismatch')
        jars[module] = {'sha256': expected['sha256'], 'entries': entries}
    for name, expected in build['receipts'].items():
        check(expected['path'] == 'modules/'+name and sha(INPUT/expected['path']) == expected['sha256'],
              'module-build-receipt-mismatch')
    receipt = json.loads(receipt_path.read_text())
    compiler = json.loads((INPUT/build['receipts']['controller.json']['path']).read_text())
    result = json.loads((INPUT/build['receipts']['result.json']['path']).read_text())
    check(receipt['passed'] is True and receipt['phase'] == 'metadata-build'
          and receipt['frozenInputsSha256'] == build['sourceFreezeSha256']
          and receipt['source14'] == build['coreSource14'] and receipt['jars'] == jars
          and receipt['receiptsSha256'] == {n:v['sha256'] for n,v in build['receipts'].items()}
          and receipt['metadataCaseCompiledButNotExecuted'] is True
          and receipt['successfulMetadataRuntimeBranchExecuted'] is False
          and receipt['ownedDockerWaitRemoveExplicitAbsence'] is True, 'module-build-receipt-mismatch')
    check(compiler['sourceBefore'] == compiler['sourceAfter']
          and {n:v['sha256'] for n,v in compiler['sourceBefore'].items()} == build['coreSource14']
          and compiler['sourceBefore']['source-changes.json']['sha256'] == build['sourceChanges']['sha256']
          and compiler['ownedCleanupSucceeded'] is True and compiler['ownedContainerAbsent'] is True
          and compiler['privateDockerConfigRemoved'] is True
          and compiler['sourceBeforeAfterEqual'] is True, 'module-build-receipt-mismatch')
    prepared = compiler['preparedSnapshot']['prepared/modified/java.security.jgss/sun/security/jgss/krb5/Krb5Context.java']
    check(prepared['sha256'] == context['modifiedSha256'] and prepared['bytes'] == context['modifiedBytes'],
          'module-source-case-mismatch')
    check(result['passed'] is True and result['productionJars'] == jars
          and result['artifactBeforeAfterEqual'] is True
          and result['metadataCaseCompiledButNotExecuted'] is True
          and result['successfulMetadataRuntimeBranchExecuted'] is False
          and result['authenticationExecuted'] is False and result['credentialApiExecuted'] is False
          and result['servicesStarted'] is False, 'module-build-receipt-mismatch')
    return {'manifestSha256': sha(INPUT/'input-manifest.json'), 'moduleJars': jars,
            'sourceChangesSha256': build['sourceChanges']['sha256'],
            'parentReceiptSha256': build['parentReceipt']['sha256'],
            'parentCompilerReceiptSha256': build['receipts']['controller.json']['sha256'],
            'normalHelperSha256': reuse['normalHelperSha256']}



def normal_helper(cohort):
    path = INPUT/cohort['reuse']['normalHelperInput']
    check(sha(path) == cohort['reuse']['normalHelperSha256'], 'red-helper-mismatch')
    spec = importlib.util.spec_from_file_location('_prisena_green_normal_helper',path)
    module = importlib.util.module_from_spec(spec)
    # Exact audited source: top-level imports/definitions only, __name__ is not __main__.
    spec.loader.exec_module(module)
    return module


def public_result(path):
    check(path.stat().st_size <= 8192, 'green-public-output-shape')
    value = json.loads(path.read_text())
    boolean_fields = ['passed','healthyEstablished','metadataVerified','independentArrays',
                      'messageVerified','postMessageMetadataVerified','cleanupReturned']
    integer_fields = ['metadataQueries','wrapCalls','unwrapCalls','wrappedTokenBytes','publicMessageBytes',
                      'gssMajor','gssMinor','processingCalls','aggregateTokenBytes']
    check(set(value) == set(boolean_fields+integer_fields+['schema','metadata','stage','failureType'])
          and value['schema'] == 'prisena-healthy-metadata-green-v1', 'green-public-output-shape')
    check(all(type(value[n]) is bool for n in boolean_fields)
          and all(type(value[n]) is int for n in integer_fields)
          and value['stage'] in {'preconditions','client-login','acceptor-login','explicit-credentials',
              'public-contexts','normal-handshake','same-context-metadata','caller-array-independence',
              'one-confidential-public-message','post-message-same-context-metadata','green-observed'}
          and (value['failureType'] == '' or re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$]{0,127}',value['failureType']))
          and 0 <= value['metadataQueries'] <= 4 and 0 <= value['wrapCalls'] <= 1
          and 0 <= value['unwrapCalls'] <= 1 and 0 <= value['wrappedTokenBytes'] <= 65536
          and value['publicMessageBytes'] == 32 and 0 <= value['processingCalls'] <= 8
          and 0 <= value['aggregateTokenBytes'] <= 524288 and -1 <= value['gssMajor'] <= 100
          and -(2**31) <= value['gssMinor'] < 2**31, 'green-public-field-domain')
    metadata = value['metadata']
    check(metadata is None or isinstance(metadata,list) and len(metadata) == 9
          and all(type(v) is int and -(2**31) <= v < 2**31 for v in metadata), 'green-public-field-domain')
    return value


def origins(cohort):
    path = STATE/'class-load.log'
    check(path.stat().st_size <= 1048576, 'green-class-trace-bound')
    text = path.read_text()
    expected = {'sun.security.jgss.krb5.Krb5Context':'file:/input/'+cohort['moduleBuild']['moduleJars']['java.security.jgss']['path'],
                'com.sun.security.jgss.InquireType':'file:/input/'+cohort['moduleBuild']['moduleJars']['jdk.security.jgss']['path'],
                'sun.security.jgss.GSSManagerImpl':'jrt:/java.security.jgss',
                'sun.security.jgss.krb5.Krb5MechFactory':'jrt:/java.security.jgss',
                'com.sun.security.auth.module.Krb5LoginModule':'jrt:/jdk.security.auth'}
    for name, source in expected.items():
        found = [line.split(' source:',1)[1].strip() for line in text.splitlines()
                 if name+' source:' in line and line.split(' source:',1)[0].endswith(name)]
        check(found == [source], 'green-class-origin-mismatch')
    check('com.sun.security.sasl.gsskerb.GssKrb5Server source:' not in text, 'unexpected-sasl-class')
    return expected


def main():
    os.umask(0o077)
    record = {'schema':'prisena-jdk-genuine-metadata-green-fixture-v1','passed':False,
              'stage':'artifact-prerequisites','children':[],'greenObserved':False,
              'allOwnedChildrenWaited':False,'credentialStateRemoved':False,
              'fullRuntimeNativeClosureQualified':False,'credentialErasureQualified':False}
    cohort = None
    helper = None
    children = None
    before = None
    bindings = None
    state_owned = False
    code_owned = False
    try:
        cohort = json.loads((INPUT/'cohort.json').read_text())
        bindings = inputs(cohort)
        helper = normal_helper(cohort)
        before = helper.runtime_facts(cohort)
        record['inputBefore'] = bindings
        record['runtimeBefore'] = before
        children = helper.Children(record['children'])
        check(not STATE.exists() and not CODE.exists(), 'fresh-private-state-required')
        STATE.mkdir(mode=0o700)
        state_owned = True
        (STATE/'home').mkdir(mode=0o700)
        CODE.mkdir(mode=0o700)
        code_owned = True
        record['nonsecretProfiles'] = helper.profiles(cohort)
        environment = dict(cohort['nativeEnvironment'])
        realm = cohort['realm']
        base = ['/usr/sbin/kadmin.local','-r',realm,'-p',cohort['adminPrincipal'],'-d','/state/fixture/principal']
        enum_jar = str(INPUT/cohort['moduleBuild']['moduleJars']['jdk.security.jgss']['path'])
        record['stage'] = 'consumer-compile'
        compiler = children.start('consumer-compile',['/opt/java/openjdk/bin/javac','-J-Xmx128m',
            '-source','17','-target','17','--system','/opt/java/openjdk',
            '--add-modules','jdk.security.auth,jdk.security.jgss','-proc:none','-implicit:none',
            '-encoding','UTF-8','-g:source,lines','-Xlint:all','-Werror',
            '--patch-module','jdk.security.jgss='+enum_jar,'-classpath',str(CODE),'-d',str(CODE),
            '/input/HealthyMetadataGreen.java'],{'PATH':'/usr/bin:/bin','LANG':'C','HOME':str(STATE/'home')})
        check(children.wait(compiler,20) == 0 and compiler['record']['privateDiagnosticsEmpty'], 'public-consumer-compile-failed')
        record['consumerClassesBefore'] = helper.class_facts(cohort)
        record['stage'] = 'database-create'
        master = secrets.token_hex(32).encode('ascii')
        creation = children.start('database-create',['/usr/sbin/kdb5_util','-r',realm,'-d',
            '/state/fixture/principal','-k','aes256-cts-hmac-sha384-192','-sf','/state/fixture/stash','create','-s'],
            environment, master+b'\n'+master+b'\n')
        del master
        check(children.wait(creation,10) == 0, 'native-database-create-failed')
        for role, principal in [('client',cohort['clientPrincipal']),('acceptor',cohort['acceptorPrincipal'])]:
            record['stage'] = role+'-add'
            creation = children.start(role+'-add',base+['addprinc','-randkey','-e',
                'aes256-cts-hmac-sha384-192:normal','+requires_preauth','-allow_forwardable','-allow_proxiable',principal],environment)
            check(children.wait(creation,10) == 0, 'native-principal-create-failed')
            record['stage'] = role+'-export'
            extraction = children.start(role+'-export',base+['ktadd','-k','/state/fixture/'+role+'.keytab',
                '-norandkey',principal],environment)
            check(children.wait(extraction,10) == 0, 'native-keytab-export-failed')
            record.setdefault('keytabAttributes',{})[role] = helper.keytab_metadata(STATE/(role+'.keytab'),principal)
        record['stage'] = 'kdc-start-and-bind'
        kdc = children.start('kdc',['/usr/sbin/krb5kdc','-n','-r',realm,'-d','/state/fixture/principal'],environment)
        record['actualKdcPidOwnedSockets'] = helper.kdc_ready(kdc)
        args = ['/opt/java/openjdk/bin/java','-Xms16m','-Xmx192m','-XX:+ExitOnOutOfMemoryError',
            '-XX:ErrorFile=/state/fixture/java-fatal.log',
            '-Xlog:class+load=info:file=/state/fixture/class-load.log:uptime,level,tags',
            '--add-modules','jdk.security.auth,jdk.security.jgss']
        for module,item in cohort['moduleBuild']['moduleJars'].items():
            args += ['--patch-module',module+'='+str(INPUT/item['path'])]
        args += ['-Djavax.security.auth.useSubjectCredsOnly=true',
                 '-Djava.security.krb5.conf=/state/fixture/krb5.conf','-Dsun.security.krb5.disableReferrals=true',
                 '-classpath',str(CODE),'HealthyMetadataGreen']
        record['stage'] = 'healthy-green-java'
        java = children.start('healthy-java',args,{'PATH':'/usr/bin:/bin','LANG':'C','HOME':str(STATE/'home')})
        code = children.wait(java,45)
        check(java['stderr'].stat().st_size == 0, 'green-public-output-shape')
        value = public_result(java['stdout'])
        record['publicConsumer'] = value
        check(code == 0 and value['passed'] is True and value['stage'] == 'green-observed'
              and all(value[k] is True for k in ['healthyEstablished','metadataVerified','independentArrays',
                  'messageVerified','postMessageMetadataVerified','cleanupReturned'])
              and value['metadataQueries'] == 4 and value['wrapCalls'] == value['unwrapCalls'] == 1,
              'green-not-observed')
        record['actualClassModuleOrigins'] = origins(cohort)
        record['consumerClassesAfter'] = helper.class_facts(cohort)
        check(record['consumerClassesBefore'] == record['consumerClassesAfter'], 'consumer-artifacts-changed')
        record['greenObserved'] = True
        record['passed'] = True
        record['stage'] = 'green-observed'
    except BaseException as error:
        record['failureType'] = type(error).__name__
        record['failureCode'] = error.code if isinstance(error,GreenFailure) else (
            error.code if helper is not None and isinstance(error,helper.FixtureFailure) else 'noncheck-exception')
    finally:
        record['stateDirectoryCreatedByController'] = state_owned
        record['codeDirectoryCreatedByController'] = code_owned
        if children is not None:
            record['allOwnedChildrenWaited'] = children.retire_all()
            record['forcedChildTerminationObserved'] = any(v.get('killSent',False) for v in record['children'])
            if not record['allOwnedChildrenWaited'] or record['forcedChildTerminationObserved']:
                record['passed'] = False
        try:
            if helper is not None and before is not None:
                record['runtimeAfter'] = helper.runtime_facts(cohort)
                check(before == record['runtimeAfter'], 'runtime-inputs-changed')
            if bindings is not None:
                record['inputAfter'] = inputs(cohort)
                check(bindings == record['inputAfter'], 'source-inputs-changed')
            if record['allOwnedChildrenWaited']:
                if state_owned and STATE.exists():
                    shutil.rmtree(STATE)
                if code_owned and CODE.exists():
                    shutil.rmtree(CODE)
                record['credentialStateRemoved'] = not STATE.exists() and not CODE.exists()
            if not record['credentialStateRemoved']:
                record['passed'] = False
        except BaseException as error:
            record['postCheckFailureType'] = type(error).__name__
            record['postCheckFailureCode'] = error.code if isinstance(error,GreenFailure) else 'noncheck-exception'
            record['passed'] = False
        data = (json.dumps(record,indent=2)+'\n').encode()
        check(len(data) <= 524288, 'fixture-receipt-bound')
        (OUTPUT/'fixture-result.json').write_bytes(data)
    print(json.dumps({'passed':record['passed'],'greenObserved':record['greenObserved']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
