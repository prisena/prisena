#!/usr/bin/env python3
"""Exact-image pure standard-library compilation; no authentication or services."""
import hashlib,json,os
from pathlib import Path
import subprocess,sys,zipfile
SRC=Path('/input');OUT=Path('/owned-output');JAVA=Path('/opt/java/openjdk/bin')
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
def save(name,value):(OUT/name).write_text(json.dumps(value,indent=2)+'\n')
CLASS_PREFIX = 'org/apache/hadoop/hdfs/server/datanode/prisena/PrisenaTransferService'
EXPECTED_CLASSES = {'LifecycleChecks.class', CLASS_PREFIX + '.class',
    *{CLASS_PREFIX + '$' + name + '.class' for name in [
        'AdmissionException', 'CloseResult', 'Drain', 'Limits', 'ListenerHandle',
        'PeerState', 'PendingTransfer', 'Phase', 'Rejection', 'Retirement', 'Role',
        'StartResult', 'TimeWait']}}

def class_inventory(classes):
    actual = {str(p.relative_to(classes)) for p in classes.rglob('*') if p.is_file()}
    if actual != EXPECTED_CLASSES:
        raise RuntimeError('exact produced class allowlist mismatch')
    for name in actual:
        if (classes / name).is_symlink():
            raise RuntimeError('produced class symlink refused')
    return {name: sha(classes / name) for name in sorted(actual)}

commands=[]
def command(name,args):
    result=subprocess.run(args,env={'PATH':'/usr/bin:/bin','LANG':'C.UTF-8','HOME':'/tmp/lifecycle-home'},capture_output=True,text=True,timeout=45)
    (OUT/(name+'.stdout')).write_text(result.stdout);(OUT/(name+'.stderr')).write_text(result.stderr)
    commands.append({'arguments':args,'exitCode':result.returncode,'stdoutBytes':len(result.stdout.encode()),'stderrBytes':len(result.stderr.encode()),'stdoutSha256':hashlib.sha256(result.stdout.encode()).hexdigest(),'stderrSha256':hashlib.sha256(result.stderr.encode()).hexdigest()})
    return result

def inventory():
    expected=json.loads((SRC/'cohort.json').read_text());assert expected['classpath']==[]
    tools={}
    for name,digest in expected['toolsSha256'].items():
        actual=sha(Path(name))
        if actual!=digest:raise RuntimeError('pinned tool changed: '+name)
        tools[name]=actual
    return {'toolsSha256':tools,'classpath':[],'javaModulesSha256':sha(Path('/opt/java/openjdk/lib/modules')),'javaReleaseSha256':sha(Path('/opt/java/openjdk/release')),'sources':{str(p.relative_to(SRC)):sha(p) for p in sorted(SRC.rglob('*')) if p.is_file()}}
record={'scope':'finite standard-library admission/thread/Pipe checks only; no DataNode integration or memory payment','authenticationExecuted':False,'gssSaslExecuted':False,'servicesStarted':False,'networkExecuted':False,'actualDataNodeIntegrated':False,'watcherThrottlerIntegrationQualified':False,'faultTimeoutHardDeathQualified':False,'applicationAcceptance':False}
try:
    Path('/tmp/lifecycle-home').mkdir(mode=0o700)
    before=inventory();save('artifact-before.json',before)
    classes=OUT/'classes';classes.mkdir()
    files=[str(p) for p in sorted((SRC/'src').rglob('*.java'))]+[str(p) for p in sorted((SRC/'tests').rglob('*.java'))]
    version=command('java-version',[str(JAVA/'java'),'-version'])
    if version.returncode:raise RuntimeError('java version command failed')
    result=command('compile',[str(JAVA/'javac'),'-J-Xmx256m','--release','17','-encoding','UTF-8','-g:source,lines','-proc:none','-Xlint:all','-Werror','-classpath',str(classes),'-d',str(classes),*files])
    record['compileExitCode']=result.returncode
    if result.returncode==0:
        classes_before=class_inventory(classes)
        record['classesBeforePublicTestsSha256']=classes_before
        save('classes-before.json',classes_before)
        result=command('checks',[str(JAVA/'java'),'-Xms16m','-Xmx96m','-XX:+ExitOnOutOfMemoryError','-classpath',str(classes),'LifecycleChecks'])
        record['testExitCode']=result.returncode;record['testStdout']=result.stdout
        record['passed']=result.returncode==0 and result.stderr==''
        expected_origin='ORIGIN\torg.apache.hadoop.hdfs.server.datanode.prisena.PrisenaTransferService\tfile:/owned-output/classes/'
        if record['passed'] and (expected_origin not in result.stdout.splitlines() or 'JDK\tjava.base\tnull' not in result.stdout.splitlines()):raise RuntimeError('actual class/module origin mismatch')
        classes_after=class_inventory(classes)
        record['classesAfterPublicTestsSha256']=classes_after
        save('classes-after.json',classes_after)
        record['classesBeforeAfterPublicTestsEqual']=classes_before==classes_after
        if classes_before!=classes_after:raise RuntimeError('produced class bytes changed during public tests')
        record['classesSha256']=classes_before
        jar=OUT/'prisena-transfer-lifecycle.jar'
        packaged=command('jar',[str(JAVA/'jar'),'--create','--file',str(jar),'--date=2026-10-27T00:00:00Z','-C',str(classes),'org'])
        if packaged.returncode:raise RuntimeError('packaging failed')
        record['jarSha256']=sha(jar)
        with zipfile.ZipFile(jar) as z:record['jarEntries']={name:hashlib.sha256(z.read(name)).hexdigest() for name in sorted(z.namelist()) if not name.endswith('/')}
    else:record['passed']=False
    after=inventory();save('artifact-after.json',after);record['artifactBeforeAfterEqual']=before==after
    if before!=after:raise RuntimeError('tool/source changed during checks')
except BaseException as error:
    record['passed']=False;record['failureType']=type(error).__name__;record['failure']=str(error)
finally:
    record['commands']=commands;save('result.json',record)
print(json.dumps({'passed':record.get('passed'),'compileExitCode':record.get('compileExitCode'),'testExitCode':record.get('testExitCode'),'failure':record.get('failure')}))
sys.exit(0 if record.get('passed') else 1)
