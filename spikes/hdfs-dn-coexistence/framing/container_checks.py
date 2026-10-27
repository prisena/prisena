#!/usr/bin/env python3
"""Exact-image pure Java compiler/test entry; no daemon or authentication calls."""
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import zipfile

SRC = Path('/input')
OUT = Path('/owned-output')
JAVA = '/opt/java/openjdk/bin/'

def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def dump(name, value):
    (OUT / name).write_text(json.dumps(value, indent=2) + '\n')

def command(name, argv):
    result = subprocess.run(argv, text=True, capture_output=True, timeout=70,
                            env={'PATH':'/usr/bin:/bin','LANG':'C.UTF-8','HOME':'/tmp/framing-home'})
    (OUT / (name+'.stdout')).write_text(result.stdout)
    (OUT / (name+'.stderr')).write_text(result.stderr)
    record={'label':name,'arguments':argv,'exitCode':result.returncode,
            'stdoutSha256':hashlib.sha256(result.stdout.encode()).hexdigest(),
            'stderrSha256':hashlib.sha256(result.stderr.encode()).hexdigest(),
            'stdoutBytes':len(result.stdout.encode()),'stderrBytes':len(result.stderr.encode())}
    commands.append(record)
    return result

def inventory():
    expected=json.loads((SRC/'cohort.json').read_text())
    jars={}
    notices={}
    for name in expected['classpath']:
        p=Path(name)
        if not p.is_absolute() or not p.is_file() or p.suffix!='.jar':
            raise RuntimeError('explicit JAR file required')
        digest=sha(p)
        if digest!=expected['jarsSha256'][name]: raise RuntimeError('JAR identity mismatch: '+name)
        jars[name]=digest
        with zipfile.ZipFile(p) as z:
            notices[name]={n:{'bytes':z.getinfo(n).file_size,
                             'sha256':hashlib.sha256(z.read(n)).hexdigest()}
                           for n in sorted(z.namelist())
                           if not n.endswith('/') and any(s in n.upper().split('/')[-1] for s in ['LICENSE','NOTICE','COPYING'])}
    tools={}
    for name,digest in expected['toolsSha256'].items():
        if sha(Path(name))!=digest: raise RuntimeError('tool identity mismatch: '+name)
        tools[name]=digest
    tools[JAVA+'javap']=sha(Path(JAVA+'javap'))
    legal={}
    for base in [Path('/opt/hadoop'),Path('/opt/java/openjdk/legal')]:
        candidates=list(base.rglob('*')) if base.name=='legal' else [*base.glob('LICENSE*'),*base.glob('NOTICE*'),*base.glob('licenses/*')]
        for q in sorted(candidates):
            if q.is_file():
                legal[str(q)]={'sha256':sha(q),'bytes':q.stat().st_size,
                               'mode':oct(stat.S_IMODE(q.lstat().st_mode)),
                               'symlink':os.readlink(q) if q.is_symlink() else None}
    if not any('LICENSE' in n for n in legal) or not any('NOTICE' in n for n in legal):
        raise RuntimeError('upstream LICENSE/NOTICE not inventoried')
    source={str(q.relative_to(SRC)):sha(q) for q in sorted(SRC.rglob('*')) if q.is_file()}
    declared=json.loads((SRC/'source-inventory.json').read_text())
    for item in declared['files']:
        q=SRC/item['path']
        if sha(q)!=item['sha256'] or q.stat().st_size!=item['bytes'] or stat.S_IMODE(q.stat().st_mode)!=int(item['mode'],8):
            raise RuntimeError('upstream source identity mismatch')
        if 'containerSource' in item and sha(Path(item['containerSource']))!=item['sha256']:
            raise RuntimeError('upstream legal source differs from exact image')
        if q.suffix in ['.java','.proto'] and 'Licensed to the Apache Software Foundation' not in q.read_text():
            raise RuntimeError('upstream Apache notice missing')
    return {'classpath':expected['classpath'],'jarsSha256':jars,'toolsSha256':tools,
            'jarLicenseNoticeEntries':notices,'distributionLegalFiles':legal,'sourceSha256':source}

commands=[]
record={'scope':'excluded pure byte/protobuf compile/unit cohort; no GSS/SASL/auth/network/service execution',
        'authenticationExecuted':False,'gssExecuted':False,'saslExecuted':False,'networkExecuted':False,
        'servicesStarted':False,'realCredentialMaterialUsed':False,
        'newGssFunctionalCohortQualified':False}
