#!/usr/bin/env python3
"""Strict original Hadoop source compilation only; never bootstrap or load a daemon."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import zipfile

INPUT = Path('/input')
WORK = Path('/work')
OUTPUT = Path('/owned-output')
JAVA = Path('/opt/java/openjdk/bin')
PREFIXES = tuple('org/apache/hadoop/hdfs/' + name for name in (
    'server/datanode/DataNode', 'server/datanode/DataXceiver',
    'server/datanode/DataXceiverServer', 'protocol/datatransfer/Receiver'))
commands = []


def check(value, message):
    if not value:
        raise RuntimeError(message)


def sha(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for data in iter(lambda: stream.read(65536), b''):
            value.update(data)
    return value.hexdigest()


def save(name, value):
    data = (json.dumps(value, indent=2) + '\n').encode()
    check(len(data) <= 1048576, 'metadata receipt exceeds1MiB')
    (WORK/name).write_bytes(data)


def files(root):
    result = {}
    total = 0
    for path in sorted(root.rglob('*')):
        check(not path.is_symlink(), 'artifact symlink refused')
        if path.is_file():
            info = path.stat()
            total += info.st_size
            check(len(result) < 1024 and info.st_size <= 8388608 and total <= 62914560,
                  'bounded artifact file/count/spool ceiling')
            result[str(path.relative_to(root))] = {
                'sha256': sha(path), 'bytes': info.st_size,
                'mode': oct(stat.S_IMODE(info.st_mode))}
    return result


def selected_class(name):
    return name.endswith('.class') and any(
        name == prefix + '.class' or name.startswith(prefix + '$') for prefix in PREFIXES)


def inventory(cohort):
    manifest_path = INPUT/'source-inventory.json'
    check(sha(manifest_path) == cohort['sourceInventorySha256'], 'source inventory identity differs')
    manifest = json.loads(manifest_path.read_text())
    check(manifest['fileCount'] == len(manifest['files']) == 30
          and manifest['upstreamPatch'] is None, 'exact original source inventory required')
    source = files(INPUT)
    check(sum(item['bytes'] for item in source.values()) <= 4194304, 'input exceeds4MiB')
    for item in manifest['files']:
        path = INPUT/item['path']
        data = path.read_bytes()
        check(item['upstreamGitMode'] == '100644' and item['mode'] == '0o644'
              and stat.S_IMODE(path.stat().st_mode) == 0o644
              and len(data) == item['bytes'] and sha(path) == item['sha256']
              and hashlib.sha1(b'blob '+str(len(data)).encode()+b'\0'+data).hexdigest() == item['gitBlobSha1'],
              'original source/blob/mode differs')
    compile_sources = manifest['pristineCompileSources']
    check(len(compile_sources) == 4 and len(set(compile_sources)) == 4
          and {Path(name).name for name in compile_sources}
          == {'DataNode.java', 'DataXceiver.java', 'DataXceiverServer.java', 'Receiver.java'},
          'exact four original compilation inputs required')
    tools = {}
    for name, expected in cohort['toolsSha256'].items():
        check(sha(Path(name)) == expected, 'pinned JDK compiler tool differs')
        tools[name] = expected
    check(sha(Path('/opt/java/openjdk/lib/modules')) == cohort['javaModulesSha256']
          and sha(Path('/opt/java/openjdk/release')) == cohort['javaReleaseSha256'],
          'installed module/release identity differs')
    classpath = cohort['classpath']
    check(len(classpath) == len(set(classpath)) == 328
          and set(classpath) == set(cohort['jarsSha256']), 'exact ordered328-JAR cohort required')
    jars, legal_entries, stock_classes = {}, {}, {}
    for name in classpath:
        path = Path(name)
        check(path.is_absolute() and path.is_file() and path.suffix == '.jar'
              and str(path).startswith('/opt/hadoop/share/hadoop/')
              and not any(char in name for char in ':*\n\r'), 'explicit JAR-only classpath required')
        check(sha(path) == cohort['jarsSha256'][name], 'pinned classpath JAR differs')
        jars[name] = cohort['jarsSha256'][name]
        with zipfile.ZipFile(path) as archive:
            entries = archive.infolist()
            check(len(entries) <= 65536 and len({entry.filename for entry in entries}) == len(entries),
                  'JAR entry count/uniqueness ceiling')
            notices = {}
            for entry in entries:
                if entry.is_dir():
                    continue
                if selected_class(entry.filename):
                    check(entry.filename not in stock_classes and entry.file_size <= 1048576,
                          'ambiguous or oversized stock class resource')
                    stock_classes[entry.filename] = {
                        'jar': name, 'bytes': entry.file_size,
                        'sha256': hashlib.sha256(archive.read(entry)).hexdigest()}
                if any(word in entry.filename.upper().split('/')[-1]
                       for word in ('LICENSE', 'NOTICE', 'COPYING')):
                    check(entry.file_size <= 2097152, 'bounded JAR legal entry required')
                    notices[entry.filename] = {'bytes': entry.file_size,
                        'sha256': hashlib.sha256(archive.read(entry)).hexdigest()}
            legal_entries[name] = notices
    check(all(prefix+'.class' in stock_classes for prefix in PREFIXES),
          'original top-level class resources absent')
    legal = {}
    for base in (Path('/opt/hadoop'), Path('/opt/java/openjdk/legal')):
        candidates = (list(base.rglob('*')) if base.name == 'legal' else
                      [*base.glob('LICENSE*'), *base.glob('NOTICE*'), *base.glob('licenses/*')])
        for path in sorted(candidates):
            if path.is_file():
                legal[str(path)] = {'sha256': sha(path), 'bytes': path.stat().st_size,
                    'mode': oct(stat.S_IMODE(path.lstat().st_mode)),
                    'symlink': os.readlink(path) if path.is_symlink() else None}
    for name in ('LICENSE.txt', 'NOTICE.txt'):
        check(sha(INPUT/'upstream/hadoop'/name) == sha(Path('/opt/hadoop')/name),
              'original Hadoop legal input differs from exact image')
    return {'sourceFiles': source, 'compileSources': compile_sources, 'toolsSha256': tools,
        'javaModulesSha256': cohort['javaModulesSha256'], 'javaReleaseSha256': cohort['javaReleaseSha256'],
        'classpath': classpath, 'jarsSha256': jars, 'jarLegalEntries': legal_entries,
        'distributionLegalFiles': legal, 'stockClassNameReferenceNotBinaryEquivalence': stock_classes}


def command(label, arguments, seconds):
    fact = {'label': label, 'arguments': arguments, 'started': False,
            'actualWaitReturned': False, 'timedOut': False, 'killSent': False}
    commands.append(fact)
    process = None
    stdout = WORK/(label+'.stdout')
    stderr = WORK/(label+'.stderr')
    try:
        with stdout.open('xb') as out, stderr.open('xb') as err:
            process = subprocess.Popen(arguments, stdin=subprocess.DEVNULL, stdout=out, stderr=err,
                cwd=WORK, env={'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'HOME': '/tmp/pristine-home'})
            fact.update(started=True, pid=process.pid)
            try:
                fact['exitCode'] = process.wait(timeout=seconds)
                fact['actualWaitReturned'] = True
            except subprocess.TimeoutExpired:
                fact['timedOut'] = True
                raise RuntimeError('owned compiler-tool deadline exceeded')
    finally:
        if process is not None:
            try:
                if process.poll() is None:
                    fact['killSent'] = True
                    process.kill()
            finally:
                fact['exitCode'] = process.wait(timeout=5)
                fact['actualWaitReturned'] = True
        for key, path in (('stdout', stdout), ('stderr', stderr)):
            if path.is_file():
                check(path.stat().st_size <= 1048576, 'raw compiler diagnostic exceeds1MiB')
                fact[key+'Bytes'] = path.stat().st_size
                fact[key+'Sha256'] = sha(path)
    return fact


record = {'scope': 'four exact original Hadoop classes; source/compiler control only',
    'passed': False, 'pristineCompilerSucceeded': False, 'upstreamWarningExceptionApplied': False,
    'failureIsFeatureRed': False, 'derivativeCompiled': False, 'hadoopBootstrapExecuted': False,
    'classInitializationProbeExecuted': False, 'authenticationExecuted': False, 'servicesStarted': False,
    'sourceVendorBinaryEquivalenceClaimed': False, 'commands': commands}
before = None
try:
    cohort = json.loads((INPUT/'pristine/cohort.json').read_text())
    Path('/tmp/pristine-home').mkdir(mode=0o700)
    empty_source = WORK/'empty-source'
    empty_source.mkdir()
    before = inventory(cohort)
    save('artifact-before.json', before)
    version = command('java-version', [str(JAVA/'java'), '-version'], 10)
    check(version['exitCode'] == 0, 'exact Java version command failed')
    expected_classes = set(before['stockClassNameReferenceNotBinaryEquivalence'])
    passes = {}
    for label in ('control-a', 'control-b'):
        destination = WORK/label
        destination.mkdir()
        arguments = [str(JAVA/'javac'), '-J-Xmx384m', '--release', '17', '-encoding', 'UTF-8',
            '-g:source,lines', '-proc:none', '-implicit:none', '-Xlint:all', '-Werror', '-Xmaxwarns', '1000',
            '-sourcepath', str(empty_source), '-classpath', ':'.join(before['classpath']),
            '-d', str(destination), *[str(INPUT/name) for name in before['compileSources']]]
        result = command(label+'-compile', arguments, 70)
        diagnostic = (WORK/(label+'-compile.stderr')).read_text()
        record.setdefault('originalDiagnostics', {})[label] = {
            'warningsObserved': len(re.findall(r': warning:', diagnostic)),
            'errorsObserved': len(re.findall(r': error:', diagnostic)),
            'rawStdoutSha256': result['stdoutSha256'], 'rawStderrSha256': result['stderrSha256'],
            'strictWarningsDenied': True, 'automaticWarningAllowance': False}
        record['lastCompileExitCode'] = result['exitCode']
        record['lastCompileArtifacts'] = files(destination)
        check(result['exitCode'] == 0 and result['stdoutBytes'] == 0 and result['stderrBytes'] == 0,
              'strict pristine compilation failed; preserve raw diagnostic prerequisite, not a feature RED')
        produced = files(destination)
        check(set(produced) == expected_classes and all(selected_class(name) for name in produced),
              'emitted class set differs from exact stock name inventory; source review required')
        passes[label] = produced
    check(passes['control-a'] == passes['control-b'], 'two pristine compiles differ')
    record['pristineCompilerSucceeded'] = True
    record['compiledClasses'] = passes['control-a']
    record['twoIndependentCompileOutputsEqual'] = True
    jar = WORK/'prisena-datanode-pristine-control.jar'
    packed = command('package-control', [str(JAVA/'jar'), '--create', '--file', str(jar),
        '--date=2026-10-27T00:00:00Z', '-C', str(WORK/'control-a'), '.',
        '-C', str(INPUT/'upstream/hadoop'), 'LICENSE.txt',
        '-C', str(INPUT/'upstream/hadoop'), 'NOTICE.txt'], 20)
    check(packed['exitCode'] == 0 and packed['stdoutBytes'] == packed['stderrBytes'] == 0,
          'control JAR packaging failed')
    with zipfile.ZipFile(jar) as archive:
        entries = {name: hashlib.sha256(archive.read(name)).hexdigest()
                   for name in archive.namelist() if not name.endswith('/')}
    check(set(entries) == expected_classes | {'META-INF/MANIFEST.MF', 'LICENSE.txt', 'NOTICE.txt'},
          'control JAR exact class/legal entries differ')
    record['controlJar'] = {'sha256': sha(jar), 'entries': entries}
    record['passed'] = True
except BaseException as error:
    record['failureType'] = type(error).__name__
    record['failure'] = str(error)
    record['passed'] = False
finally:
    try:
        after = inventory(json.loads((INPUT/'pristine/cohort.json').read_text()))
        save('artifact-after.json', after)
        record['sourceToolsJarsLegalBeforeAfterEqual'] = before is not None and before == after
        if not record['sourceToolsJarsLegalBeforeAfterEqual']:
            record['passed'] = False
    except BaseException as error:
        record['afterInventoryFailure'] = type(error).__name__ + ': ' + str(error)
        record['passed'] = False
    record['allOwnedCompilerToolsWaited'] = all(
        not item['started'] or item['actualWaitReturned'] for item in commands)
    if not record['allOwnedCompilerToolsWaited'] or any(item['killSent'] for item in commands):
        record['passed'] = False
    try:
        output = files(WORK)
        for name in output:
            target = OUTPUT/name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(WORK/name, target)
        check(all(sha(OUTPUT/name) == item['sha256'] for name, item in output.items()),
              'copied compiler output identity differs')
        record['spoolBytes'] = sum(item['bytes'] for item in output.values())
        record['spoolArtifacts'] = output
        record['copiedOutputBytesVerified'] = True
    except BaseException as error:
        record['outputCopyFailure'] = type(error).__name__ + ': ' + str(error)
        record['passed'] = False
    data = (json.dumps(record, indent=2)+'\n').encode()
    check(len(data) <= 1048576, 'result receipt exceeds1MiB')
    (OUTPUT/'result.json').write_bytes(data)
print(json.dumps({'passed': record['passed'], 'pristineCompilerSucceeded': record['pristineCompilerSucceeded'],
                  'failure': record.get('failure'), 'failureIsFeatureRed': False}))
sys.exit(0 if record['passed'] else 1)
