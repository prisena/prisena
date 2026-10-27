#!/usr/bin/env python3
"""Own one frozen actual-receiver normal fixture; credentials and tokens stay in tmpfs."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import selectors
import stat
import subprocess
import sys
import time
import uuid
import zipfile

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
FIXTURE_INPUTS = {'run_fixture.py', 'fixture.py', 'ReceiverNormal.java', 'cohort.json', 'SOURCE.md'}
INPUT_LIMIT = 4194304
INPUT_FILE_LIMIT = 1048576
OUTPUT_LIMIT = 1048576
LABEL = 'org.prisena.datanode.receiver.normal.owner'


def check(condition, code):
    if not condition:
        raise RuntimeError(code)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def direct(path):
    check(path.is_absolute() and path.resolve(strict=True) == path, 'direct absolute input required')
    return path


def file_bytes(path, ceiling=262144, mode=0o644):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input parent symlink refused')
    before = path.lstat()
    check(stat.S_ISREG(before.st_mode) and stat.S_IMODE(before.st_mode) == mode,
          'regular input with exact selected mode required')
    check(before.st_size <= ceiling, 'input file byte ceiling')
    with path.open('rb') as stream:
        data = stream.read(ceiling+1)
    after = path.lstat()
    identity = lambda item: (item.st_dev, item.st_ino, item.st_mode, item.st_size,
                             item.st_mtime_ns, item.st_ctime_ns)
    check(identity(before) == identity(after) and len(data) == before.st_size, 'input changed while reading')
    return data, {'sha256': digest(data), 'bytes': len(data), 'mode': oct(mode),
                  'device': before.st_dev, 'inode': before.st_ino, 'mtimeNs': before.st_mtime_ns}


def binary_sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(65536), b''):
            value.update(block)
    return value.hexdigest()


def safe_relative(name):
    path = Path(name)
    check(not path.is_absolute() and path.as_posix() == name and name not in ('', '.')
          and all(v not in ('..', '.') for v in path.parts), 'relative allowlist path refused')
    return path


def is_sha(value):
    return isinstance(value, str) and len(value) == 64 and all(char in '0123456789abcdef' for char in value)


def jar_entries(path, expected, maximum_entries=256, expanded_ceiling=8388608):
    check(isinstance(expected, dict) and expected and len(expected) <= maximum_entries
          and all(is_sha(value) for value in expected.values()), 'exact JAR entry binding required')
    with zipfile.ZipFile(path) as archive:
        infos = archive.infolist()
        check(len(infos) <= maximum_entries and len({item.filename for item in infos}) == len(infos),
              'bounded unique JAR entries required')
        entries = {}
        total = 0
        for item in infos:
            safe_relative(item.filename.rstrip('/'))
            if item.is_dir():
                check(any(name.startswith(item.filename) for name in expected), 'unexpected JAR directory')
                continue
            check(item.file_size <= 1048576 and not stat.S_ISLNK(item.external_attr >> 16), 'JAR entry refused')
            total += item.file_size
            check(total <= expanded_ceiling, 'JAR expansion ceiling exceeded')
            entries[item.filename] = digest(archive.read(item))
        check(entries == expected, 'exact source-bound JAR entries differ')
    return entries


def collect(root, build_output, receiver_output, cohort):
    build = cohort['moduleBuild']
    receiver = cohort['receiverBuild']
    # Pending packet authoring can never reach image inspection or any fixture child.
    check(cohort['schema'] == 'prisena-receiver-normal-inputs-v1' and cohort['phase'] == 'receiver-normal'
          and build.get('status') == 'bound' and receiver.get('status') == 'bound',
          'normal fixture requires actual bound module and receiver builds')
    receiver_receipts = {'cohort.json', 'parent-audit.json', 'controller.json', 'result.json',
                         'artifact-before.json', 'artifact-after.json'}
    check(set(receiver['receipts']) == receiver_receipts
          and receiver['sourceFreeze']['path'] == 'receiver/source-freeze.json'
          and is_sha(receiver['sourceFreeze']['sha256'])
          and isinstance(receiver['sourceSha256'], dict) and receiver['sourceSha256']
          and all(is_sha(value) for value in receiver['sourceSha256'].values())
          and receiver['artifact']['path'] == 'receiver/receiver.jar'
          and is_sha(receiver['artifact']['sha256'])
          and type(receiver['artifact']['bytes']) is int and 0 < receiver['artifact']['bytes'] <= INPUT_FILE_LIMIT
          and isinstance(receiver['artifact']['entries'], dict) and receiver['artifact']['entries'],
          'actual receiver source/receipt/JAR bindings are pending or malformed')
    for name, item in receiver['receipts'].items():
        check(item['path'] == 'receiver/'+name and is_sha(item['sha256']),
              'actual receiver receipt binding is pending or malformed')
    paths = {name: root/name for name in FIXTURE_INPUTS}
    repository = root.parents[3]
    core = repository/'spikes/hdfs-jdk-metadata'
    check(len(cohort['borrowedInputs']) == 9, 'exact nine borrowed inputs required')
    for name, item in cohort['borrowedInputs'].items():
        safe_relative(name)
        source_name = item['repositoryRelativeToMetadataRoot']
        safe_relative(source_name)
        check(source_name.split('/')[0] in ('positive', 'green') and name not in paths,
              'explicit bounded ordinary source path required')
        path = core/source_name
        _, fact = file_bytes(path, ceiling=INPUT_FILE_LIMIT)
        check((fact['sha256'], fact['bytes'], fact['mode']) ==
              (item['sha256'], item['bytes'], item['mode']), 'exact borrowed source or evidence differs')
        paths[name] = path
    check(len(build['coreSource14']) == 14, 'exact14 module source bindings required')
    core_facts = {}
    for name, expected in build['coreSource14'].items():
        safe_relative(name)
        _, fact = file_bytes(core/name, ceiling=INPUT_FILE_LIMIT)
        check(fact['sha256'] == expected, 'current module source14 differs')
        core_facts[name] = fact
    source_fact = build['sourceChanges']
    check(source_fact['path'] == 'modules/source-changes.json', 'exact module source path required')
    paths[source_fact['path']] = core/'source-changes.json'
    check(build['parentReceipt']['path'] == 'modules/parent-audit.json', 'exact module audit path required')
    paths[build['parentReceipt']['path']] = build_output/'parent-audit.json'
    compiler_receipts = {'controller.json', 'result.json', 'artifact-before.json', 'artifact-after.json'}
    check(set(build['receipts']) == compiler_receipts, 'exact four module compiler receipts required')
    for name, item in build['receipts'].items():
        check(item['path'] == 'modules/'+name, 'exact module compiler receipt path required')
        paths[item['path']] = build_output/name
    check(set(build['moduleJars']) == {'java.security.jgss', 'jdk.security.jgss'}, 'two exact module JARs required')
    for module, item in build['moduleJars'].items():
        check(item['path'] == 'modules/'+module+'-prototype.jar', 'exact module JAR path required')
        paths[item['path']] = build_output/(module+'-prototype.jar')
    hadoop_fact = cohort['hadoopCohort']
    check(hadoop_fact['path'] == 'hadoop-cohort.json'
          and hadoop_fact['repositoryRelativeToRoot'] == 'spikes/hdfs-dn-coexistence/framing/cohort.json',
          'exact framing classpath cohort path required')
    paths['hadoop-cohort.json'] = repository/hadoop_fact['repositoryRelativeToRoot']
    paths['receiver/source-freeze.json'] = receiver_output/'source-freeze.json'
    for name, item in receiver['receipts'].items():
        check(item['path'] not in paths, 'receiver receipt input path collision')
        paths[item['path']] = receiver_output/name
    paths['receiver/receiver.jar'] = receiver_output/'receiver.jar'
    check(set(paths) == set(cohort['inputFiles']) and len(paths) == len(cohort['inputFiles']) == 31,
          'exact31 input snapshot paths required')
    contents, facts = {}, {}
    for name, path in sorted(paths.items()):
        contents[name], facts[name] = file_bytes(path, ceiling=INPUT_FILE_LIMIT)
    check(sum(item['bytes'] for item in facts.values()) <= INPUT_LIMIT-65536, 'snapshot byte budget exceeded')
    check(facts['SOURCE.md']['sha256'] == cohort['sourceSpecSha256']
          and facts['ReceiverNormal.java']['sha256'] == cohort['publicConsumerSha256'],
          'exact normal public source or contract differs')
    check((facts['hadoop-cohort.json']['sha256'], facts['hadoop-cohort.json']['bytes'], facts['hadoop-cohort.json']['mode'])
          == (hadoop_fact['sha256'], hadoop_fact['bytes'], hadoop_fact['mode']),
          'exact Hadoop classpath cohort differs')
    hadoop = json.loads(contents['hadoop-cohort.json'])
    check(hadoop['image'] == IMAGE and len(hadoop['classpath']) == len(set(hadoop['classpath'])) == 328
          and set(hadoop['classpath']) == set(hadoop['jarsSha256']), 'exact328 JAR-only Hadoop cohort required')
    check(facts[source_fact['path']]['sha256'] == source_fact['sha256']
          and facts[build['parentReceipt']['path']]['sha256'] == build['parentReceipt']['sha256'],
          'exact module source or parent audit differs')
    for item in build['receipts'].values():
        check(facts[item['path']]['sha256'] == item['sha256'], 'exact module compiler receipt differs')
    additional_bytes = contents['additional-source.json']
    check(digest(additional_bytes) == cohort['additionalSourceInventorySha256'], 'additional public source inventory differs')
    additional = json.loads(additional_bytes)
    check(len(additional['files']) == 1 and additional['files'][0]['path'] == 'upstream/org/ietf/jgss/MessageProp.java',
          'exact extra public source required')
    for item in additional['files']:
        data = contents[item['path']]
        check(len(data) == item['bytes'] and digest(data) == item['sha256']
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'extra public source bytes/blob differ')
    changes = json.loads(contents[source_fact['path']])
    context = next(item for item in changes['files'] if item['modulePath'].startswith('java.security.jgss/'))
    check(changes['metadataCaseImplemented'] is True and changes['selectorImplemented'] is True
          and changes['originCommit'] == '20a272cada273ceeec432dc027ddb62a93304143'
          and changes['selectedPrototypeSelector'] == cohort['metadataSelector']
          and context['modifiedSha256'] == build['contextSourceSha256'], 'exact module provider source case differs')
    parent = json.loads(contents[build['parentReceipt']['path']])
    compiler = json.loads(contents[build['receipts']['controller.json']['path']])
    result = json.loads(contents[build['receipts']['result.json']['path']])
    check(parent['passed'] is True and parent['phase'] == 'metadata-build'
          and parent['source14'] == build['coreSource14']
          and parent['frozenInputsSha256'] == build['sourceFreezeSha256']
          and parent['receiptsSha256'] == {name: item['sha256'] for name, item in build['receipts'].items()}
          and parent['metadataCaseCompiledButNotExecuted'] is True
          and parent['successfulMetadataRuntimeBranchExecuted'] is False
          and parent['ownedDockerWaitRemoveExplicitAbsence'] is True, 'actual compile-only module parent binding differs')
    check(compiler['sourceBefore'] == compiler['sourceAfter']
          and {name: item['sha256'] for name, item in compiler['sourceBefore'].items()} == build['coreSource14']
          and compiler['sourceBeforeAfterEqual'] is True and compiler['ownedCleanupSucceeded'] is True
          and compiler['ownedContainerAbsent'] is True and compiler['privateDockerConfigRemoved'] is True,
          'actual module compiler source/retirement binding differs')
    check(result['passed'] is True and result['phase'] == 'metadata-build'
          and result['metadataCaseCompiledButNotExecuted'] is True
          and result['successfulMetadataRuntimeBranchExecuted'] is False
          and result['authenticationExecuted'] is False and result['credentialApiExecuted'] is False
          and result['artifactBeforeAfterEqual'] is True, 'actual compile-only module result differs')
    jars = {}
    for module, expected in build['moduleJars'].items():
        name = expected['path']
        check(facts[name]['sha256'] == expected['sha256'], 'exact module JAR differs')
        entries = jar_entries(paths[name], expected['entries'], maximum_entries=48, expanded_ceiling=524288)
        jars[module] = {'sha256': expected['sha256'], 'entries': entries}
    check(jars == parent['jars'] == result['productionJars'], 'module source-to-actual-JAR binding differs')
    check(facts['receiver/source-freeze.json']['sha256'] == receiver['sourceFreeze']['sha256'],
          'actual receiver source freeze differs')
    for item in receiver['receipts'].values():
        check(facts[item['path']]['sha256'] == item['sha256'], 'actual receiver receipt differs')
    freeze = json.loads(contents['receiver/source-freeze.json'])
    frozen_files = freeze['files']
    check(freeze['schema'] == 'prisena-hdfs-datanode-compile-source-freeze-v1' and freeze['image'] == IMAGE
          and isinstance(frozen_files, dict) and 0 < len(frozen_files) <= 512
          and freeze['inputCount'] == len(frozen_files), 'actual receiver source freeze schema differs')
    for name, item in frozen_files.items():
        safe_relative(name)
        check(isinstance(item, dict) and is_sha(item['sha256']) and item['mode'] == '0o644'
              and type(item['bytes']) is int and 0 <= item['bytes'] <= 67108864,
              'actual receiver frozen source fact differs')
    check(freeze['inputBytes'] == sum(item['bytes'] for item in frozen_files.values())
          and {name: item['sha256'] for name, item in frozen_files.items()} == receiver['sourceSha256'],
          'actual receiver frozen source hash map differs')
    rx_cohort = json.loads(contents['receiver/cohort.json'])
    check(rx_cohort['image'] == IMAGE and rx_cohort['classpath'] == hadoop['classpath']
          and rx_cohort['jarsSha256'] == hadoop['jarsSha256'], 'receiver compiler Hadoop cohort differs')
    check(set(rx_cohort['moduleJars']) == set(jars), 'receiver compiler module pair differs')
    for module, expected in jars.items():
        actual = rx_cohort['moduleJars'][module]
        check(actual['sha256'] == expected['sha256'] and actual['entries'] == expected['entries'],
              'receiver compiler module-JAR binding differs')
    rx_parent = json.loads(contents['receiver/parent-audit.json'])
    rx_compiler = json.loads(contents['receiver/controller.json'])
    rx_result = json.loads(contents['receiver/result.json'])
    check(rx_parent['passed'] is True and rx_parent['sourceFreezeSha256'] == receiver['sourceFreeze']['sha256']
          and rx_parent['cohortSha256'] == receiver['receipts']['cohort.json']['sha256']
          and rx_parent['sourceFiles'] == receiver['sourceSha256']
          and rx_parent['receiptsSha256'] == {name: receiver['receipts'][name]['sha256'] for name in compiler_receipts},
          'actual receiver parent source/receipt binding differs')
    for name in ('sourceToolsJarsModulesBeforeAfterEqual', 'allOwnedCompilerToolsWaited',
                 'allOwnedCliChildrenWaited', 'ownedDockerWaitRemoveExplicitAbsence',
                 'sourceBeforeAfterEqual', 'snapshotBeforeAfterEqual', 'privateDockerConfigRemoved', 'normalContainerExit'):
        check(rx_parent[name] is True, 'actual receiver parent retirement/identity gate differs')
    check(rx_compiler['sourceBefore'] == rx_compiler['sourceAfter']
          and {name: item['sha256'] for name, item in rx_compiler['sourceBefore'].items()} == receiver['sourceSha256']
          and rx_compiler['sourceBeforeAfterEqual'] is True and rx_compiler['ownedCleanupSucceeded'] is True
          and rx_compiler['ownedContainerAbsent'] is True and rx_compiler['privateDockerConfigRemoved'] is True,
          'actual receiver compiler source/retirement binding differs')
    check(rx_result['passed'] is True and rx_result['sourceToolsJarsModulesBeforeAfterEqual'] is True
          and rx_result['allOwnedCompilerToolsWaited'] is True,
          'actual receiver source/compiler result differs')
    for name in ('classInitializationProbeExecuted', 'hadoopBootstrapExecuted', 'authenticationExecuted',
                 'servicesStarted', 'credentialOperationExecuted', 'dataNetworkTrafficExecuted'):
        check(rx_result[name] is False, 'receiver compile-only scope differs')
    check(json.loads(contents['receiver/artifact-before.json']) == json.loads(contents['receiver/artifact-after.json']),
          'actual receiver artifact inventories differ')
    artifact = receiver['artifact']
    check(facts['receiver/receiver.jar']['sha256'] == artifact['sha256']
          and facts['receiver/receiver.jar']['bytes'] == artifact['bytes'], 'exact receiver JAR differs')
    entries = jar_entries(paths['receiver/receiver.jar'], artifact['entries'])
    check(not any(name.startswith('org/apache/hadoop/hdfs/protocol/datatransfer/sasl/') for name in entries),
          'stock SASL replacement class refused')
    actual_jar = {'sha256': artifact['sha256'], 'bytes': artifact['bytes'], 'entries': entries}
    check(actual_jar == rx_parent['receiverJar'] == rx_result['receiverJar'],
          'actual receiver source-to-JAR binding differs')
    return contents, facts, core_facts

def bounded_command(arguments, environment, seconds, ceiling=1048576):
    selector = selectors.DefaultSelector()
    process = None
    captured = {'stdout': bytearray(), 'stderr': bytearray()}
    end = time.monotonic()+seconds
    try:
        process = subprocess.Popen(arguments, env=environment, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        selector.register(process.stdout, selectors.EVENT_READ, 'stdout')
        selector.register(process.stderr, selectors.EVENT_READ, 'stderr')
        while selector.get_map():
            check(time.monotonic() < end, 'owned Docker CLI deadline exceeded')
            for key, _ in selector.select(min(0.1, max(0, end-time.monotonic()))):
                data = os.read(key.fileobj.fileno(), 16384)
                if data:
                    captured[key.data].extend(data)
                    check(sum(map(len, captured.values())) <= ceiling, 'Docker CLI output ceiling exceeded')
                else:
                    selector.unregister(key.fileobj)
        code = process.wait(timeout=max(0.01, end-time.monotonic()))
        return {'exitCode': code, **{k:bytes(v).decode('utf-8', errors='strict') for k,v in captured.items()}}
    finally:
        try:
            if process is not None:
                try:
                    if process.poll() is None:
                        process.kill()
                finally:
                    process.wait(timeout=5)
        finally:
            selector.close()
            if process is not None:
                process.stdout.close()
                process.stderr.close()


def absent(result, name):
    return result['exitCode'] == 1 and result['stdout'].strip() in ('', '[]') and result['stderr'].strip() in {
        'Error response from daemon: No such container: '+name,
        'Error: No such container: '+name, 'Error: No such object: '+name}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--docker-cli', required=True, type=Path)
    parser.add_argument('--docker-socket', required=True, type=Path)
    parser.add_argument('--module-build-output', required=True, type=Path)
    parser.add_argument('--receiver-build-output', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(), 'explicit absolute Docker paths required')
    docker, socket = args.docker_cli.resolve(strict=True), args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker, os.X_OK) and socket.is_socket(), 'Docker executable/local Unix socket required')
    check(len(str(socket).encode()) <= 103 and not any(ord(v)<32 or ord(v)==127 or v in '%?#' for v in str(socket)),
          'bounded local socket path required')
    build_output = direct(args.module_build_output)
    check(build_output.is_dir(), 'existing explicit module-build output required')
    receiver_output = direct(args.receiver_build_output)
    check(receiver_output.is_dir(), 'existing explicit receiver-build output required')
    out = args.output
    check(out.is_absolute() and not out.exists() and not out.is_symlink() and out.parent.is_dir()
          and out.parent.resolve() == out.parent and not any(v in str(out) for v in ',\n\r'), 'fresh direct output path required')
    snapshot = out.with_name(out.name+'-input')
    config = out.with_name(out.name+'-docker-config')
    check(all(not p.exists() and not p.is_symlink() for p in (snapshot, config)), 'fresh independent private sibling paths required')
    root = Path(__file__).resolve().parent
    cohort_bytes, _ = file_bytes(root/'cohort.json')
    cohort = json.loads(cohort_bytes)
    check(cohort['image'] == IMAGE, 'exact cached image required')
    contents, before, core_before = collect(root, build_output, receiver_output, cohort)
    out.mkdir(mode=0o700)
    name = 'prisena-receiver-normal-'+uuid.uuid4().hex[:12]
    host = 'unix://'+str(socket)
    cli = [str(docker), '--config', str(config), '--host', host]
    environment = {'PATH':'/usr/bin:/bin', 'LANG':'C', 'HOME':str(out)}
    record = {'scope':'normal actual receiver transport/parser/reuse only; no HDFS storage/token/listener or runtime adoption',
              'startedAtUtc':datetime.datetime.now(datetime.timezone.utc).isoformat(),
              'containerName':name, 'ownershipLabel':LABEL, 'dockerHost':host, 'dockerCli':str(docker),
              'dockerCliSha256':binary_sha(docker), 'explicitDockerSocket':str(socket),
              'hostPython':str(Path(sys.executable).resolve()), 'hostPythonSha256':binary_sha(Path(sys.executable).resolve()),
              'moduleBuildOutput':str(build_output), 'receiverBuildOutput':str(receiver_output),
              'sourceBefore':before, 'coreBefore':core_before,
              'inputSnapshot':str(snapshot), 'containerCommandDispatched':False,
              'cleanup':[], 'ownedCleanupSucceeded':False, 'ownedContainerAbsent':False,
              'sourceBeforeAfterEqual':False, 'snapshotBeforeAfterEqual':False, 'privateDockerConfigRemoved':False,
              'expectedReceiverNormalObserved':False, 'stage':'snapshot'}
    attempted = False
    config_identity = None
    manifest = {n:{k:v[k] for k in ('sha256','bytes','mode')} for n,v in before.items()}
    manifest_bytes = (json.dumps(manifest, indent=2)+'\n').encode()
    check(len(manifest_bytes) <= 65536, 'snapshot manifest ceiling exceeded')

    def run(parts, seconds=20, ceiling=1048576):
        return bounded_command(cli+parts, environment, seconds, ceiling)

    def snapshot_equal():
        check(not any(p.is_symlink() for p in snapshot.rglob('*')), 'snapshot symlink refused')
        actual = {str(p.relative_to(snapshot)) for p in snapshot.rglob('*') if p.is_file()}
        if actual != set(manifest)|{'input-manifest.json'}:
            return False
        return all(file_bytes(snapshot/n, ceiling=INPUT_FILE_LIMIT)[0] == data for n,data in contents.items()) and file_bytes(snapshot/'input-manifest.json', ceiling=65536)[0] == manifest_bytes

    try:
        snapshot.mkdir(mode=0o700)
        config.mkdir(mode=0o700)
        config_identity = config.stat()
        settings = config/'config.json'
        settings.write_bytes(b'{}\n')
        settings.chmod(0o600)
        for relative, data in contents.items():
            target = snapshot/relative
            target.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            with target.open('xb') as stream:
                stream.write(data)
            target.chmod(0o644)
        (snapshot/'input-manifest.json').write_bytes(manifest_bytes)
        (snapshot/'input-manifest.json').chmod(0o644)
        check(snapshot_equal(), 'snapshot identity differs before dispatch')
        record['snapshotManifestSha256'] = digest(manifest_bytes)
        record['stage'] = 'image-inspect'
        inspected = run(['image','inspect',IMAGE])
        check(inspected['exitCode'] == 0, 'exact cached image unavailable; no pull')
        image = json.loads(inspected['stdout'])[0]
        check((image['Id'],image['Os'],image['Architecture']) == (IMAGE,'linux','arm64'), 'exact image/platform differs')
        record['image'] = {k:image.get(k) for k in ('Id','Os','Architecture','RepoDigests')}
        command = ['run','--name',name,'--pull','never','--label',LABEL+'='+name,
                   '--network','none','--read-only','--cap-drop','ALL','--security-opt','no-new-privileges',
                   '--tmpfs','/state:rw,nosuid,nodev,noexec,size=32m',
                   '--tmpfs','/tmp:rw,nosuid,nodev,size=64m','--memory','768m','--cpus','2','--pids-limit','96',
                   '--log-driver','json-file','--log-opt','max-size=64k','--log-opt','max-file=1',
                   '--mount','type=bind,source='+str(snapshot)+',target=/input,readonly',
                   '--mount','type=bind,source='+str(out)+',target=/owned-output',
                   '--entrypoint','/usr/bin/timeout',IMAGE,'--kill-after=5','180',
                   '/usr/bin/env','-i','PATH=/usr/bin:/bin','LANG=C','HOME=/tmp/fixture-home',
                   'PYTHONDONTWRITEBYTECODE=1','/usr/bin/python3','-I','-B','/input/fixture.py']
        _, current, core_current = collect(root, build_output, receiver_output, cohort)
        check(current == before and core_current == core_before and snapshot_equal(), 'inputs changed before dispatch')
        record['commandArguments'] = command
        attempted = True
        record['containerCommandDispatched'] = True
        record['stage'] = 'healthy-fixture'
        result = run(command, seconds=200, ceiling=16384)
        record['containerResult'] = result
        check(not any(p.is_symlink() for p in out.rglob('*')), 'output symlink refused')
        actual = {str(p.relative_to(out)) for p in out.rglob('*') if p.is_file()}
        check(actual == {'fixture-result.json'}, 'exact sanitized output file required')
        result_bytes, result_fact = file_bytes(out/'fixture-result.json', 524288, mode=0o600)
        fixture = json.loads(result_bytes)
        record['fixtureReceipt'] = result_fact
        record['fixturePassed'] = fixture.get('passed') is True
        public = fixture.get('publicConsumer', {})
        required = ('receiverNegotiated', 'clientNegotiated', 'terminalSuccessObserved',
            'emptyCompletionObserved', 'adaptersReused', 'cleanEof', 'serverWorkerStarted',
            'clientWorkerStarted', 'serverWorkerJoined', 'clientWorkerJoined', 'cleanupReturned',
            'serverPeerCloseReturned', 'clientPeerCloseReturned', 'listenerCloseReturned',
            'serverContextCloseReturned', 'clientContextCloseReturned',
            'serverCredentialCloseReturned', 'clientCredentialCloseReturned')
        record['expectedReceiverNormalObserved'] = bool(result['exitCode'] == 0
            and fixture.get('schema') == 'prisena-receiver-normal-fixture-v1'
            and fixture.get('phase') == 'receiver-normal' and fixture.get('passed') is True
            and fixture.get('receiverNormalObserved') is True
            and fixture.get('allOwnedChildrenWaited') is True
            and fixture.get('allOwnedChildrenExitedZero') is True
            and fixture.get('forcedChildTerminationObserved') is False
            and fixture.get('credentialStateRemoved') is True
            and public.get('schema') == 'prisena-receiver-normal-v1' and public.get('passed') is True
            and all(public.get(name) is True for name in required)
            and public.get('forcedWakeup') is False
            and public.get('readRequests') == public.get('readAcknowledgements') == 2
            and public.get('clientApplicationWraps') == 6 and public.get('clientProcessingCalls') == 2
            and public.get('controlSent') == public.get('controlReceived') == 3
            and type(public.get('firstResponseRecords')) is int and 3 <= public['firstResponseRecords'] <= 16
            and public.get('secondResponseRecords') == 2
            and type(public.get('maxResponseTokenBytes')) is int and 0 < public['maxResponseTokenBytes'] <= 512
            and public.get('clientApplicationUnwraps') == public['firstResponseRecords'] + 2
            and all(public.get(name) == '' for name in ('failureType', 'serverFailureType', 'clientFailureType')))
        check(record['expectedReceiverNormalObserved'], 'normal actual receiver/worker/EOF result not observed')
        record['stage'] = 'receiver-normal-observed'
    except BaseException as error:
        record['failureType'] = type(error).__name__
        # Only controller's fixed checks reach failureCode; no native exception text.
        if type(error) is RuntimeError:
            record['failureCode'] = str(error)
    finally:
        if attempted:
            try:
                inspected = run(['container','inspect',name])
                check(inspected['exitCode'] == 0, 'positive owned-container inspection required')
                obj = json.loads(inspected['stdout'])[0]
                check(obj['Config'].get('Labels',{}).get(LABEL) == name and obj['Image'] == IMAGE,
                      'owned container label/image mismatch')
                record['cleanup'].append({'action':'ownedInspect','exitCode':0,'ownedLabel':name})
                record['finalContainerState'] = obj['State']
                state = obj['State']
                record['normalContainerExit'] = bool(not state['Running'] and not state['OOMKilled']
                    and not state['Dead'] and state['ExitCode'] == 0 and state['Error'] == '')
                okay = True
                if obj['State']['Running']:
                    stopped = run(['stop','--timeout','5',name])
                    record['cleanup'].append({'action':'stop',**stopped})
                    okay &= stopped['exitCode'] == 0
                waited = run(['wait',name])
                record['cleanup'].append({'action':'wait',**waited})
                okay &= waited['exitCode'] == 0 and waited['stdout'].strip().lstrip('-').isdigit()
                removed = run(['rm',name])
                record['cleanup'].append({'action':'remove',**removed})
                okay &= removed['exitCode'] == 0
                missing = run(['container','inspect',name])
                exact_absence = absent(missing,name)
                record['cleanup'].append({'action':'confirmAbsent','explicitNoSuchContainer':exact_absence,**missing})
                record['ownedContainerAbsent'] = removed['exitCode'] == 0 and exact_absence
                record['ownedCleanupSucceeded'] = bool(okay and record['ownedContainerAbsent'])
            except BaseException as error:
                record['cleanupFailureType'] = type(error).__name__
                if type(error) is RuntimeError:
                    record['cleanupFailureCode'] = str(error)
        try:
            if config_identity is not None:
                item = config.lstat()
                check(stat.S_ISDIR(item.st_mode) and stat.S_IMODE(item.st_mode) == 0o700 and item.st_uid == os.getuid()
                      and (item.st_dev,item.st_ino) == (config_identity.st_dev,config_identity.st_ino), 'owned Docker config identity changed')
                check({p.name for p in config.iterdir()} == {'config.json'}, 'owned Docker config children changed')
                settings = config/'config.json'
                check(not settings.is_symlink() and settings.is_file() and settings.read_bytes() == b'{}\n', 'owned Docker config file changed')
                settings.unlink()
                config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailureType'] = type(error).__name__
        try:
            _, after, core_after = collect(root, build_output, receiver_output, cohort)
            record['sourceAfter'] = after
            record['coreAfter'] = core_after
            record['sourceBeforeAfterEqual'] = after == before and core_after == core_before
            record['snapshotBeforeAfterEqual'] = snapshot_equal()
        except BaseException as error:
            record['postCheckFailureType'] = type(error).__name__
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        record['passed'] = bool(record['expectedReceiverNormalObserved'] and record.get('normalContainerExit') is True and record['ownedCleanupSucceeded']
            and record['sourceBeforeAfterEqual'] and record['snapshotBeforeAfterEqual'] and record['privateDockerConfigRemoved'])
        record_bytes = (json.dumps(record,indent=2)+'\n').encode()
        existing_bytes = sum(p.stat().st_size for p in out.rglob('*') if p.is_file())
        check(len(record_bytes) <= 524288 and existing_bytes+len(record_bytes) <= OUTPUT_LIMIT, 'complete owned receipt exceeds1MiB')
        (out/'controller.json').write_bytes(record_bytes)
    print(json.dumps({'output':str(out),'expectedReceiverNormalObserved':record['expectedReceiverNormalObserved'],
                      'sourceStable':record['sourceBeforeAfterEqual'],'cleanup':record['ownedCleanupSucceeded'],'passed':record['passed']}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
