#!/usr/bin/env python3
"""Normal real-receiver fixture definition; execution requires reviewed frozen bindings."""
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
import zipfile

INPUT = Path('/input')
OUTPUT = Path('/owned-output')
STATE = Path('/state/fixture')
CODE = Path('/tmp/fixture-code')
COHORT_SHA256 = 'd070f3e2e9f64405a78afc94cc2f1b59567a8d2b972c6554e347bfd6e0a48464'
JAVA_SHA256 = 'b43049b31b5b811ce9a49d4afadcda4b925f6b9381fa957a48ae494ac923972b'
SOURCE_SHA256 = 'bf52948a646f47b596a888e6081e51d75a4ba5c132dde70a73606a141e4c14e7'
BORROWED_SHA256 = {'reused/normal-helper.py': '2f5f8c918cb721a406f5c04afa61584dd08faf706f86cdc523d0ec3e3dbea35d', 'reused/red-cohort.json': '6e58e4794974d9c20212f171383438da1778b0a0e525b9b0c862850ef421bc05', 'reused/healthy-red-verification.json': '901ce9fa606faab787ed05dc516219b81528b0858915b3e8bd777eb5ff7640c3', 'reused/gss-green-helper.py': '1627a020b569f8633ce3ca4ded57e03f2262660db95d948e341fe35b645f4e4a', 'reused/gss-green-cohort.json': '1dc6400b038dd5f6019d162f5178925e71c9099895c4daa7cd5ca24b1074747a', 'reused/gss-green-verification.json': 'b530391bc64f69b019c6405aa7ba7a96d73d967a33f5dc148c97290b1aa76dd9', 'additional-source.json': 'dd994feb7117f445411dc8a25c8b1fdfe8f746dcf9add391350dbdcbbb932f97', 'upstream/org/ietf/jgss/MessageProp.java': '797b2120134f7a86d098fde06eef0cf79067c7ee064c34eb3dc64915e4743061', 'upstream/org/ietf/jgss/GSSContext.java': '05e36321a378040c634230c5dd0f45f2ab6249ca439c780892b658612f6afc94'}
INPUT_FILES = frozenset(['ReceiverNormal.java', 'fixture.py', 'cohort.json', 'SOURCE.md', 'run_fixture.py', 'reused/normal-helper.py', 'reused/red-cohort.json', 'reused/healthy-red-verification.json', 'reused/gss-green-helper.py', 'reused/gss-green-cohort.json', 'reused/gss-green-verification.json', 'additional-source.json', 'upstream/org/ietf/jgss/MessageProp.java', 'upstream/org/ietf/jgss/GSSContext.java', 'modules/source-changes.json', 'modules/parent-audit.json', 'modules/controller.json', 'modules/result.json', 'modules/artifact-before.json', 'modules/artifact-after.json', 'modules/java.security.jgss-prototype.jar', 'modules/jdk.security.jgss-prototype.jar', 'hadoop-cohort.json', 'receiver/source-freeze.json', 'receiver/cohort.json', 'receiver/parent-audit.json', 'receiver/controller.json', 'receiver/result.json', 'receiver/artifact-before.json', 'receiver/artifact-after.json', 'receiver/receiver.jar'])
BOOLEAN_FIELDS = (
    'passed', 'receiverNegotiated', 'clientNegotiated', 'terminalSuccessObserved',
    'emptyCompletionObserved', 'finalClientOutputWasNull', 'adaptersReused', 'cleanEof',
    'serverWorkerStarted', 'clientWorkerStarted', 'serverWorkerJoined', 'clientWorkerJoined',
    'forcedWakeup', 'cleanupReturned', 'serverPeerCloseReturned', 'clientPeerCloseReturned',
    'listenerCloseReturned', 'serverContextCloseReturned', 'clientContextCloseReturned',
    'serverCredentialCloseReturned', 'clientCredentialCloseReturned',
)
INTEGER_FIELDS = (
    'readRequests', 'readAcknowledgements', 'controlSent', 'controlReceived', 'controlBodyBytes',
    'clientProcessingCalls', 'clientApplicationWraps', 'clientApplicationUnwraps',
    'firstResponseRecords', 'secondResponseRecords', 'maxResponseTokenBytes',
    'clientSendPlaintextLimit', 'serverReceiveMax', 'clientReceiveMax', 'firstResponseBytes',
    'secondResponseBytes', 'serverGssMajor', 'serverGssMinor', 'clientGssMajor', 'clientGssMinor',
)
MAIN_STAGES = ('preconditions','client-login','acceptor-login','listener-bind','real-workers','normal-receiver-observed')
SERVER_STAGES = ('not-started','server-accept','server-explicit-context','receiver-negotiate',
    'receiver-first-read-ack','receiver-chunked-output','receiver-reused-read-ack',
    'receiver-clean-eof','receiver-normal-complete')
