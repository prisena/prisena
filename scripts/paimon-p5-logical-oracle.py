#!/usr/bin/env python3
"""Reference-only replay of four frozen Paimon tables; explicit fresh writer is separate.

Never changes repository fixtures or existing output. No Maven, Cargo or downloads.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import selectors
import signal
import stat
import subprocess
import sys
import tempfile
import time
import zipfile
from urllib.parse import urlsplit, unquote

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / 'test-data/paimon-p5-logical-v1'
TABLES = ('seq_asc', 'seq_desc', 'pk_evolution', 'pk_widening')
SOURCE_NAME = 'PaimonLogicalReference.java'
COORDINATES = (
    'org/apache/paimon/paimon-bundle/2.1.0/paimon-bundle-2.1.0.jar',
    'org/xerial/snappy/snappy-java/1.1.10.8/snappy-java-1.1.10.8.jar',
    'at/yawk/lz4/lz4-java/1.10.4/lz4-java-1.10.4.jar',
    'com/google/code/findbugs/jsr305/1.3.9/jsr305-1.3.9.jar',
    'org/apache/hadoop/hadoop-client-api/3.3.4/hadoop-client-api-3.3.4.jar',
    'org/apache/hadoop/hadoop-client-runtime/3.3.4/hadoop-client-runtime-3.3.4.jar',
    'commons-logging/commons-logging/1.1.3/commons-logging-1.1.3.jar',
    'org/slf4j/slf4j-api/1.7.36/slf4j-api-1.7.36.jar',
    'org/slf4j/slf4j-simple/1.7.36/slf4j-simple-1.7.36.jar',
)
MIB = 1024 * 1024
EXPECTED_JDK = {'java': '3b8800dfefc213409646bd569c52c58a305ac8ae1d1e0f9dabf3b27d5c9c6026',
                'javac': '8315e89eae3fcc2bc8291ce9d05d301090b201c3b03038accf9371ce5ec914a1'}
# Frozen data declarations, never a hash of this mutable replay implementation.
INVENTORY_SHA = '1b7ce6e1fa1281594fb240180606f76606296b7b75775ffa8d601beb3411e5c3'
EXPECTATIONS_SHA = '17b69a0de6a21c367b9abdee98c258c44e7160f008f4b1fc53ed02e5d453516b'
OLD_INPUTS_SHA = '55e668e98f7cc3bcf974c10b2395058be4ea168c7b2ac5c11ce166bb73a6f2da'

def sha(data):
    return hashlib.sha256(data).hexdigest()

def relative(value):
    p = PurePosixPath(value)
    if (p.is_absolute() or not p.parts or p.as_posix() != value
            or any(x in ('.', '..') or '\\' in x or len(x.encode()) > 255 for x in p.parts)):
        raise ValueError('canonical relative path required')
    return p

def read(root, name, maximum):
    """No-follow path walk and nonblocking regular/single-link bounded input."""
    parts = relative(name).parts
    descriptor = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        for part in parts[:-1]:
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=descriptor)
            os.close(descriptor); descriptor = child
        source = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=descriptor)
        try:
            before = os.fstat(source)
            if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1 or before.st_size > maximum:
                raise ValueError('bounded ordinary single-link input required')
            data = bytearray()
            while True:
                block = os.read(source, min(65536, maximum + 1 - len(data)))
                if not block: break
                data.extend(block)
                if len(data) > maximum: raise ValueError('input grew beyond bound')
            after = os.fstat(source)
            if ((before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns, before.st_ctime_ns)
                    != (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns, after.st_ctime_ns)
                    or len(data) != before.st_size):
                raise ValueError('input changed during read')
            return bytes(data)
        finally: os.close(source)
    finally: os.close(descriptor)

def write_new(path, data):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, 'wb') as out: out.write(data)

def json_new(path, value):
    raw = (json.dumps(value, indent=2, ensure_ascii=False) + '\n').encode()
    if len(raw) > MIB: raise ValueError('verification report bound')
    write_new(path, raw)

def enumerate_files(root, max_files, max_bytes=32*MIB, max_depth=10):
    observed = {}; entries = 0; total = 0
    def visit(directory, prefix, depth):
        nonlocal entries, total
        if depth > max_depth: raise ValueError('directory depth bound')
        with os.scandir(directory) as stream:
            for e in stream:
                entries += 1
                if entries > 2048 or e.is_symlink(): raise ValueError('entry/link bound')
                name = prefix + e.name; relative(name)
                if e.is_dir(follow_symlinks=False): visit(Path(directory)/e.name, name+'/', depth+1)
                elif e.is_file(follow_symlinks=False):
                    if len(observed) >= max_files: raise ValueError('file count bound')
                    data = read(root, name, MIB); total += len(data)
                    if total > max_bytes: raise ValueError('aggregate file bytes bound')
                    observed[name] = {'bytes': len(data), 'sha256': sha(data)}
                else: raise ValueError('special file refused')
    visit(root, '', 0)
    return observed

def fixture_state():
    raw = read(CORPUS, 'inventory.json', 128*1024)
    if sha(raw) != INVENTORY_SHA: raise ValueError('closed warehouse inventory differs')
    inv = json.loads(raw); found = enumerate_files(CORPUS/'tables', 79)
    wanted = {}
    for x in inv['files']:
        p = relative(x['path'])
        if p.parts[:1] != ('tables',) or p.parts[1] not in TABLES: raise ValueError('fixture member shape')
        name = '/'.join(p.parts[1:])
        if name in wanted: raise ValueError('duplicate fixture member')
        wanted[name] = {'bytes': x['bytes'], 'sha256': x['sha256']}
    if len(wanted) != 79 or found != wanted: raise ValueError('exact frozen warehouse differs')
    raw = read(CORPUS, 'immutable-inputs.json', 128*1024)
    if sha(raw) != OLD_INPUTS_SHA: raise ValueError('old fixture fence declaration differs')
    old = json.loads(raw)['files']; old_state = {}
    for x in old:
        p = relative(x['path'])
        if not x['path'].startswith('test-data/paimon-') or p.parts[1] == CORPUS.name: raise ValueError('old fence member')
        data = read(ROOT, x['path'], 2*MIB)
        if len(data) != x['bytes'] or sha(data) != x['sha256']: raise ValueError('old fixture changed')
        old_state[x['path']] = sha(data)
    raw = read(CORPUS, 'expectations.json', 512*1024)
    if sha(raw) != EXPECTATIONS_SHA: raise ValueError('literal expectations differ')
    return wanted, old_state, raw

def source_state():
    return {name: sha(read(ROOT, name, MIB)) for name in
            ('scripts/paimon-p5-logical-oracle.py', 'test-data/paimon-p5-logical-v1/'+SOURCE_NAME)}

def source_facts(cache):
    identity = json.loads(read(ROOT, 'test-data/paimon-pk-oracle-v1/source-identity.json', 128*1024))
    if identity['commit'] != '3a5ffe7870697e2c2605e63413fb5ac5800aae7e' or len(identity['files']) != 48:
        raise ValueError('exact 48-source reference inventory required')
    result = []
    for x in identity['files']:
        data = read(cache, x['path'], MIB)
        blob = hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest()
        if len(data) != x['bytes'] or sha(data) != x['sha256'] or blob != x['gitBlobSha1']:
            raise ValueError('frozen official source changed')
        result.append({'path':x['path'], 'sha256':x['sha256'], 'gitBlobSha1':blob})
    return result

def output_root(requested):
    if requested is None: return Path(tempfile.mkdtemp(prefix='prisena-paimon-p5-logical-',dir='/tmp')).resolve()
    p = requested.expanduser().absolute()
    if '..' in p.parts: raise ValueError('normal output components required')
    parent = p.parent.resolve(strict=True); tmp = Path('/tmp').resolve(strict=True)
    if not parent.is_relative_to(tmp) or parent.is_relative_to(ROOT) or ROOT.is_relative_to(parent/p.name):
        raise ValueError('new /tmp output outside repository required')
    result = parent/p.name; result.mkdir(mode=0o700,exist_ok=False)
    return result

def warehouse_bounds(run):
    groups = {'three': {'data':0,'other':0,'bytes':0}, 'widening': {'data':0,'other':0,'bytes':0}}
    for table in TABLES:
        for base in [run/'input'/table/'warehouse', run/table/'warehouse']:
            if not base.exists(): continue
            data = enumerate_files(base, 192 if table!='pk_widening' else 40, 16*MIB if table!='pk_widening' else 4*MIB)
            group = groups['widening' if table=='pk_widening' else 'three']
            for name,v in data.items():group['data' if name.endswith('.parquet') else 'other']+=1;group['bytes']+=v['bytes']
    for modes,cap in [(TABLES[:3],512*1024),(TABLES[3:],128*1024)]:
        if sum((run/t/'report.json').stat().st_size for t in modes if (run/t/'report.json').is_file())>cap:raise ValueError('combined JSON report bound')
    for key,data in groups.items():
        dc,mc,bc = (8,32,4*MIB) if key=='widening' else (64,128,16*MIB)
        if data['data']>dc or data['other']>mc or data['bytes']>bc:raise ValueError('combined warehouse bounds')
    return groups

def execute(run,name,argv,env,timeout):
    output=bytearray(); started=time.monotonic(); process=subprocess.Popen([str(x) for x in argv],cwd=run,env=env,
          stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,start_new_session=True)
    sel=selectors.DefaultSelector();sel.register(process.stdout,selectors.EVENT_READ)
    try:
        while sel.get_map():
            if time.monotonic()-started>timeout:raise TimeoutError('bounded reference command timeout')
            warehouse_bounds(run)
            for key,_ in sel.select(0.1):
                block=os.read(key.fileobj.fileno(),min(16384,MIB+1-len(output)))
                if not block:sel.unregister(key.fileobj);continue
                output.extend(block)
                if len(output)>MIB:raise ValueError('reference child log bound')
        code=process.wait(timeout=5)
        if sum(p.stat().st_size for p in run.glob('*.log'))+len(output)>MIB:raise ValueError('combined log bound')
    except BaseException:
        try:os.killpg(process.pid,signal.SIGKILL)
        except ProcessLookupError:pass
        process.wait(timeout=5);raise
    finally:
        sel.close();process.stdout.close();write_new(run/(name+'.log'),bytes(output))
    if code:raise RuntimeError('reference command failed; retained '+name+'.log')
    return {'name':name,'argv':[str(x) for x in argv],'exitCode':code,'seconds':time.monotonic()-started,'logSha256':sha(output)}

def schema_projection(s):
    # Precisely one volatile absolute routing option. All other options retained.
    return {**s,'options':{k:v for k,v in s['options'].items() if k!='path'}}

def observation_projection(o):
    return {k:(schema_projection(v) if k=='selectedSchema' else sorted(v,key=lambda f:(f['partitionHex'],f['bucket'],f['level'],f['fileName'])) if k=='officialMetadataActiveFiles' else v)
            for k,v in o.items() if k!='officialBatchSplits'}

def check_report(report,expected,mode,run,fresh):
    if report['javaVersion']!='17.0.12+8-LTS-286' or report['javaVendor']!='Oracle Corporation':raise ValueError('exact observed Java17 runtime differs')
    if report['status']!='passed' or report['mode']!=mode or report['selectedSnapshots']!=expected['snapshots']:
        raise ValueError('finite reference selection/status differs')
    if report['physicalRows']>(16 if mode=='pk_widening' else 64):raise ValueError('physical row bound')
    if fresh:
        # Fresh UUID/time/path storage is independently inventoried; comparison is
        # explicitly schema/row semantics, never normalized wholesale evidence.
        def semantics(o):return {k:v for k,v in observation_projection(o).items() if k in ('stage','snapshotId','schemaId','selectedSchema','literalExpected','officialLogicalRows','literalRowsPassed','activeDataSchemaIds')}
        if [semantics(o) for o in report['observations']] != [semantics(o) for o in expected['observations']]:raise ValueError('fresh writer literal semantics differ')
        if report['inputEvents']!=expected['inputEvents'] or [schema_projection(s) for s in report['schemaHistory']]!=expected['schemaHistory']:raise ValueError('fresh writer input/schema recipe differs')
    else:
        if [observation_projection(o) for o in report['observations']] != expected['observations']:
            raise ValueError('fixed official metadata/schema/logical observations differ')
        actual=[]
        for f in report['physicalFiles']:
            prefix='warehouse/fixture.db/'+mode+'/'
            if not f['path'].startswith(prefix):raise ValueError('physical relative path shape')
            actual.append({**{k:v for k,v in f.items() if k!='path'},'tableRelativePath':f['path'][len(prefix):]})
        if sorted(actual,key=lambda f:f['tableRelativePath']) != sorted(expected['physicalFiles'],key=lambda f:f['tableRelativePath']):raise ValueError('fixed physical bytes/schema/rows differ')
    for o in report['observations']:
        if not o['literalRowsPassed'] or o['officialLogicalRows']!=o['literalExpected']:raise ValueError('literal logical rows differ')
        for split in o['officialBatchSplits']:
            # Paths are inspected before reading by Java, and rechecked in output.
            uri=urlsplit(split['bucketPath']);prefix=run/('input/'+mode if not fresh else mode)/'warehouse'
            path=Path(unquote(uri.path))
            if uri.scheme!='file' or uri.netloc or '..' in path.parts or not path.is_relative_to(prefix):raise ValueError('batch split escaped copied warehouse')


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--output',type=Path);p.add_argument('--java-home',type=Path,default=Path.home()/'.sdkman/candidates/java/17.0.12-oracle')
    p.add_argument('--maven-cache',type=Path,default=Path.home()/'.m2/repository')
    p.add_argument('--source-cache',type=Path,required=True,help='Existing exact 48-file source inventory; reading only')
    p.add_argument('--fresh-writer',action='store_true',help='Explicit public writer recipes in a new exclusive /tmp warehouse; never replace frozen fixtures')
    a=p.parse_args(); fixtures,old,expectation_raw=fixture_state();sources=source_state();facts=source_facts(a.source_cache)
    expected=json.loads(expectation_raw)['tables'];prov=json.loads(read(CORPUS,'PROVENANCE.json',128*1024))
    pinned=json.loads(read(ROOT,'test-data/paimon-pk-oracle-v1/PROVENANCE.json',128*1024))['runtimeJars']
    pinned=[{k:x[k] for k in ('file','bytes','sha256')} for x in pinned]
    if prov['runtimeJars']!=pinned:raise ValueError('runtime declarations differ from closed old fixture provenance')
    jar_specs={x['file']:x for x in pinned};jars=[];identities=[];cache=a.maven_cache.expanduser().absolute()
    for coord in COORDINATES:
        raw=read(cache,coord,64*MIB);spec=jar_specs[Path(coord).name]
        if len(raw)!=spec['bytes'] or sha(raw)!=spec['sha256']:raise ValueError('exact existing runtime JAR differs')
        jars.append(cache/coord);identities.append(spec)
    java=a.java_home.expanduser().resolve(strict=True);jdk={}
    for name,want in EXPECTED_JDK.items():
        exe=(java/'bin'/name).resolve(strict=True);raw=read(exe.parent,exe.name,2*MIB)
        if sha(raw)!=want:raise ValueError('exact existing Oracle JDK17 executable differs')
        jdk[name]={'bytes':len(raw),'sha256':sha(raw)}
    if sha(read(java,'release',64*1024))!='46b2c68f62e624a1f7b5efcfc238d7af2ed21fcb9af6c3b5de2339faecfb6970':raise ValueError('exact existing JDK17 release differs')
    source=read(CORPUS,SOURCE_NAME,MIB);run=output_root(a.output);print('RUN_DIRECTORY='+str(run),flush=True)
    for name in ['tmp','home','classes','input']:(run/name).mkdir(mode=0o700)
    write_new(run/SOURCE_NAME,source);write_new(run/'expectations.json',expectation_raw)
    if not a.fresh_writer:
        for name,spec in fixtures.items():
            table,member=name.split('/',1);dest=run/'input'/table/'warehouse/fixture.db'/table/member
            dest.parent.mkdir(parents=True,exist_ok=True);write_new(dest,read(CORPUS/'tables',name,MIB))
    copied_before=enumerate_files(run/'input',79) if not a.fresh_writer else {}
    env={'PATH':'/usr/bin:/bin','HOME':str(run/'home'),'TMPDIR':str(run/'tmp'),'LANG':'en_US.UTF-8','LC_ALL':'en_US.UTF-8','TZ':'UTC'}
    report={'scope':'Reference only; no native/source/PW/DV/source-to-JAR qualification','action':'fresh-writer' if a.fresh_writer else 'replay','status':'running','commands':[],'sourceBefore':sources,'runtimeJars':identities,'jdkExecutables':jdk,'frozen48Sources':facts,'environmentPolicy':'minimal allowlist; no inherited Java/classpath/proxy/Hadoop/AWS/cloud hints','tables':{}}
    try:
        cp=os.pathsep.join(str(x) for x in jars)
        argv=[java/'bin/javac','-J-Xmx64m','-J-Djava.io.tmpdir='+str(run/'tmp'),'-J-Duser.home='+str(run/'home'),'-g:none','--release','17','-encoding','UTF-8','-cp',cp,'-d',run/'classes',run/SOURCE_NAME]
        report['commands'].append(execute(run,'compile',argv,env,60))
        classes=enumerate_files(run/'classes',8,8*MIB);report['compiledClasses']=classes
        for table in TABLES:
            argv=[java/'bin/java','-Xmx512m','-Djava.io.tmpdir='+str(run/'tmp'),'-Duser.home='+str(run/'home'),'-Dfile.encoding=UTF-8','-cp',str(run/'classes')+os.pathsep+cp,'PaimonLogicalReference',report['action'],table,run/table,run/SOURCE_NAME,run/'expectations.json']
            report['commands'].append(execute(run,table,argv,env,120))
            raw=read(run,table+'/report.json',128*1024 if table=='pk_widening' else 512*1024);actual=json.loads(raw)
            if actual['sourceSha256']!=sha(source) or actual['loadedClassSha256']!=classes['PaimonLogicalReference.class']['sha256']:raise ValueError('actual loaded observer source/class differs')
            with zipfile.ZipFile(jars[0]) as bundle:
                for name,h in actual['apiClassSha256'].items():
                    if name.startswith('PaimonLogicalReference'):
                        if h!=classes[name+'.class']['sha256']:raise ValueError('observer class identity')
                    else:
                        item=bundle.getinfo(name.replace('.','/')+'.class')
                        if item.file_size>2*MIB or sha(bundle.read(item))!=h:raise ValueError('loaded official API identity differs')
            check_report(actual,expected[table],table,run,a.fresh_writer)
            report['tables'][table]={'reportSha256':sha(raw),'physicalRows':actual['physicalRows'],'literalSnapshotChecks':len(actual['observations']),'apiClassSha256':actual['apiClassSha256']}
        if not a.fresh_writer and enumerate_files(run/'input',79)!=copied_before:raise ValueError('copied replay warehouse changed')
        if fixture_state()[:2]!=(fixtures,old) or source_state()!=sources or source_facts(a.source_cache)!=facts:raise ValueError('immutable fixture/source fence changed')
        for coord,spec in zip(COORDINATES,identities,strict=True):
            if sha(read(cache,coord,64*MIB))!=spec['sha256']:raise ValueError('runtime JAR changed')
        report.update(status='passed-reference-only',fixtureFiles=79,oldFixtureFilesUnchanged=len(old),bounds=warehouse_bounds(run))
    except BaseException as error:
        report.update(status='failed',failureType=type(error).__name__,failure=str(error));raise
    finally:json_new(run/'verification.json',report)
    print('PASS reference only: 13 Snapshot checks; frozen tables unchanged',flush=True)

if __name__=='__main__':
    try:main()
    except Exception as error:
        print('ERROR: '+str(error),file=sys.stderr);raise SystemExit(1)
