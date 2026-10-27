#!/usr/bin/env python3
"""Own exactly one frozen normal-only local NN/DN fixture; never pull.

Required invocation: python3 -I -B spikes/hdfs-dn-coexistence/integration/dual-listener/normal/run_fixture.py
followed by the explicit Docker, producer and output arguments.
"""
import sys
if sys.flags.isolated != 1 or not sys.dont_write_bytecode:
    raise SystemExit('normal host requires python3 -I -B before importing standard-library helpers')

import argparse
import datetime
import hashlib
import types
import json
import os
from pathlib import Path
import selectors
import re
import stat
import subprocess
import time
import uuid

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
LABEL = 'org.prisena.normal.two-tcp.owner'
DRIVER_SHA256 = '69613bd499347b37d6140c10625ab41f420aa7e2b5d9668b888092108d4b805f'
SERVER_INPUTS = ('source-freeze.json','cohort.json','parent-audit.json','controller.json','result.json',
                 'artifact-before.json','artifact-after.json','receiver-only.jar','dual-listener.jar')
MODULE_INPUTS = ('source-changes.json','parent-audit.json','controller.json','result.json',
                 'artifact-before.json','artifact-after.json','java.security.jgss-prototype.jar','jdk.security.jgss-prototype.jar')


def check(value, code):
    if not value:
        raise RuntimeError(code)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_input(path, maximum=2097152):
    for parent in path.parents:
        check(not parent.is_symlink(), 'input parent symlink refused')
    item = path.lstat()
    check(stat.S_ISREG(item.st_mode) and not path.is_symlink() and item.st_size <= maximum,
          'bounded regular input required')
    with path.open('rb') as stream:
        data = stream.read(maximum+1)
    after = path.lstat()
    identity = lambda v:(v.st_dev,v.st_ino,v.st_mode,v.st_size,v.st_mtime_ns,v.st_ctime_ns)
    check(identity(item) == identity(after) and len(data) == item.st_size, 'input changed while read')
    return data, {'sha256':digest(data),'bytes':len(data),'mode':oct(stat.S_IMODE(item.st_mode))}


def binary_sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for part in iter(lambda:stream.read(65536),b''): value.update(part)
    return value.hexdigest()


def direct(path):
    check(path.is_absolute() and path.exists() and path.resolve() == path
          and not any(c in str(path) for c in ',\n\r'), 'explicit direct local path required')
    return path


def source_gate(root, cohort):
    # Source draft/pending artifacts refuse before Docker operations or dynamic imports.
    check(cohort.get('schema') == 'prisena-two-tcp-normal-cohort-v1'
          and cohort.get('status') == 'bound-for-independent-review'
          and cohort['serverBuild']['status'] == 'bound' and cohort['moduleBuild']['status'] == 'bound'
          and cohort['additionalTools']['keytool']['status'] == 'bound', 'pending normal cohort refused')
    check(cohort['image'] == IMAGE and (cohort['os'],cohort['architecture']) == ('linux','arm64'),
          'fixed normal image/platform required')
    driver_bytes, _ = read_input(root/'fixture.py')
    check(digest(driver_bytes) == DRIVER_SHA256, 'reviewed normal driver hash differs')


