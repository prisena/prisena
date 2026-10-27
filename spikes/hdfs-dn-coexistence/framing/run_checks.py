#!/usr/bin/env python3
"""Own one network-none read-only pinned-image pure compiler container."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import shutil
import stat
import subprocess
import uuid

IMAGE='sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'

def stamp():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()

SOURCE_FILES = [
    'cohort.json','source-inventory.json','run_checks.py','container_checks.py',
    'tests/FramingChecks.java',
    *['src/org/apache/hadoop/hdfs/protocol/datatransfer/prisena/'+name+'.java'
      for name in ['PrisenaGssLimits','PrisenaGssWire','PrisenaGssReadInput','PrisenaGssFrames']],
    *['upstream/'+name for name in ['Receiver.java','Op.java','DataTransferProtocol.java',
      'datatransfer.proto','hdfs.proto','Security.proto','acl.proto','LICENSE.txt','NOTICE.txt']],
]

def source_state(root):
    actual={str(q.relative_to(root)) for folder in ['src','tests','upstream']
            for q in (root/folder).rglob('*') if q.is_file()}
    expected={n for n in SOURCE_FILES if n.split('/')[0] in ['src','tests','upstream']}
    if actual!=expected: raise RuntimeError('exact Java/test/upstream source allowlist mismatch')
    result={}
    for name in sorted(SOURCE_FILES):
        q=root/name
        if q.is_symlink() or not q.is_file(): raise RuntimeError('source must be an allowlisted regular file')
        for parent in q.parents:
            if parent==root: break
            if parent.is_symlink(): raise RuntimeError('source parent symlink refused')
        s=q.stat();result[name]={'sha256':hashlib.sha256(q.read_bytes()).hexdigest(),
            'bytes':s.st_size,'mode':oct(stat.S_IMODE(s.st_mode)),'device':s.st_dev,'inode':s.st_ino,'mtimeNs':s.st_mtime_ns}
    return result

def explicitly_missing(result,name):
    if result.returncode==0: return False
    return result.stderr.strip() in [
        'Error response from daemon: No such container: '+name,
        'Error: No such container: '+name,
        'Error: No such object: '+name,
    ] and result.stdout.strip() in ['', '[]']

def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--output',required=True,type=Path)
    parser.add_argument('--docker-cli',required=True,type=Path)
    parser.add_argument('--docker-socket',required=True,type=Path)
    args=parser.parse_args()
    docker_cli=args.docker_cli
    docker_socket=args.docker_socket
    if not docker_cli.is_absolute() or not docker_cli.is_file():
        raise SystemExit('explicit absolute Docker CLI file required')
    if not docker_socket.is_absolute() or not docker_socket.is_socket():
        raise SystemExit('explicit absolute local Docker Unix socket required')
    docker_cli=docker_cli.resolve()
    docker_socket=docker_socket.resolve()
    root=Path(__file__).resolve().parent
    out=args.output
    if not out.is_absolute() or out.exists() or not out.parent.is_dir() or out.parent.resolve()!=out.parent:
        raise SystemExit('fresh absolute output under direct existing parent required')
    if ',' in str(out): raise SystemExit('comma in bind path refused')
    snapshot=out.parent/(out.name+'-input')
    if snapshot.exists(): raise SystemExit('fresh independent source snapshot path required')
    before=source_state(root)
    out.mkdir(mode=0o700)
    config=out/'docker-config'
    engine_endpoint='unix://'+str(docker_socket)
    cli=[str(docker_cli),'--config',str(config),'--host',engine_endpoint]
    environment={'PATH':'/usr/local/bin:/usr/bin:/bin','HOME':str(out),'LANG':'C.UTF-8'}
    def run(parts,timeout=20):
        return subprocess.run(cli+parts,env=environment,text=True,capture_output=True,timeout=timeout)
    name='prisena-framing-'+uuid.uuid4().hex[:12]
    label='org.prisena.framing.owner'
    record={'scope':'owned pure compiler container; no services/auth/network','startedAtUtc':stamp(),
        'dockerCliPath':str(docker_cli),'dockerUnixSocketPath':str(docker_socket),'engineEndpoint':engine_endpoint,
        'containerName':name,'sourceBefore':before,'sourceSnapshotSha256':{},'sourceRoot':str(root),'imageRequested':IMAGE,
        'sourceSnapshotOnlyApprovedFiles':True,'sourceSnapshotPath':str(snapshot),'snapshotHasNoWritableMountAlias':True,'mountWholeWorktree':False,'cleanup':[]}
    attempted=False
    try:
        snapshot.mkdir(mode=0o700)
        config=out/'docker-config';config.mkdir(mode=0o700);(config/'config.json').write_text('{}\n')
        for input_name in before:
            target=snapshot/input_name;target.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(root/input_name,target)
        snapshot_hashes={name:hashlib.sha256((snapshot/name).read_bytes()).hexdigest() for name in before}
        if any(snapshot_hashes[n]!=before[n]['sha256'] for n in before):
            raise RuntimeError('snapshot differs from captured source')
        record['sourceSnapshotSha256']=snapshot_hashes
        check=run(['image','inspect',IMAGE])
        if check.returncode: raise RuntimeError('exact cached image unavailable; no pull permitted')
        image=json.loads(check.stdout)[0]
        if (image['Id'],image['Os'],image['Architecture'])!=(IMAGE,'linux','arm64'):
            raise RuntimeError('image identity mismatch')
        record['image']={k:image.get(k) for k in ['Id','Os','Architecture','RepoDigests']}
        command=['run','--name',name,'--pull','never','--label',label+'='+name,
          '--network','none','--read-only','--tmpfs','/tmp:rw,nosuid,nodev,size=64m',
          '--memory','768m','--cpus','2','--pids-limit','128',
          '--log-driver','json-file','--log-opt','max-size=1m','--log-opt','max-file=1',
          '--mount','type=bind,source='+str(snapshot)+',target=/input,readonly',
          '--mount','type=bind,source='+str(out)+',target=/owned-output',
          '--entrypoint','/usr/bin/timeout',IMAGE,'--kill-after=5','120',
          '/usr/bin/env','-i','PATH=/usr/bin:/bin','LANG=C.UTF-8','HOME=/tmp/framing-home',
          '/usr/bin/python3','/input/container_checks.py']
        record['commandArguments']=command
        if source_state(root)!=before: raise RuntimeError('source changed before execution')
        if any(hashlib.sha256((snapshot/n).read_bytes()).hexdigest()!=before[n]['sha256'] for n in before):
            raise RuntimeError('snapshot changed before execution')
        attempted=True
        result=run(command,timeout=140)
        record['exitCode']=result.returncode;record['stdout']=result.stdout
        record['stderrBytes']=len(result.stderr.encode())
        record['stderrSha256']=hashlib.sha256(result.stderr.encode()).hexdigest()
        (out/'controller.stderr').write_text(result.stderr)
    except BaseException as exc:
        record['failureType']=type(exc).__name__;record['failure']=str(exc)
    finally:
        record['cleanupPassed']=False
        if attempted:
            try:
                check=run(['container','inspect',name])
                record['cleanup'].append({'action':'ownedInspect','exitCode':check.returncode,
                    'stderr':check.stderr.strip()})
                if check.returncode!=0:
                    record['cleanupFailure']='owned container not positively inspected'
                    record['explicitlyMissingWithoutOwnedInspect']=explicitly_missing(check,name)
                else:
                    obj=json.loads(check.stdout)[0]
                    if obj['Config'].get('Labels',{}).get(label)!=name:
                        record['cleanupFailure']='ownership label mismatch; cleanup refused'
                    else:
                        record['finalContainerState']=obj['State']
                        ok=True
                        if obj['State']['Running']:
                            stopped=run(['stop','--time','5',name])
                            record['cleanup'].append({'action':'stop','exitCode':stopped.returncode,'stderr':stopped.stderr.strip()})
                            ok=stopped.returncode==0
                        waited=run(['wait',name]);record['cleanup'].append({'action':'wait','exitCode':waited.returncode,'result':waited.stdout.strip(),'stderr':waited.stderr.strip()})
                        ok=ok and waited.returncode==0 and waited.stdout.strip().lstrip('-').isdigit()
                        removed=run(['rm',name]);record['cleanup'].append({'action':'remove','exitCode':removed.returncode,'stderr':removed.stderr.strip()})
                        ok=ok and removed.returncode==0
                        absent=run(['container','inspect',name])
                        missing=explicitly_missing(absent,name)
                        record['cleanup'].append({'action':'confirmAbsent','exitCode':absent.returncode,'stderr':absent.stderr.strip(),'explicitNoSuchContainer':missing})
                        record['ownedContainerAbsent']=missing and removed.returncode==0
                        record['cleanupPassed']=ok and record['ownedContainerAbsent']
                        if not record['cleanupPassed']: record['cleanupFailure']='stop/wait/remove/explicit absence not all confirmed'
            except BaseException as exc:
                record['cleanupFailure']=type(exc).__name__+': '+str(exc)
        try:
            if config.is_dir():
                if (config/'config.json').is_file(): (config/'config.json').unlink()
                config.rmdir()
            record['privateDockerConfigRemoved']=not config.exists()
        except BaseException as exc:
            record['privateDockerConfigRemoved']=False
            record['configCleanupFailure']=type(exc).__name__+': '+str(exc)
        try:
            record['sourceAfter']=source_state(root)
            record['sourceBeforeAfterEqual']=record['sourceAfter']==before
        except BaseException as exc:
            record['sourceBeforeAfterEqual']=False
            record['sourceAfterFailure']=type(exc).__name__+': '+str(exc)
        record['finishedAtUtc']=stamp()
        (out/'controller.json').write_text(json.dumps(record,indent=2)+'\n')
    print(json.dumps({'output':str(out),'exitCode':record.get('exitCode'),
                     'sourceStable':record['sourceBeforeAfterEqual'],'ownedContainerAbsent':record.get('ownedContainerAbsent')}))
    if record.get('exitCode')!=0 or not record.get('cleanupPassed') or not record.get('privateDockerConfigRemoved') or not record['sourceBeforeAfterEqual']:
        raise SystemExit(1)

if __name__=='__main__':
    main()