CLIENT_STAGES = ('not-started','client-connect','client-explicit-context','client-hadoop-handshake',
    'client-layer-selection','client-split-read-ack','client-chunked-response',
    'client-reused-read-ack','client-half-close','client-normal-complete')
FIXED_FAILURES = frozenset({
    'no-driver-arguments','input-path-shape','input-file-shape','input-file-bound','input-file-changed',
    'input-manifest-shape','input-file-mismatch','input-byte-bound','cohort-source-mismatch','cohort-shape',
    'java-source-mismatch','source-spec-mismatch','borrowed-source-mismatch','helper-definition-mismatch',
    'baseline-setup-drift','module-build-drift','helper-import-unavailable','receiver-build-pending',
    'receiver-record-binding','receiver-source-binding','receiver-jar-binding','receiver-class-origin',
    'hadoop-cohort-binding','hadoop-artifact-binding','hadoop-class-origin','public-output-shape','public-field-domain',
    'public-cross-field-mismatch','fresh-private-state-required','public-consumer-compile-failed',
    'native-database-create-failed','native-principal-create-failed','native-keytab-export-failed',
    'normal-receiver-not-observed','consumer-artifacts-changed','runtime-inputs-changed',
    'source-inputs-changed','private-state-removal-failed','fixture-receipt-bound',
})

class FixtureFailure(Exception):
    def __init__(self, code):
        self.code = code if code in FIXED_FAILURES else 'unclassified-receiver-check'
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
    cohort_data = regular_bytes(INPUT/'cohort.json', 65536)
    check(digest(cohort_data) == COHORT_SHA256, 'cohort-source-mismatch')
    cohort = json_value(cohort_data)
    check(cohort['schema'] == 'prisena-receiver-normal-inputs-v1' and cohort['phase'] == 'receiver-normal'
          and len(cohort['inputFiles']) == len(INPUT_FILES) == 31
          and set(cohort['inputFiles']) == INPUT_FILES, 'cohort-shape')
    # Pending artifacts refuse before any helper import, compiler, login or native child.
    check(cohort['receiverBuild']['status'] == 'bound', 'receiver-build-pending')
    declared_data = regular_bytes(INPUT/'input-manifest.json', 65536)
    declared = json_value(declared_data)
    check(isinstance(declared, dict) and set(declared) == INPUT_FILES, 'input-manifest-shape')
    actual = set()
    for path in INPUT.rglob('*'):
        check(not path.is_symlink(), 'input-path-shape')
        if path.is_file(): actual.add(str(path.relative_to(INPUT)))
    check(actual == INPUT_FILES | {'input-manifest.json'}, 'input-manifest-shape')
    total = len(declared_data)
    for name in sorted(INPUT_FILES):
        data = regular_bytes(INPUT/name, 1048576)
        expected = declared[name]
        check(expected['sha256'] == digest(data) and expected['bytes'] == len(data)
              and expected['mode'] == '0o644', 'input-file-mismatch')
        total += len(data)
    check(total <= 4194304, 'input-byte-bound')
    check(digest(regular_bytes(INPUT/'ReceiverNormal.java')) == JAVA_SHA256 == cohort['publicConsumerSha256'],
          'java-source-mismatch')
    check(digest(regular_bytes(INPUT/'SOURCE.md')) == SOURCE_SHA256 == cohort['sourceSpecSha256'],
          'source-spec-mismatch')
    check(set(cohort['borrowedInputs']) == set(BORROWED_SHA256), 'borrowed-source-mismatch')
    for name, expected in BORROWED_SHA256.items():
        item = cohort['borrowedInputs'][name]
        data = regular_bytes(INPUT/name)
        check(item['sha256'] == digest(data) == expected and item['bytes'] == len(data)
              and item['mode'] == '0o644', 'borrowed-source-mismatch')
    definitions = cohort['helperDefinitions']
    check(definitions['greenInput'] == 'reused/gss-green-helper.py'
          and definitions['greenSha256'] == BORROWED_SHA256['reused/gss-green-helper.py']
          and definitions['ordinaryGreenCalls'] == ['inputs','normal_helper','origins']
          and definitions['ordinaryRedCalls'] == ['Children','runtime_facts','profiles','keytab_metadata',
              'kdc_ready','class_facts','sha'], 'helper-definition-mismatch')
    previous = json_value(regular_bytes(INPUT/definitions['greenCohortInput'], 65536))
    for key in ['image','os','architecture','tools','staticLibraryCandidates','resources','nativeEnvironment',
                'realm','clientPrincipal','acceptorPrincipal','adminPrincipal','kdcAddress','kdcPort','metadataSelector','reuse']:
        check(cohort[key] == previous[key], 'baseline-setup-drift')
    for key in ['status','sourceChanges','parentReceipt','receipts','coreSource14','sourceFreezeSha256',
                'contextSourceSha256','moduleJars']:
        check(cohort['moduleBuild'][key] == previous['moduleBuild'][key], 'module-build-drift')
    # The current receiver artifact is independently gated before any dynamic import.
    receiver_inputs(cohort)
    hadoop_spec(cohort)
    return cohort, {'manifestSha256':digest(declared_data),'inputCount':len(INPUT_FILES),
                    'inputBytesIncludingManifest':total,'sourceFiles':declared,
                    'helperDefinitionsVerifiedBeforeImport':True}


