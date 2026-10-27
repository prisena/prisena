#!/usr/bin/env python3
"""Normal RFC4752 driver input; execution requires a separately reviewed frozen cohort."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import sys

INPUT = Path('/input')
OUTPUT = Path('/owned-output')
STATE = Path('/state/fixture')
CODE = Path('/tmp/fixture-code')
COHORT_SHA256 = 'e7a1f31c2472b11f9b0601ccacbdd61a24bbf5d7162ffe7113230cbed5422aa5'
JAVA_SHA256 = '8121ba3dd14871dea2676398745124c79be8990f36bb6c6bdeccf6a9fbf64cc4'
SOURCE_SHA256 = '8aaf75b2afd2b41725fbe1d3be03a7d3d8eeddc8573bcf0d41e7c0eeaf914a70'
BORROWED_SHA256 = {
    'reused/normal-helper.py': '2f5f8c918cb721a406f5c04afa61584dd08faf706f86cdc523d0ec3e3dbea35d',
    'reused/red-cohort.json': '6e58e4794974d9c20212f171383438da1778b0a0e525b9b0c862850ef421bc05',
    'reused/healthy-red-verification.json': '901ce9fa606faab787ed05dc516219b81528b0858915b3e8bd777eb5ff7640c3',
    'reused/gss-green-helper.py': '1627a020b569f8633ce3ca4ded57e03f2262660db95d948e341fe35b645f4e4a',
    'reused/gss-green-cohort.json': '1dc6400b038dd5f6019d162f5178925e71c9099895c4daa7cd5ca24b1074747a',
    'reused/gss-green-verification.json': 'b530391bc64f69b019c6405aa7ba7a96d73d967a33f5dc148c97290b1aa76dd9',
    'additional-source.json': 'dd994feb7117f445411dc8a25c8b1fdfe8f746dcf9add391350dbdcbbb932f97',
    'upstream/org/ietf/jgss/MessageProp.java': '797b2120134f7a86d098fde06eef0cf79067c7ee064c34eb3dc64915e4743061',
    'upstream/org/ietf/jgss/GSSContext.java': '05e36321a378040c634230c5dd0f45f2ab6249ca439c780892b658612f6afc94',
}
INPUT_FILES = frozenset({
    'fixture.py', 'Rfc4752Positive.java', 'cohort.json', 'SOURCE.md', 'run_fixture.py',
    'reused/normal-helper.py', 'reused/red-cohort.json', 'reused/healthy-red-verification.json',
    'reused/gss-green-helper.py', 'reused/gss-green-cohort.json', 'reused/gss-green-verification.json',
    'additional-source.json', 'upstream/org/ietf/jgss/MessageProp.java', 'upstream/org/ietf/jgss/GSSContext.java',
    'modules/source-changes.json', 'modules/parent-audit.json', 'modules/controller.json', 'modules/result.json',
    'modules/artifact-before.json', 'modules/artifact-after.json',
    'modules/java.security.jgss-prototype.jar', 'modules/jdk.security.jgss-prototype.jar',
})
BOOLEAN_FIELDS = (
    'passed', 'healthyEstablished', 'metadataVerified', 'emptySaslResponseConsumed',
    'finalClientOutputWasNull', 'layerNegotiated', 'selfAuthorized', 'controlPropertiesVerified',
    'metadataAfterLayerVerified', 'messageVerified', 'applicationPropertiesVerified',
    'postMessageMetadataVerified', 'cleanupReturned',
)
INTEGER_FIELDS = (
    'finalClientOutputBytes', 'metadataQueries', 'controlWrapCalls', 'controlUnwrapCalls',
    'applicationWrapCalls', 'applicationUnwrapCalls', 'offerTokenBytes', 'selectionTokenBytes',
    'wrappedTokenBytes', 'applicationRecordBytes', 'serverReceiveMax', 'clientReceiveMax',
    'clientSendPlaintextLimit', 'serverSendPlaintextLimit', 'publicMessageBytes',
    'gssMajor', 'gssMinor', 'processingCalls', 'aggregateTokenBytes',
)
PUBLIC_STAGES = (
    'preconditions', 'client-login', 'acceptor-login', 'explicit-credentials', 'public-contexts',
    'normal-handshake', 'metadata-before-layer', 'empty-sasl-response-before-offer',
    'server-layer-offer', 'client-layer-selection', 'default-self-authorization',
    'metadata-after-layer-success', 'one-confidential-sasl-record', 'metadata-after-application',
    'rfc4752-positive-observed',
)
FIXED_FAILURES = frozenset({
    'no-driver-arguments', 'input-path-shape', 'input-file-shape', 'input-file-bound',
    'input-file-changed', 'input-manifest-shape', 'input-file-mismatch', 'input-byte-bound',
    'cohort-source-mismatch', 'cohort-shape', 'java-source-mismatch', 'source-spec-mismatch',
    'borrowed-source-mismatch', 'helper-definition-mismatch', 'historical-green-binding-mismatch',
    'baseline-setup-drift', 'module-build-drift', 'helper-import-unavailable',
    'fresh-private-state-required', 'public-consumer-compile-failed', 'native-database-create-failed',
    'native-principal-create-failed', 'native-keytab-export-failed',
    'public-output-shape', 'public-field-domain', 'public-metadata-domain', 'public-cross-field-mismatch',
    'normal-rfc4752-not-observed', 'consumer-artifacts-changed', 'runtime-inputs-changed',
    'source-inputs-changed', 'private-state-removal-failed', 'fixture-receipt-bound',
})


class FixtureFailure(Exception):
    def __init__(self, code):
        self.code = code if code in FIXED_FAILURES else 'unclassified-rfc4752-check'
        super().__init__(self.code)


def check(condition, code):
    if not condition:
        raise FixtureFailure(code)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def regular_bytes(path, ceiling=1048576):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input-path-shape')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and stat.S_IMODE(before.st_mode) == 0o644,
          'input-file-shape')
    check(before.st_size <= ceiling, 'input-file-bound')
    with path.open('rb') as stream:
        data = stream.read(ceiling + 1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_mode, item.st_size,
                             item.st_mtime_ns, item.st_ctime_ns)
    check(identity(before) == identity(after) and len(data) == before.st_size, 'input-file-changed')
    return data


def unique_object(pairs):
    value = {}
    for name, item in pairs:
        check(name not in value, 'public-output-shape')
        value[name] = item
    return value


def json_value(data):
    # The public consumer prints only the fixed scalar/array schema below.
    return json.loads(data, object_pairs_hook=unique_object)


def independent_inputs():
    """Refuse before any helper import or child when exact snapshot/source binding differs."""
    cohort_data = regular_bytes(INPUT/'cohort.json', 65536)
    check(digest(cohort_data) == COHORT_SHA256, 'cohort-source-mismatch')
    cohort = json_value(cohort_data)
    check(cohort['schema'] == 'prisena-rfc4752-normal-positive-inputs-v1'
          and cohort['phase'] == 'rfc4752-positive'
          and isinstance(cohort['inputFiles'], list) and len(cohort['inputFiles']) == 22
          and set(cohort['inputFiles']) == INPUT_FILES, 'cohort-shape')
    manifest_data = regular_bytes(INPUT/'input-manifest.json', 65536)
    declared = json_value(manifest_data)
    check(isinstance(declared, dict) and set(declared) == INPUT_FILES, 'input-manifest-shape')
    actual = set()
    for path in INPUT.rglob('*'):
        check(not path.is_symlink(), 'input-path-shape')
        if path.is_file():
            actual.add(str(path.relative_to(INPUT)))
    check(actual == INPUT_FILES | {'input-manifest.json'}, 'input-manifest-shape')
    facts = {}
    total = len(manifest_data)
    for name in sorted(INPUT_FILES):
        fact = declared[name]
        check(isinstance(fact, dict) and type(fact.get('bytes')) is int
              and 0 <= fact['bytes'] <= 1048576
              and isinstance(fact.get('sha256'), str)
              and re.fullmatch('[0-9a-f]{64}', fact['sha256']) is not None
              and fact.get('mode') == '0o644', 'input-manifest-shape')
        data = regular_bytes(INPUT/name)
        check(len(data) == fact['bytes'] and digest(data) == fact['sha256'], 'input-file-mismatch')
        facts[name] = {'sha256': fact['sha256'], 'bytes': len(data), 'mode': '0o644'}
        total += len(data)
    check(total <= 4194304, 'input-byte-bound')
    check(facts['cohort.json']['sha256'] == COHORT_SHA256, 'cohort-source-mismatch')
    check(facts['Rfc4752Positive.java']['sha256'] == JAVA_SHA256, 'java-source-mismatch')
    check(facts['SOURCE.md']['sha256'] == SOURCE_SHA256 == cohort['sourceSpecSha256'], 'source-spec-mismatch')
    check(set(cohort['borrowedInputs']) == set(BORROWED_SHA256), 'borrowed-source-mismatch')
    for name, expected in BORROWED_SHA256.items():
        borrowed = cohort['borrowedInputs'][name]
        check(facts[name]['sha256'] == expected == borrowed['sha256']
              and facts[name]['bytes'] == borrowed['bytes'] and borrowed['mode'] == '0o644',
              'borrowed-source-mismatch')
    definitions = cohort['helperDefinitions']
    for path_key, hash_key, path in [
            ('greenInput', 'greenSha256', 'reused/gss-green-helper.py'),
            ('greenCohortInput', 'greenCohortSha256', 'reused/gss-green-cohort.json'),
            ('greenProofInput', 'greenProofSha256', 'reused/gss-green-verification.json')]:
        check(definitions[path_key] == path and definitions[hash_key] == BORROWED_SHA256[path],
              'helper-definition-mismatch')
    check(definitions['ordinaryGreenCalls'] == ['inputs', 'normal_helper', 'origins']
          and definitions['ordinaryRedCalls'] == ['Children', 'runtime_facts', 'profiles',
              'keytab_metadata', 'kdc_ready', 'class_facts', 'sha'], 'helper-definition-mismatch')
    previous = json_value(regular_bytes(INPUT/definitions['greenCohortInput'], 65536))
    for key in ['image', 'os', 'architecture', 'tools', 'staticLibraryCandidates', 'resources',
                'nativeEnvironment', 'realm', 'clientPrincipal', 'acceptorPrincipal',
                'adminPrincipal', 'kdcAddress', 'kdcPort', 'metadataSelector', 'reuse']:
        check(cohort[key] == previous[key], 'baseline-setup-drift')
    for key in ['status', 'sourceChanges', 'parentReceipt', 'receipts', 'coreSource14',
                'sourceFreezeSha256', 'contextSourceSha256', 'moduleJars']:
        check(cohort['moduleBuild'][key] == previous['moduleBuild'][key], 'module-build-drift')
    proof = json_value(regular_bytes(INPUT/definitions['greenProofInput'], 65536))
    historical = proof['sourceBinding']['exactExecutionInputSha256']
    basis = cohort['gssOnlyBasis']
    check(historical['fixture.py'] == definitions['greenSha256']
          and historical['cohort.json'] == definitions['greenCohortSha256']
          and proof['historicalRun']['receipts']['parent-audit.json']['sha256'] == basis['actualGreenRootAuditSha256']
          and proof['historicalRun']['sourceFreeze']['sha256'] == basis['actualGreenSourceFreezeSha256']
          and proof['actualPublicConsumer']['schema'] == 'prisena-healthy-metadata-green-v1'
          and proof['actualPublicConsumer']['passed'] is True, 'historical-green-binding-mismatch')
    return cohort, {'manifestSha256': digest(manifest_data), 'inputCount': len(facts),
                    'inputBytesIncludingManifest': total, 'sourceFiles': facts,
                    'helperDefinitionsVerifiedBeforeImport': True,
                    'historicalGssOnlyProofIsNotNewRfc4752Evidence': True}


def green_definitions(cohort):
    path = INPUT/cohort['helperDefinitions']['greenInput']
    check(digest(regular_bytes(path)) == BORROWED_SHA256['reused/gss-green-helper.py'],
          'helper-definition-mismatch')
    spec = importlib.util.spec_from_file_location('_prisena_rfc4752_green_definitions', path)
    check(spec is not None and spec.loader is not None, 'helper-import-unavailable')
    module = importlib.util.module_from_spec(spec)
    # Exact audited definitions only: neither imported module has __name__ == '__main__'.
    spec.loader.exec_module(module)
    return module


def metadata_domain(value):
    if value is None:
        return False
    check(isinstance(value, list) and len(value) == 9
          and all(type(item) is int and -(2**31) <= item < 2**31 for item in value),
          'public-metadata-domain')
    version, phase, side, enctype, length, role, stored, effective, delegated = value
    check((version, phase, side, enctype, length) == (1, 1, 1, 20, 32)
          and role in (0, 1, 2) and (stored & ~0x3f) == 0 and (effective & ~0x3f) == 0
          and delegated == 0, 'public-metadata-domain')
    expected = (stored & 0x33) | (0x0c if stored & 0x0c else 0) | (1 if delegated == 1 else 0)
    check(effective == expected and (effective & 0x3e) == 0x3e and (effective & 0x41) == 0,
          'public-metadata-domain')
    return True


def public_result(path):
    info = path.lstat()
    check(stat.S_ISREG(info.st_mode) and not path.is_symlink() and info.st_size <= 8192,
          'public-output-shape')
    with path.open('rb') as stream:
        data = stream.read(8193)
    check(len(data) == info.st_size and len(data) <= 8192, 'public-output-shape')
    value = json_value(data)
    expected = set(BOOLEAN_FIELDS + INTEGER_FIELDS + ('schema', 'metadata', 'stage', 'failureType'))
    check(isinstance(value, dict) and set(value) == expected and len(expected) == 36
          and value['schema'] == 'prisena-rfc4752-normal-positive-v1', 'public-output-shape')
    check(all(type(value[name]) is bool for name in BOOLEAN_FIELDS)
          and all(type(value[name]) is int for name in INTEGER_FIELDS)
          and value['stage'] in PUBLIC_STAGES
          and isinstance(value['failureType'], str)
          and (value['failureType'] == '' or re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$]{0,127}', value['failureType']) is not None),
          'public-field-domain')
    check(value['finalClientOutputBytes'] in (-1, 0)
          and 0 <= value['metadataQueries'] <= 3
          and 0 <= value['controlUnwrapCalls'] <= value['controlWrapCalls'] <= 2
          and 0 <= value['applicationUnwrapCalls'] <= value['applicationWrapCalls'] <= 1
          and 0 <= value['offerTokenBytes'] <= 65536 and 0 <= value['selectionTokenBytes'] <= 65536
          and 0 <= value['wrappedTokenBytes'] <= 32768
          and 0 <= value['applicationRecordBytes'] <= 32772
          and value['serverReceiveMax'] == 65536 and value['clientReceiveMax'] == 32768
          and -1 <= value['clientSendPlaintextLimit'] <= 65536
          and -1 <= value['serverSendPlaintextLimit'] <= 32768
          and value['publicMessageBytes'] == 32 and -1 <= value['gssMajor'] <= 100
          and -(2**31) <= value['gssMinor'] < 2**31 and 0 <= value['processingCalls'] <= 8
          and 0 <= value['aggregateTokenBytes'] <= 524288, 'public-field-domain')
    has_metadata = metadata_domain(value['metadata'])
    check(has_metadata == value['metadataVerified'], 'public-cross-field-mismatch')
    if value['healthyEstablished']:
        check(value['finalClientOutputBytes'] == 0 and value['processingCalls'] > 0
              and value['aggregateTokenBytes'] > 0, 'public-cross-field-mismatch')
    if value['metadataVerified']:
        check(value['healthyEstablished'] and value['metadataQueries'] >= 1, 'public-cross-field-mismatch')
    if value['emptySaslResponseConsumed']:
        check(value['metadataVerified'] and value['finalClientOutputBytes'] == 0, 'public-cross-field-mismatch')
    if value['controlPropertiesVerified']:
        check(value['emptySaslResponseConsumed'] and value['controlWrapCalls'] == value['controlUnwrapCalls'] == 2
              and value['offerTokenBytes'] > 0 and value['selectionTokenBytes'] > 0, 'public-cross-field-mismatch')
    if value['selfAuthorized'] or value['layerNegotiated']:
        check(value['emptySaslResponseConsumed'] and value['controlPropertiesVerified'], 'public-cross-field-mismatch')
    if value['layerNegotiated']:
        check(value['selfAuthorized'], 'public-cross-field-mismatch')
    if value['metadataAfterLayerVerified']:
        check(value['layerNegotiated'] and value['metadataQueries'] >= 2, 'public-cross-field-mismatch')
    if value['applicationRecordBytes']:
        check(value['wrappedTokenBytes'] > 0
              and value['applicationRecordBytes'] == value['wrappedTokenBytes'] + 4, 'public-cross-field-mismatch')
    if value['messageVerified'] or value['applicationPropertiesVerified']:
        check(value['metadataAfterLayerVerified'] and value['applicationWrapCalls'] == value['applicationUnwrapCalls'] == 1
              and value['wrappedTokenBytes'] > 0 and value['applicationRecordBytes'] == value['wrappedTokenBytes'] + 4
              and value['clientSendPlaintextLimit'] >= 32 and value['serverSendPlaintextLimit'] >= 32,
              'public-cross-field-mismatch')
    if value['messageVerified']:
        check(value['applicationPropertiesVerified'], 'public-cross-field-mismatch')
    if value['postMessageMetadataVerified']:
        check(value['messageVerified'] and value['metadataQueries'] == 3, 'public-cross-field-mismatch')
    required = ('healthyEstablished', 'metadataVerified', 'emptySaslResponseConsumed', 'layerNegotiated',
                'selfAuthorized', 'controlPropertiesVerified', 'metadataAfterLayerVerified', 'messageVerified',
                'applicationPropertiesVerified', 'postMessageMetadataVerified', 'cleanupReturned')
    computed_pass = (all(value[name] for name in required) and value['metadataQueries'] == 3
                     and value['controlWrapCalls'] == value['controlUnwrapCalls'] == 2
                     and value['applicationWrapCalls'] == value['applicationUnwrapCalls'] == 1
                     and value['failureType'] == '')
    check(value['passed'] == computed_pass, 'public-cross-field-mismatch')
    if value['passed']:
        check(value['stage'] == 'rfc4752-positive-observed' and value['gssMajor'] == value['gssMinor'] == -1,
              'public-cross-field-mismatch')
    return value


def failure_details(error, green, helper):
    if isinstance(error, FixtureFailure):
        code = error.code
    elif green is not None and isinstance(error, green.GreenFailure):
        code = 'green-definition/' + error.code
    elif helper is not None and isinstance(error, helper.FixtureFailure):
        code = 'normal-definition/' + error.code
    else:
        code = 'noncheck-exception'
    return {'type': type(error).__name__, 'code': code}


def main():
    os.umask(0o077)
    record = {'schema': 'prisena-rfc4752-normal-fixture-v1', 'phase': 'rfc4752-positive',
              'passed': False, 'stage': 'independent-input-binding', 'children': [],
              'rfc4752Observed': False, 'allOwnedChildrenWaited': False,
              'credentialStateRemoved': False, 'fullRuntimeNativeClosureQualified': False,
              'fullAuthenticationQualified': False, 'hdfsExecuted': False,
              'applicationRuntimeAdopted': False, 'credentialErasureQualified': False}
    cohort = None
    green = None
    helper = None
    children = None
    before = None
    bindings = None
    state_owned = False
    code_owned = False
    try:
        check(len(sys.argv) == 1, 'no-driver-arguments')
        cohort, independent = independent_inputs()
        green = green_definitions(cohort)
        bindings = {'independent': independent, 'moduleBuild': green.inputs(cohort)}
        helper = green.normal_helper(cohort)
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
        base = ['/usr/sbin/kadmin.local', '-r', realm, '-p', cohort['adminPrincipal'],
                '-d', '/state/fixture/principal']
        enum_jar = str(INPUT/cohort['moduleBuild']['moduleJars']['jdk.security.jgss']['path'])
        record['stage'] = 'consumer-compile'
        compiler = children.start('consumer-compile', ['/opt/java/openjdk/bin/javac', '-J-Xmx128m',
            '-source', '17', '-target', '17', '--system', '/opt/java/openjdk',
            '--add-modules', 'jdk.security.auth,jdk.security.jgss', '-proc:none', '-implicit:none',
            '-encoding', 'UTF-8', '-g:source,lines', '-Xlint:all', '-Werror',
            '--patch-module', 'jdk.security.jgss='+enum_jar, '-classpath', str(CODE), '-d', str(CODE),
            '/input/Rfc4752Positive.java'], {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(STATE/'home')})
        check(children.wait(compiler, 20) == 0 and compiler['record']['privateDiagnosticsEmpty'],
              'public-consumer-compile-failed')
        record['consumerClassesBefore'] = helper.class_facts(cohort)
        record['stage'] = 'database-create'
        master = secrets.token_hex(32).encode('ascii')
        creation = children.start('database-create', ['/usr/sbin/kdb5_util', '-r', realm, '-d',
            '/state/fixture/principal', '-k', 'aes256-cts-hmac-sha384-192', '-sf',
            '/state/fixture/stash', 'create', '-s'], environment, master+b'\n'+master+b'\n')
        del master
        check(children.wait(creation, 10) == 0, 'native-database-create-failed')
        for role, principal in [('client', cohort['clientPrincipal']), ('acceptor', cohort['acceptorPrincipal'])]:
            record['stage'] = role+'-add'
            creation = children.start(role+'-add', base+['addprinc', '-randkey', '-e',
                'aes256-cts-hmac-sha384-192:normal', '+requires_preauth', '-allow_forwardable',
                '-allow_proxiable', principal], environment)
            check(children.wait(creation, 10) == 0, 'native-principal-create-failed')
            record['stage'] = role+'-export'
            extraction = children.start(role+'-export', base+['ktadd', '-k',
                '/state/fixture/'+role+'.keytab', '-norandkey', principal], environment)
            check(children.wait(extraction, 10) == 0, 'native-keytab-export-failed')
            record.setdefault('keytabAttributes', {})[role] = helper.keytab_metadata(STATE/(role+'.keytab'), principal)
        record['stage'] = 'kdc-start-and-bind'
        kdc = children.start('kdc', ['/usr/sbin/krb5kdc', '-n', '-r', realm,
                                   '-d', '/state/fixture/principal'], environment)
        record['actualKdcPidOwnedSockets'] = helper.kdc_ready(kdc)
        args = ['/opt/java/openjdk/bin/java', '-Xms16m', '-Xmx192m', '-XX:+ExitOnOutOfMemoryError',
                '-XX:ErrorFile=/state/fixture/java-fatal.log',
                '-Xlog:class+load=info:file=/state/fixture/class-load.log:uptime,level,tags',
                '--add-modules', 'jdk.security.auth,jdk.security.jgss']
        for module, item in cohort['moduleBuild']['moduleJars'].items():
            args += ['--patch-module', module+'='+str(INPUT/item['path'])]
        args += ['-Djavax.security.auth.useSubjectCredsOnly=true',
                 '-Djava.security.krb5.conf=/state/fixture/krb5.conf',
                 '-Dsun.security.krb5.disableReferrals=true', '-classpath', str(CODE), 'Rfc4752Positive']
        record['stage'] = 'normal-rfc4752-java'
        java = children.start('rfc4752-java', args, {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(STATE/'home')})
        code = children.wait(java, 45)
        check(java['stderr'].stat().st_size == 0, 'public-output-shape')
        value = public_result(java['stdout'])
        record['publicConsumer'] = value
        check(code == 0 and value['passed'] is True, 'normal-rfc4752-not-observed')
        record['actualClassModuleOrigins'] = green.origins(cohort)
        record['consumerClassesAfter'] = helper.class_facts(cohort)
        check(record['consumerClassesBefore'] == record['consumerClassesAfter'], 'consumer-artifacts-changed')
        record['rfc4752Observed'] = True
        record['passed'] = True
        record['stage'] = 'rfc4752-positive-observed'
    except BaseException as error:
        record['failure'] = failure_details(error, green, helper)
    finally:
        record['stateDirectoryCreatedByController'] = state_owned
        record['codeDirectoryCreatedByController'] = code_owned
        post_failures = []
        if children is not None:
            try:
                record['allOwnedChildrenWaited'] = children.retire_all()
                record['forcedChildTerminationObserved'] = any(item.get('killSent', False) for item in record['children'])
                record['allOwnedChildrenExitedZero'] = all(
                    item.get('actualWaitReturned') is True and item.get('exitCode') == 0 for item in record['children'])
                if (not record['allOwnedChildrenWaited'] or record['forcedChildTerminationObserved']
                        or not record['allOwnedChildrenExitedZero']):
                    record['passed'] = False
            except BaseException as error:
                post_failures.append(failure_details(error, green, helper))
                record['passed'] = False
        try:
            if helper is not None and before is not None:
                record['runtimeAfter'] = helper.runtime_facts(cohort)
                check(before == record['runtimeAfter'], 'runtime-inputs-changed')
        except BaseException as error:
            post_failures.append(failure_details(error, green, helper))
        try:
            if bindings is not None:
                after_cohort, after_independent = independent_inputs()
                record['inputAfter'] = {'independent': after_independent, 'moduleBuild': green.inputs(after_cohort)}
                check(cohort == after_cohort and bindings == record['inputAfter'], 'source-inputs-changed')
        except BaseException as error:
            post_failures.append(failure_details(error, green, helper))
        try:
            if record['allOwnedChildrenWaited']:
                if state_owned and STATE.exists():
                    shutil.rmtree(STATE)
                if code_owned and CODE.exists():
                    shutil.rmtree(CODE)
                record['credentialStateRemoved'] = not STATE.exists() and not CODE.exists()
            check(record['credentialStateRemoved'], 'private-state-removal-failed')
        except BaseException as error:
            post_failures.append(failure_details(error, green, helper))
        if post_failures:
            record['postCheckFailures'] = post_failures
            record['passed'] = False
        data = (json.dumps(record, indent=2)+'\n').encode()
        check(len(data) <= 524288, 'fixture-receipt-bound')
        (OUTPUT/'fixture-result.json').write_bytes(data)
    print(json.dumps({'passed': record['passed'], 'rfc4752Observed': record['rfc4752Observed']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