def collect(root, repository, module_output, server_output, cohort):
    source_gate(root,cohort)
    paths = {name:repository/value['repositoryPath'] for name,value in cohort['repositoryInputs'].items()}
    paths.update({name:root/name for name in ('fixture.py','run_fixture.py','cohort.json')})
    paths['oracle.parquet'] = repository/cohort['oracle']['repositoryPath']
    for name in MODULE_INPUTS:
        paths['modules/'+name] = (repository/'spikes/hdfs-jdk-metadata/source-changes.json'
                                 if name == 'source-changes.json' else module_output/name)
    paths.update({'server/'+name:server_output/name for name in SERVER_INPUTS})
    check(len(paths) <= 512, 'normal snapshot file count bound')
    contents, facts = {}, {}
    for name, path in paths.items():
        p = Path(name)
        check(name and not p.is_absolute() and p.as_posix() == name
              and all(v not in ('.','..') for v in p.parts), 'canonical snapshot name required')
        contents[name], facts[name] = read_input(path)
        check(facts[name]['mode'] in ('0o644','0o755'), 'preserved normal source mode required')
    check(sum(v['bytes'] for v in facts.values()) <= 8388608-131072, 'normal snapshot byte bound')
    for name, expected in cohort['repositoryInputs'].items():
        check(facts[name] == {k:expected[k] for k in ('sha256','bytes','mode')}, 'reviewed source differs')
    for prefix, expected in (('modules/',cohort['moduleBuild']['files']),('server/',cohort['serverBuild']['files'])):
        for name, item in expected.items():
            check(facts[prefix+name] == item, 'actual bound producer input differs')
    check(facts['oracle.parquet']['sha256'] == cohort['oracle']['sha256']
          and facts['oracle.parquet']['bytes'] == 346300, 'independent canonical oracle differs')
    # Only an exact source-checked definition module is loaded. Its main is never invoked.
    frozen_driver = contents['fixture.py']
    check(digest(frozen_driver) == DRIVER_SHA256, 'frozen normal driver bytes differ')
    module = types.ModuleType('_prisena_normal_admission_definitions')
    module.__file__ = str(root/'fixture.py')
    exec(compile(frozen_driver, module.__file__, 'exec', dont_inherit=True), module.__dict__)
    module.producer_checks(contents,cohort)
    return contents,facts