def hadoop_spec(cohort):
    item = cohort['hadoopCohort']
    data = regular_bytes(INPUT/item['path'], 262144)
    check(item['path'] == 'hadoop-cohort.json' and digest(data) == item['sha256']
          and len(data) == item['bytes'] and item['mode'] == '0o644', 'hadoop-cohort-binding')
    value = json_value(data)
    check(value['image'] == cohort['image'] and len(value['classpath']) == len(set(value['classpath'])) == 328
          and set(value['classpath']) == set(value['jarsSha256']), 'hadoop-cohort-binding')
    return value


def hadoop_facts(cohort):
    value = hadoop_spec(cohort)
    facts = {}
    for name in value['classpath']:
        path = Path(name)
        check(path.is_absolute() and name.startswith('/opt/hadoop/share/hadoop/')
              and path.suffix == '.jar' and path.is_file()
              and not any(char in name for char in ':*\n\r'), 'hadoop-artifact-binding')
        stream_hash = hashlib.sha256()
        with path.open('rb') as source:
            for block in iter(lambda: source.read(65536), b''): stream_hash.update(block)
        check(stream_hash.hexdigest() == value['jarsSha256'][name], 'hadoop-artifact-binding')
        facts[name] = stream_hash.hexdigest()
    return {'classpath':value['classpath'],'jarsSha256':facts}