try:
    Path('/tmp/framing-home').mkdir(mode=0o700)
    before=inventory();dump('artifact-before.json',before)
    legal_copy=OUT/'upstream-legal';legal_copy.mkdir()
    for legal_name in ['LICENSE.txt','NOTICE.txt']:
        (legal_copy/legal_name).write_bytes((Path('/opt/hadoop')/legal_name).read_bytes())
    cp=':'.join(before['classpath'])
    api=command('protobuf-api',[JAVA+'javap','-classpath',cp,
        'org.apache.hadoop.thirdparty.protobuf.CodedInputStream',
        'org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$OpReadBlockProto',
        'org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$ClientReadStatusProto',
        'org.apache.hadoop.hdfs.protocol.proto.DataTransferProtos$DataTransferEncryptorMessageProto'])
    if api.returncode or not all(x in api.stdout for x in ['setRecursionLimit(int)','setSizeLimit(int)','parseFrom(org.apache.hadoop.thirdparty.protobuf.CodedInputStream)']):
        raise RuntimeError('actual generated/CodedInputStream bounded parser API absent')
    if command('java-version',[JAVA+'java','-version']).returncode:
        raise RuntimeError('exact Java version command failed')
    classes=OUT/'classes'; classes.mkdir()
    sources=[str(q) for q in sorted((SRC/'src').rglob('*.java'))]
    test_sources=[str(q) for q in sorted((SRC/'tests').rglob('*.java'))]
    compile_result=command('compile',[JAVA+'javac','-J-Xmx384m','--release','17','-encoding','UTF-8',
        '-g:source,lines','-Xlint:all','-Werror','-proc:none','-cp',cp,'-d',str(classes),*sources,*test_sources])
    record['compileExitCode']=compile_result.returncode
    if compile_result.returncode==0:
        class_before={str(q.relative_to(classes)):sha(q) for q in sorted(classes.rglob('*.class'))}
        permitted={'FramingChecks.class','FramingChecks$Checked.class',
            *['org/apache/hadoop/hdfs/protocol/datatransfer/prisena/'+n+'.class' for n in
              ['PrisenaGssLimits','PrisenaGssReadInput','PrisenaGssFrames','PrisenaGssWire',
               'PrisenaGssWire$Schema','PrisenaGssWire$Scan','PrisenaGssWire$1']]}
        if set(class_before)!=permitted: raise RuntimeError('exact produced-class allowlist mismatch')
        record['classesBeforeSha256']=class_before
        run=command('checks',[JAVA+'java','-Xms16m','-Xmx128m','-XX:+ExitOnOutOfMemoryError',
                            '-cp',str(classes)+':'+cp,'FramingChecks',str(OUT/'runtime-metadata.json')])
        record['testExitCode']=run.returncode
        record['testStdout']=run.stdout
        record['classesSha256']={str(q.relative_to(classes)):sha(q) for q in sorted(classes.rglob('*.class'))}
        record['classBeforeAfterEqual']=class_before==record['classesSha256']
        if not record['classBeforeAfterEqual']: raise RuntimeError('class bytes changed during consumer run')
        if run.returncode==0:
            metadata=json.loads((OUT/'runtime-metadata.json').read_text())
            record['runtimeMetadataSha256']=sha(OUT/'runtime-metadata.json')
            record['runtimeClassCount']=len(metadata['classes'])
            for item in metadata['classes']:
                resource=item['name'].replace('.','/')+'.class'
                if '.prisena.' in item['name']:
                    if item['sha256']!=class_before[resource]: raise RuntimeError('actual loaded wrapper bytes differ')
                else:
                    jar_path=Path(item['origin'].removeprefix('file:'))
                    if str(jar_path) not in before['jarsSha256']: raise RuntimeError('runtime class outside exact JAR set')
                    with zipfile.ZipFile(jar_path) as z:
                        if hashlib.sha256(z.read(resource)).hexdigest()!=item['sha256']:
                            raise RuntimeError('actual generated/stock class bytes differ')
        jar=OUT/'prisena-hdfs-gss-framing.jar'
        jr=command('jar',[JAVA+'jar','--create','--file',str(jar),'--date=2026-10-27T00:00:00Z',
                          '-C',str(classes),'org'])
        if jr.returncode: raise RuntimeError('JAR creation failed')
        record['jarSha256']=sha(jar)
        with zipfile.ZipFile(jar) as z:
            record['jarEntries']={n:hashlib.sha256(z.read(n)).hexdigest() for n in sorted(z.namelist()) if not n.endswith('/')}
        record['passed']=run.returncode==0
    else:
        record['passed']=False
    after=inventory();dump('artifact-after.json',after)
    record['artifactBeforeAfterEqual']=before==after
    if before!=after: raise RuntimeError('compiler input artifacts changed during run')
except BaseException as exc:
    record['failureType']=type(exc).__name__
    record['failure']=str(exc)
    record['passed']=False
finally:
    record['commands']=commands
    dump('result.json',record)
print(json.dumps({'passed':record.get('passed'),'compileExitCode':record.get('compileExitCode'),
                  'testExitCode':record.get('testExitCode'),'failure':record.get('failure')}))
sys.exit(0 if record.get('passed') else 1)