def command(arguments, environment, seconds, ceiling, records):
    record = {'arguments':arguments,'seconds':seconds,'started':False,'actualWaitReturned':False,
              'killSent':False,'timedOut':False}
    records.append(record)
    process = None
    selector = selectors.DefaultSelector()
    out = {'stdout':bytearray(),'stderr':bytearray()}
    deadline = time.monotonic()+seconds
    try:
        process = subprocess.Popen(arguments,env=environment,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        record.update(started=True,pid=process.pid)
        selector.register(process.stdout,selectors.EVENT_READ,'stdout')
        selector.register(process.stderr,selectors.EVENT_READ,'stderr')
        while selector.get_map():
            remaining = deadline-time.monotonic()
            check(remaining > 0,'actual Docker CLI deadline exceeded')
            for key,_ in selector.select(min(0.1,remaining)):
                data = os.read(key.fileobj.fileno(),16384)
                if data:
                    out[key.data].extend(data)
                    check(sum(map(len,out.values())) <= ceiling,'bounded Docker CLI output exceeded')
                else: selector.unregister(key.fileobj)
        record['exitCode'] = process.wait(timeout=max(0.01,deadline-time.monotonic()))
        record['actualWaitReturned'] = True
        return {'exitCode':record['exitCode'],**{k:bytes(v).decode('utf-8') for k,v in out.items()}}
    finally:
        try:
            if process is not None:
                try:
                    if process.poll() is None:
                        record['killSent'] = True
                        process.kill()
                finally:
                    record['exitCode'] = process.wait(timeout=5)
                    record['actualWaitReturned'] = True
                for name,value in out.items():
                    record[name+'Bytes'] = len(value)
                    record[name+'Sha256'] = digest(value)
        finally:
            selector.close()
            if process is not None:
                process.stdout.close();process.stderr.close()


def absent(result,name):
    return result['exitCode'] == 1 and result['stdout'].strip() in ('','[]') and result['stderr'].strip() in {
        'Error response from daemon: No such container: '+name,
        'Error: No such container: '+name,'Error: No such object: '+name}


def validate_service_diagnostics(fixture,cohort):
    policy = cohort['diagnosticPolicy']
    prefixes = tuple(policy['publicPackagePrefixes'])
    def public_class(value):
        return (isinstance(value,str) and len(value) <= 255 and value.startswith(prefixes)
            and re.fullmatch(r'(?:[A-Za-z_$][A-Za-z0-9_$]*\.)+[A-Za-z_$][A-Za-z0-9_$]*',value) is not None)
    timeout = fixture.get('nnStartupTimeoutObservation')
    if timeout is not None:
        fields = {'schema','processExited','portsObservationComplete','pidOwnedTcp19100','pidOwnedTcp19971',
            'markerCountsComplete','markerScanBytes','stdoutBytesAtObservation','knownMarkerCounts'}
        check(isinstance(timeout,dict) and set(timeout) == fields
              and timeout['schema'] == 'prisena-normal-nn-marker-timeout-v1','NN timeout diagnostic schema')
        flags = ('processExited','portsObservationComplete','pidOwnedTcp19100','pidOwnedTcp19971','markerCountsComplete')
        check(all(type(timeout[n]) is bool for n in flags)
              and type(timeout['markerScanBytes']) is int and 0 <= timeout['markerScanBytes'] <= 65536
              and type(timeout['stdoutBytesAtObservation']) is int and 0 <= timeout['stdoutBytesAtObservation'] <= 16777216,
              'NN timeout diagnostic domains')
        markers = timeout['knownMarkerCounts']
        check(isinstance(markers,dict) and set(markers) == {'PRISENA_NORMAL_NN_CREATE_RETURNED','PRISENA_NORMAL_NN_STOP_JOIN_RETURNED'}
              and all(type(v) is int and 0 <= v <= 65536 for v in markers.values()),'NN known marker counts')
        check(timeout['portsObservationComplete'] or not(timeout['pidOwnedTcp19100'] or timeout['pidOwnedTcp19971']),
              'unknown NN port observation cannot claim presence')
        check(not timeout['markerCountsComplete'] or timeout['markerScanBytes'] == timeout['stdoutBytesAtObservation'],
              'complete NN marker scan byte coherence')
    diagnostics = fixture.get('sanitizedServiceDiagnostics')
    if diagnostics is None:
        check(fixture.get('normalStorageCoexistenceObserved') is not True,'successful run requires sanitized diagnostic completion')
        return False
    check(isinstance(diagnostics,dict) and set(diagnostics) == {'schema','complete','roles'}
          and diagnostics['schema'] == 'prisena-normal-service-diagnostics-v1'
          and type(diagnostics['complete']) is bool
          and isinstance(diagnostics['roles'],dict) and set(diagnostics['roles']) == {'nn','dn','client'},
          'service diagnostic fixed schema')
    for role,result in diagnostics['roles'].items():
        fields = {'started','actualWaitReturned','exitCode','collected','rawLogs','scannedBytes','exceptionClasses','frames',
            'loggerEvents','classLimitReached','frameLimitReached','loggerLimitReached','scanTruncated','longLinesSkipped'}
        check(isinstance(result,dict) and set(result) == fields,'role diagnostic fixed fields')
        flags = ('started','actualWaitReturned','collected','classLimitReached','frameLimitReached','loggerLimitReached','scanTruncated')
        check(all(type(result[n]) is bool for n in flags)
              and (result['exitCode'] is None or type(result['exitCode']) is int and -2147483648 <= result['exitCode'] <= 2147483647)
              and type(result['scannedBytes']) is int and 0 <= result['scannedBytes'] <= 4194304
              and type(result['longLinesSkipped']) is int and 0 <= result['longLinesSkipped'] <= 4194304,
              'role diagnostic domains')
        check(isinstance(result['exceptionClasses'],list) and len(result['exceptionClasses']) <= 64
              and all(public_class(v) and v.endswith(('Exception','Error','Throwable')) for v in result['exceptionClasses']),
              'only public exception class names allowed')
        check(isinstance(result['frames'],list) and len(result['frames']) <= 128,'public frame count')
        for frame in result['frames']:
            check(isinstance(frame,dict) and set(frame) == {'className','methodName','sourceFile','line'}
                  and public_class(frame['className']) and isinstance(frame['methodName'],str)
                  and re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_$]{0,127}|<init>|<clinit>',frame['methodName']) is not None,
                  'only public class and method frame identifiers allowed')
            check((frame['sourceFile'] is None and frame['line'] is None)
                  or isinstance(frame['sourceFile'],str)
                    and re.fullmatch(r'[A-Za-z_$][A-Za-z0-9_$-]{0,122}\.java',frame['sourceFile']) is not None
                    and type(frame['line']) is int and 0 <= frame['line'] <= 2147483647,
                  'frame source basename and line only')
        check(isinstance(result['loggerEvents'],list) and len(result['loggerEvents']) <= 64,'public logger count')
        for event in result['loggerEvents']:
            check(isinstance(event,dict) and set(event) == {'loggerClass','level'} and public_class(event['loggerClass'])
                  and event['level'] in ('TRACE','DEBUG','INFO','WARN','ERROR','FATAL'),'only public logger class and fixed level')
        logs = result['rawLogs']
        check(isinstance(logs,dict) and set(logs) <= {'stdout','stderr'},'only known private service stream metadata')
        for meta in logs.values():
            check(isinstance(meta,dict) and set(meta) == {'bytes','sha256','scannedBytes'}
                  and type(meta['bytes']) is int and 0 <= meta['bytes'] <= 16777216
                  and type(meta['scannedBytes']) is int and 0 <= meta['scannedBytes'] <= min(meta['bytes'],4194304)
                  and isinstance(meta['sha256'],str) and re.fullmatch('[0-9a-f]{64}',meta['sha256']) is not None,
                  'bounded raw log identities only')
        extra = timeout['markerScanBytes'] if role == 'nn' and timeout is not None else 0
        check(sum(v['scannedBytes'] for v in logs.values()) + extra <= result['scannedBytes'],
              'diagnostic parse budget coherence')
        if result['collected']:
            check(sum(v['scannedBytes'] for v in logs.values()) + extra == result['scannedBytes'],
                  'completed diagnostic parse budget coherence')
            check(not result['started'] or result['actualWaitReturned'] and set(logs) == {'stdout','stderr'},
                  'retired known service streams required')
    check(not diagnostics['complete'] or all(v['collected'] for v in diagnostics['roles'].values()),
          'complete diagnostic role coherence')
    check(fixture.get('normalStorageCoexistenceObserved') is not True or diagnostics['complete'],
          'successful run requires completed diagnostics')
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--docker-cli',required=True,type=Path)
    parser.add_argument('--docker-socket',required=True,type=Path)
    parser.add_argument('--module-build-output',required=True,type=Path)
    parser.add_argument('--server-build-output',required=True,type=Path)
    parser.add_argument('--output',required=True,type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parent
    repository = root.parents[4]
    cohort = json.loads(read_input(root/'cohort.json',262144)[0])
    source_gate(root,cohort)
    check(args.docker_cli.is_absolute() and args.docker_socket.is_absolute(),'absolute explicit Docker paths required')
    docker,socket = args.docker_cli.resolve(strict=True),args.docker_socket.resolve(strict=True)
    check(docker.is_file() and os.access(docker,os.X_OK) and socket.is_socket(),'local Docker executable/Unix socket required')
    check(len(str(socket).encode()) <= 103 and not any(ord(v)<32 or ord(v)==127 or v in '%?#' for v in str(socket)),
          'bounded explicit local Docker socket required')
    modules,server = direct(args.module_build_output),direct(args.server_build_output)
    check(modules.is_dir() and server.is_dir(),'explicit existing producer directories required')
    output = args.output
    check(output.is_absolute() and not output.exists() and not output.is_symlink() and output.parent.is_dir()
          and output.parent.resolve() == output.parent and not any(v in str(output) for v in ',\n\r'),
          'fresh canonical owned output required')
    snapshot,config = output.with_name(output.name+'-input'),output.with_name(output.name+'-docker-config')
    check(all(not p.exists() and not p.is_symlink() for p in (snapshot,config)), 'fresh private sibling paths required')
    contents,before = collect(root,repository,modules,server,cohort)
    manifest = (json.dumps(before,indent=2)+'\n').encode()
    check(len(manifest) <= 131072,'normal manifest bound')
    output.mkdir(mode=0o700)
    name = 'prisena-two-tcp-normal-'+uuid.uuid4().hex[:12]
    cli = [str(docker),'--config',str(config),'--host','unix://'+str(socket)]
    environment = {'PATH':'/usr/bin:/bin','LANG':'C','HOME':str(output)}
    record = {'schema':'prisena-two-tcp-normal-host-v1','scope':'one owned normal NN/DN storage coexistence only; no application adoption',
        'startedAtUtc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'containerName':name,'ownershipLabel':LABEL,
        'imageExpected':IMAGE,'dockerCli':str(docker),'dockerCliSha256':binary_sha(docker),'dockerSocket':str(socket),
        'sourceBefore':before,'inputSnapshot':str(snapshot),'moduleBuildOutput':str(modules),'serverBuildOutput':str(server),
        'containerCommandDispatched':False,'cliChildren':[],'cleanup':[],'ownedCleanupSucceeded':False,
        'ownedContainerAbsent':False,'normalContainerExit':False,'privateDockerConfigRemoved':False,
        'sourceBeforeAfterEqual':False,'snapshotBeforeAfterEqual':False,'normalStorageCoexistenceObserved':False,
        'passed':False,'stage':'snapshot',
        'actualHostPythonFlags':{'isolated':sys.flags.isolated,'dontWriteBytecode':sys.dont_write_bytecode}}
    attempted = False
    config_identity = None

    def run(parts,seconds=20,ceiling=1048576):
        return command(cli+parts,environment,seconds,ceiling,record['cliChildren'])

    def snapshot_equal():
        check(not any(p.is_symlink() for p in snapshot.rglob('*')),'snapshot symlink refused')
        names = {str(p.relative_to(snapshot)) for p in snapshot.rglob('*') if p.is_file()}
        return names == set(before)|{'input-manifest.json'} and all(read_input(snapshot/n)[0] == b for n,b in contents.items()) \
            and read_input(snapshot/'input-manifest.json',131072)[0] == manifest

    try:
        snapshot.mkdir(mode=0o700);config.mkdir(mode=0o700);config_identity = config.stat()
        (config/'config.json').write_bytes(b'{}\n');(config/'config.json').chmod(0o600)
        for relative,data in contents.items():
            p=snapshot/relative;p.parent.mkdir(parents=True,exist_ok=True,mode=0o700)
            with p.open('xb') as stream: stream.write(data)
            p.chmod(int(before[relative]['mode'],8))
        (snapshot/'input-manifest.json').write_bytes(manifest);(snapshot/'input-manifest.json').chmod(0o644)
        check(snapshot_equal(),'new input snapshot differs')
        record['snapshotManifestSha256'] = digest(manifest)
        record['stage'] = 'fixed-image-inspection'
        inspected = run(['image','inspect',IMAGE])
        check(inspected['exitCode'] == 0,'fixed cached image unavailable; no pull')
        image = json.loads(inspected['stdout'])[0]
        check((image['Id'],image['Os'],image['Architecture']) == (IMAGE,'linux','arm64'),'exact cached image/platform differs')
        record['image'] = {k:image.get(k) for k in ('Id','Os','Architecture','RepoDigests')}
        args = ['run','--name',name,'--pull','never','--label',LABEL+'='+name,'--user','0:0',
            '--network','none','--read-only','--cap-drop','ALL','--security-opt','no-new-privileges',
            '--tmpfs','/state:rw,nosuid,nodev,noexec,size=384m,mode=700',
            '--tmpfs','/tmp:rw,nosuid,nodev,size=128m,mode=1777','--memory','3g','--cpus','2','--pids-limit','512',
            '--ulimit','fsize=16777216:16777216','--log-driver','json-file','--log-opt','max-size=64k','--log-opt','max-file=1',
            '--mount','type=bind,source='+str(snapshot)+',target=/input,readonly',
            '--mount','type=bind,source='+str(output)+',target=/owned-output',
            '--entrypoint','/usr/bin/timeout',IMAGE,'--kill-after=10','360',
            '/usr/bin/env','-i','PATH=/usr/bin:/bin','LANG=C','HOME=/tmp/normal-controller-home',
            'PYTHONDONTWRITEBYTECODE=1','/usr/bin/python3','-I','-B','/input/fixture.py']
        _,current = collect(root,repository,modules,server,cohort)
        check(current == before and snapshot_equal(),'source changed before Docker dispatch')
        record['commandArguments'] = args
        record['stage'] = 'normal-owned-services'
        attempted = True;record['containerCommandDispatched'] = True
        result = run(args,400,16384)
        record['containerResult'] = result
        check(not any(p.is_symlink() for p in output.rglob('*')),'output symlink refused')
        actual_output = {str(p.relative_to(output)) for p in output.rglob('*') if p.is_file()}
        compile_names = {'normal-javac.stdout','normal-javac.stderr'}
        check('fixture-result.json' in actual_output
              and actual_output <= {'fixture-result.json'} | compile_names,
              'only sanitized result and fixed public javac diagnostics allowed')
        data,fact = read_input(output/'fixture-result.json',1048576)
        check(fact['mode'] == '0o600','private sanitized result mode differs')
        fixture = json.loads(data)
        record['fixtureReceipt'] = fact
        record['sanitizedServiceDiagnosticsValidated'] = validate_service_diagnostics(fixture,cohort)
        diagnostics = fixture.get('publicJavacDiagnostics',{})
        check(isinstance(diagnostics,dict) and isinstance(diagnostics.get('files',{}),dict)
              and set(diagnostics.get('files',{})) <= compile_names, 'public javac diagnostic receipt shape')
        check(actual_output == {'fixture-result.json'} | set(diagnostics.get('files',{})),
              'actual javac output set differs from receipt')
        for filename,expected in diagnostics.get('files',{}).items():
            _,observed = read_input(output/filename,1048576)
            check(observed == expected and observed['mode'] == '0o600', 'public javac diagnostic bytes differ')
        record['publicJavacDiagnostics'] = diagnostics
        required = ('passed','normalStorageCoexistenceObserved','allOwnedChildrenWaited','credentialStateRemoved','allOwnedChildrenExitedZero')
        check(result['exitCode'] == 0 and fixture.get('schema') == 'prisena-two-tcp-normal-runtime-v1'
              and fixture.get('phase') == 'normal-real-nn-dn' and all(fixture.get(k) is True for k in required)
              and fixture.get('forcedChildTerminationObserved') is False
              and fixture.get('actualNn20Qualified') is False and fixture.get('ordinaryTcpReuseQualified') is False
              and fixture.get('applicationAcceptance') is False
              and diagnostics.get('exported') is True and diagnostics.get('actualWaitReturned') is True
              and diagnostics.get('exitCode') == 0 and set(diagnostics.get('files',{})) == compile_names,
              'normal storage/cleanup result not observed')
        record['normalStorageCoexistenceObserved'] = True
        record['stage'] = 'normal-storage-observed'
    except BaseException as error:
        record['failureType'] = type(error).__name__
        if type(error) is RuntimeError: record['failureCode'] = str(error)
    finally:
        if attempted:
            try:
                inspected = run(['container','inspect',name])
                check(inspected['exitCode'] == 0,'positive owned container inspection required')
                obj = json.loads(inspected['stdout'])[0]
                check(obj['Image'] == IMAGE and obj['Config'].get('Labels',{}).get(LABEL) == name,'owned label/image mismatch')
                state = obj['State'];record['finalContainerState'] = state
                record['normalContainerExit'] = bool(not state['Running'] and state['ExitCode'] == 0
                    and not state['OOMKilled'] and not state['Dead'] and state['Error'] == '')
                if state['Running']:
                    stopped = run(['stop','--timeout','10',name]);record['cleanup'].append({'action':'stop',**stopped})
                    check(stopped['exitCode'] == 0,'owned container stop failed')
                waited = run(['wait',name]);record['cleanup'].append({'action':'wait',**waited})
                check(waited['exitCode'] == 0 and waited['stdout'].strip().lstrip('-').isdigit(),'actual owned container wait failed')
                removed = run(['rm',name]);record['cleanup'].append({'action':'remove',**removed})
                check(removed['exitCode'] == 0,'owned container remove failed')
                missing = run(['container','inspect',name]);gone = absent(missing,name)
                record['cleanup'].append({'action':'confirmAbsent','explicitNoSuchContainer':gone,**missing})
                record['ownedContainerAbsent'] = gone
                record['ownedCleanupSucceeded'] = gone
            except BaseException as error:
                record['cleanupFailureType'] = type(error).__name__
                if type(error) is RuntimeError: record['cleanupFailureCode'] = str(error)
        try:
            if config_identity is not None:
                item = config.lstat()
                check(stat.S_ISDIR(item.st_mode) and stat.S_IMODE(item.st_mode) == 0o700 and item.st_uid == os.getuid()
                      and (item.st_dev,item.st_ino) == (config_identity.st_dev,config_identity.st_ino),'owned Docker config identity changed')
                check({p.name for p in config.iterdir()} == {'config.json'},'owned Docker config children changed')
                check(read_input(config/'config.json')[0] == b'{}\n','owned Docker config bytes changed')
                (config/'config.json').unlink();config.rmdir()
            record['privateDockerConfigRemoved'] = not config.exists()
        except BaseException as error:
            record['configCleanupFailureType'] = type(error).__name__
        try:
            _,after = collect(root,repository,modules,server,cohort)
            record['sourceAfter'] = after
            record['sourceBeforeAfterEqual'] = before == after
            record['snapshotBeforeAfterEqual'] = snapshot_equal()
            record['dockerCliBeforeAfterEqual'] = binary_sha(docker) == record['dockerCliSha256']
        except BaseException as error:
            record['postcheckFailureType'] = type(error).__name__
        record['allOwnedCliChildrenWaited'] = all(not r['started'] or r['actualWaitReturned'] for r in record['cliChildren'])
        record['passed'] = bool(record['normalStorageCoexistenceObserved'] and record['normalContainerExit']
            and record['ownedCleanupSucceeded'] and record['ownedContainerAbsent'] and record['privateDockerConfigRemoved']
            and record['sourceBeforeAfterEqual'] and record['snapshotBeforeAfterEqual'] and record.get('dockerCliBeforeAfterEqual') is True
            and record['allOwnedCliChildrenWaited'] and not any(r['killSent'] for r in record['cliChildren']))
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        data = (json.dumps(record,indent=2)+'\n').encode()
        existing = sum(p.stat().st_size for p in output.rglob('*') if p.is_file())
        check(len(data) <= 1048576 and existing+len(data) <= 4194304,'complete owned normal output bound')
        (output/'controller.json').write_bytes(data)
    print(json.dumps({'output':str(output),'passed':record['passed'],
                      'normalStorageCoexistenceObserved':record['normalStorageCoexistenceObserved']}))
    sys.exit(0 if record['passed'] else 1)


if __name__ == '__main__':
    main()