def receiver_inputs(cohort):
    build = cohort['receiverBuild']
    check(build['status'] == 'bound' and isinstance(build['sourceSha256'], dict)
          and build['sourceSha256'], 'receiver-build-pending')
    names = {'cohort.json','parent-audit.json','controller.json','result.json','artifact-before.json','artifact-after.json'}
    check(set(build['receipts']) == names, 'receiver-record-binding')
    records = {}
    for name, item in build['receipts'].items():
        check(item['path'] == 'receiver/'+name, 'receiver-record-binding')
        data = regular_bytes(INPUT/item['path'])
        check(digest(data) == item['sha256'], 'receiver-record-binding')
        records[name] = json_value(data)
    freeze = build['sourceFreeze']
    check(freeze['path'] == 'receiver/source-freeze.json'
          and digest(regular_bytes(INPUT/freeze['path'])) == freeze['sha256'], 'receiver-source-binding')
    artifact = build['artifact']
    check(artifact['path'] == 'receiver/receiver.jar', 'receiver-jar-binding')
    jar_data = regular_bytes(INPUT/artifact['path'])
    check(digest(jar_data) == artifact['sha256'] and len(jar_data) == artifact['bytes']
          and isinstance(artifact['entries'], dict) and artifact['entries'], 'receiver-jar-binding')
    with zipfile.ZipFile(INPUT/artifact['path']) as archive:
        entries = archive.infolist()
        check(len(entries) <= 512 and len({v.filename for v in entries}) == len(entries), 'receiver-jar-binding')
        actual = {}
        decoded_bytes = 0
        for entry in entries:
            decoded_bytes += entry.file_size
            check(not entry.filename.startswith('/') and '..' not in Path(entry.filename).parts
                  and entry.file_size <= 1048576 and decoded_bytes <= 4194304
                  and not stat.S_ISLNK(entry.external_attr >> 16), 'receiver-jar-binding')
            if not entry.is_dir(): actual[entry.filename] = digest(archive.read(entry))
        check(actual == artifact['entries'], 'receiver-jar-binding')
    parent = records['parent-audit.json']
    controller = records['controller.json']
    result = records['result.json']
    source_freeze = json_value(regular_bytes(INPUT/freeze['path']))
    jar_fact = {key:artifact[key] for key in ('sha256','bytes','entries')}
    check(source_freeze['schema'] == 'prisena-hdfs-datanode-compile-source-freeze-v1'
          and source_freeze['image'] == cohort['image']
          and source_freeze['inputCount'] == len(source_freeze['files']) <= 512
          and source_freeze['inputBytes'] == sum(item['bytes'] for item in source_freeze['files'].values())
          and {name:item['sha256'] for name,item in source_freeze['files'].items()} == build['sourceSha256'],
          'receiver-source-binding')
    rx_cohort = records['cohort.json']
    hadoop = hadoop_spec(cohort)
    check(rx_cohort['image'] == cohort['image'] and rx_cohort['classpath'] == hadoop['classpath']
          and rx_cohort['jarsSha256'] == hadoop['jarsSha256']
          and set(rx_cohort['moduleJars']) == set(cohort['moduleBuild']['moduleJars']),
          'receiver-record-binding')
    for module, expected in cohort['moduleBuild']['moduleJars'].items():
        actual_module = rx_cohort['moduleJars'][module]
        check(actual_module['sha256'] == expected['sha256'] and actual_module['entries'] == expected['entries'],
              'receiver-record-binding')
    check(parent['passed'] is True and parent['sourceFreezeSha256'] == freeze['sha256']
          and parent['cohortSha256'] == build['receipts']['cohort.json']['sha256']
          and parent['sourceFiles'] == build['sourceSha256'] and parent['receiverJar'] == jar_fact
          and parent['receiptsSha256'] == {name:build['receipts'][name]['sha256'] for name in
              ('controller.json','result.json','artifact-before.json','artifact-after.json')},
          'receiver-record-binding')
    check(all(parent[name] is True for name in ('sourceToolsJarsModulesBeforeAfterEqual',
          'allOwnedCompilerToolsWaited','allOwnedCliChildrenWaited','ownedDockerWaitRemoveExplicitAbsence',
          'sourceBeforeAfterEqual','snapshotBeforeAfterEqual','privateDockerConfigRemoved','normalContainerExit')),
          'receiver-record-binding')
    check(controller['sourceBefore'] == controller['sourceAfter']
          and {n:v['sha256'] for n,v in controller['sourceBefore'].items()} == build['sourceSha256']
          and controller['sourceBeforeAfterEqual'] is True and controller['ownedCleanupSucceeded'] is True
          and controller['ownedContainerAbsent'] is True and controller['privateDockerConfigRemoved'] is True,
          'receiver-source-binding')
    check(result['passed'] is True and result['authenticationExecuted'] is False
          and result['servicesStarted'] is False and result['hadoopBootstrapExecuted'] is False
          and result['classInitializationProbeExecuted'] is False and result['receiverJar'] == jar_fact
          and result['credentialOperationExecuted'] is False and result['dataNetworkTrafficExecuted'] is False
          and result['sourceToolsJarsModulesBeforeAfterEqual'] is True
          and result['allOwnedCompilerToolsWaited'] is True
          and records['artifact-before.json'] == records['artifact-after.json'],
          'receiver-record-binding')
    return {'sourceFreezeSha256':freeze['sha256'],'artifact':artifact,
            'receiptsSha256':{n:v['sha256'] for n,v in build['receipts'].items()}}


def classpath(cohort):
    return ':'.join([str(CODE),str(INPUT/cohort['receiverBuild']['artifact']['path']),
                     *hadoop_spec(cohort)['classpath']])


def receiver_origins(cohort):
    path = STATE/'class-load.log'
    check(path.is_file() and not path.is_symlink() and path.stat().st_size <= 1048576, 'receiver-class-origin')
    trace = path.read_text()
    expected = ['PrisenaGssDataTransferReceiver','PrisenaGssParticipant','PrisenaGssProtectedInput',
                'PrisenaGssProtectedOutput','PrisenaGssLimits','PrisenaGssFrames','PrisenaGssReadInput','PrisenaGssWire']
    origin = 'file:/input/'+cohort['receiverBuild']['artifact']['path']
    result = {}
    for short_name in expected:
        name = 'org.apache.hadoop.hdfs.protocol.datatransfer.prisena.'+short_name
        resource = name.replace('.','/')+'.class'
        check(resource in cohort['receiverBuild']['artifact']['entries'], 'receiver-class-origin')
        rows = [line.split(' source:',1)[1].strip() for line in trace.splitlines()
                if name+' source:' in line and line.split(' source:',1)[0].endswith(name)]
        check(rows == [origin], 'receiver-class-origin')
        result[name] = {'origin':origin,'jarEntrySha256':cohort['receiverBuild']['artifact']['entries'][resource]}
    return result


def hadoop_class_origins(cohort, observed_jars):
    path = STATE/'class-load.log'
    check(path.is_file() and not path.is_symlink() and path.stat().st_size <= 1048576, 'hadoop-class-origin')
    trace = path.read_text()
    names = (
        'org.apache.hadoop.hdfs.protocol.datatransfer.IOStreamPair',
        'org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$OpReadBlockProto',
        'org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$ClientReadStatusProto',
        'org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$DataTransferEncryptorMessageProto',
        'org.apache.hadoop.hdfs.protocol.proto.HdfsProtos$ExtendedBlockProto',
        'org.apache.hadoop.thirdparty.protobuf.CodedInputStream',
        'org.apache.hadoop.thirdparty.protobuf.ByteString',
    )
    duplicate_names = frozenset((
        'org.apache.hadoop.thirdparty.protobuf.CodedInputStream',
        'org.apache.hadoop.thirdparty.protobuf.ByteString',
    ))
    duplicate_jars = (
        '/opt/hadoop/share/hadoop/common/lib/hadoop-shaded-protobuf_3_25-1.5.0.jar',
        '/opt/hadoop/share/hadoop/hdfs/lib/hadoop-shaded-protobuf_3_25-1.5.0.jar',
    )
    duplicate_jar_sha256 = 'b3182ff49abd6c3ee0f0504bcea027434e7f2dfd7b5cc7111c6292ba3e9f3b8e'
    hadoop = hadoop_spec(cohort)
    check(observed_jars == hadoop['jarsSha256']
          and tuple(jar for jar in hadoop['classpath'] if jar in duplicate_jars) == duplicate_jars
          and all(observed_jars[jar] == duplicate_jar_sha256 for jar in duplicate_jars),
          'hadoop-class-origin')
    resources = {name.replace('.', '/')+'.class':name for name in names}
    candidates = {name:[] for name in names}
    candidate_bytes = {name:[] for name in duplicate_names}
    for jar in hadoop['classpath']:
        with zipfile.ZipFile(jar) as archive:
            entries = archive.infolist()
            check(len(entries) <= 65536 and len({entry.filename for entry in entries}) == len(entries),
                  'hadoop-class-origin')
            for entry in entries:
                if entry.filename in resources:
                    name = resources[entry.filename]
                    check(not entry.is_dir() and entry.file_size <= 1048576
                          and not stat.S_ISLNK(entry.external_attr >> 16), 'hadoop-class-origin')
                    data = archive.read(entry)
                    candidates[name].append({'resource':entry.filename,'jar':jar,'sourceURI':'file:'+jar,
                        'jarSha256':observed_jars[jar],'classEntrySha256':digest(data)})
                    if name in duplicate_names:
                        check(len(candidate_bytes[name]) < 2, 'hadoop-class-origin')
                        candidate_bytes[name].append(data)
                    else:
                        check(len(candidates[name]) == 1, 'hadoop-class-origin')
    resolved = {}
    for name in names:
        actual_candidates = candidates[name]
        if name in duplicate_names:
            check(len(actual_candidates) == 2
                  and tuple(item['jar'] for item in actual_candidates) == duplicate_jars
                  and len(candidate_bytes[name]) == 2 and candidate_bytes[name][0] == candidate_bytes[name][1]
                  and actual_candidates[0]['classEntrySha256'] == actual_candidates[1]['classEntrySha256'],
                  'hadoop-class-origin')
        else:
            check(len(actual_candidates) == 1, 'hadoop-class-origin')
        # First explicit classpath candidate is selected before observing the actual trace.
        fact = dict(actual_candidates[0])
        rows = [line.split(' source:',1)[1].strip() for line in trace.splitlines()
                if name+' source:' in line and line.split(' source:',1)[0].endswith(name)]
        check(rows == [fact['sourceURI']], 'hadoop-class-origin')
        fact['candidates'] = actual_candidates
        fact['identicalDuplicateExceptionApplied'] = name in duplicate_names
        if name in duplicate_names:
            fact['candidateClassBytesEqual'] = candidate_bytes[name][0] == candidate_bytes[name][1]
            fact['samePinnedJarSha256'] = duplicate_jar_sha256
        resolved[name] = fact
    return resolved


def public_result(path):
    info = path.lstat()
    check(stat.S_ISREG(info.st_mode) and not path.is_symlink() and info.st_size <= 8192,
          'public-output-shape')
    data = path.read_bytes()
    check(len(data) == info.st_size and len(data) <= 8192, 'public-output-shape')
    value = json_value(data)
    strings = ('schema','stage','failureType','serverStage','serverFailureType','clientStage','clientFailureType')
    check(isinstance(value, dict) and set(value) == set(BOOLEAN_FIELDS+INTEGER_FIELDS+strings)
          and len(value) == 48 and value['schema'] == 'prisena-receiver-normal-v1', 'public-output-shape')
    check(all(type(value[n]) is bool for n in BOOLEAN_FIELDS)
          and all(type(value[n]) is int and -(2**31) <= value[n] < 2**31 for n in INTEGER_FIELDS)
          and value['stage'] in MAIN_STAGES and value['serverStage'] in SERVER_STAGES
          and value['clientStage'] in CLIENT_STAGES, 'public-field-domain')
    for name in ['failureType','serverFailureType','clientFailureType']:
        check(isinstance(value[name],str) and (value[name] == '' or
              re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_.$]{0,127}',value[name]) is not None), 'public-field-domain')
    ceilings = {'readRequests':2,'readAcknowledgements':2,'controlSent':3,'controlReceived':3,
        'controlBodyBytes':262144,'clientProcessingCalls':2,'clientApplicationWraps':6,
        'clientApplicationUnwraps':32,'firstResponseRecords':16,'secondResponseRecords':16,
        'maxResponseTokenBytes':512}
    check(all(0 <= value[n] <= ceiling for n,ceiling in ceilings.items())
          and -1 <= value['clientSendPlaintextLimit'] <= 65536
          and (value['serverReceiveMax'],value['clientReceiveMax'],value['firstResponseBytes'],value['secondResponseBytes'])
              == (65536,512,1025,33), 'public-field-domain')
    if value['passed']:
        check(all(value[n] for n in BOOLEAN_FIELDS if n not in ('forcedWakeup','finalClientOutputWasNull'))
              and value['forcedWakeup'] is False and value['readRequests'] == value['readAcknowledgements'] == 2
              and value['controlSent'] == value['controlReceived'] == 3
              and value['clientProcessingCalls'] == 2 and value['clientApplicationWraps'] == 6
              and value['firstResponseRecords'] >= 3 and value['secondResponseRecords'] == 2
              and value['clientApplicationUnwraps'] == value['firstResponseRecords']+value['secondResponseRecords']
              and value['maxResponseTokenBytes'] > 0 and value['clientSendPlaintextLimit'] > 0
              and value['stage'] == 'normal-receiver-observed'
              and value['serverStage'] == 'receiver-normal-complete' and value['clientStage'] == 'client-normal-complete'
              and all(value[n] == '' for n in ['failureType','serverFailureType','clientFailureType']),
              'public-cross-field-mismatch')
    return value


def failure_details(error, green, helper):
    if isinstance(error, FixtureFailure): code = error.code
    elif green is not None and isinstance(error, green.GreenFailure): code = 'module-definition/'+error.code
    elif helper is not None and isinstance(error, helper.FixtureFailure): code = 'normal-definition/'+error.code
    else: code = 'noncheck-exception'
    return {'type':type(error).__name__,'code':code}


def green_definitions(cohort):
    path = INPUT/cohort['helperDefinitions']['greenInput']
    check(digest(regular_bytes(path)) == BORROWED_SHA256['reused/gss-green-helper.py'],
          'helper-definition-mismatch')
    spec = importlib.util.spec_from_file_location('_prisena_receiver_green_definitions', path)
    check(spec is not None and spec.loader is not None, 'helper-import-unavailable')
    module = importlib.util.module_from_spec(spec)
    # Exact audited definitions only: neither imported module has __name__ == '__main__'.
    spec.loader.exec_module(module)
    return module


def main():
    os.umask(0o077)
    record = {'schema': 'prisena-receiver-normal-fixture-v1', 'phase': 'receiver-normal',
              'passed': False, 'stage': 'independent-input-binding', 'children': [],
              'receiverNormalObserved': False, 'allOwnedChildrenWaited': False,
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
        bindings = {'independent': independent, 'moduleBuild': green.inputs(cohort),
                    'receiverBuild': receiver_inputs(cohort)}
        helper = green.normal_helper(cohort)
        before = {'runtime': helper.runtime_facts(cohort), 'hadoop': hadoop_facts(cohort)}
        record['inputBefore'] = bindings
        record['runtimeBefore'] = before
        children = helper.Children(record['children'])
        check(not STATE.exists() and not STATE.is_symlink() and not CODE.exists() and not CODE.is_symlink(),
              'fresh-private-state-required')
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
            '--patch-module', 'jdk.security.jgss='+enum_jar, '-classpath', classpath(cohort), '-d', str(CODE),
            '/input/ReceiverNormal.java'], {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(STATE/'home')})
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
                 '-Dsun.security.krb5.disableReferrals=true', '-classpath', classpath(cohort), 'ReceiverNormal']
        record['stage'] = 'normal-receiver-java'
        java = children.start('receiver-java', args, {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': str(STATE/'home')})
        code = children.wait(java, 45)
        check(java['stderr'].stat().st_size == 0, 'public-output-shape')
        value = public_result(java['stdout'])
        record['publicConsumer'] = value
        check(code == 0 and value['passed'] is True, 'normal-receiver-not-observed')
        record['actualClassModuleOrigins'] = {'jdk': green.origins(cohort),
            'receiver': receiver_origins(cohort),
            'hadoop': hadoop_class_origins(cohort, before['hadoop']['jarsSha256'])}
        record['consumerClassesAfter'] = helper.class_facts(cohort)
        check(record['consumerClassesBefore'] == record['consumerClassesAfter'], 'consumer-artifacts-changed')
        record['receiverNormalObserved'] = True
        record['passed'] = True
        record['stage'] = 'receiver-normal-observed'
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
                record['runtimeAfter'] = {'runtime': helper.runtime_facts(cohort), 'hadoop': hadoop_facts(cohort)}
                check(before == record['runtimeAfter'], 'runtime-inputs-changed')
        except BaseException as error:
            post_failures.append(failure_details(error, green, helper))
        try:
            if bindings is not None:
                after_cohort, after_independent = independent_inputs()
                record['inputAfter'] = {'independent': after_independent, 'moduleBuild': green.inputs(after_cohort),
                                        'receiverBuild': receiver_inputs(after_cohort)}
                check(cohort == after_cohort and bindings == record['inputAfter'], 'source-inputs-changed')
        except BaseException as error:
            post_failures.append(failure_details(error, green, helper))
        try:
            if record['allOwnedChildrenWaited']:
                if state_owned and STATE.exists():
                    shutil.rmtree(STATE)
                if code_owned and CODE.exists():
                    shutil.rmtree(CODE)
                record['credentialStateRemoved'] = (not STATE.exists() and not STATE.is_symlink()
                    and not CODE.exists() and not CODE.is_symlink())
            check(record['credentialStateRemoved'], 'private-state-removal-failed')
        except BaseException as error:
            post_failures.append(failure_details(error, green, helper))
        if post_failures:
            record['postCheckFailures'] = post_failures
            record['passed'] = False
        data = (json.dumps(record, indent=2)+'\n').encode()
        check(len(data) <= 524288, 'fixture-receipt-bound')
        (OUTPUT/'fixture-result.json').write_bytes(data)
    print(json.dumps({'passed': record['passed'], 'receiverNormalObserved': record['receiverNormalObserved']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
