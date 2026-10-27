#!/usr/bin/env python3
"""Replay bounded public Java Bitmap32 vectors in a fresh /tmp directory.

No download, Maven, Cargo, target, table writer or repository-output operation.
All 84 original standard/PK files are immutable fences, never producer inputs.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import selectors
import stat
import subprocess
import sys
import tempfile
import time
import zipfile
import zlib

ROOT = Path(__file__).resolve().parent.parent
REFERENCE = ROOT / 'test-data/paimon-dv-bitmap32-v1'
SOURCE = REFERENCE / 'PaimonDvBitmap32Observer.java'
DEFAULT_JAVA = Path.home() / '.sdkman/candidates/java/17.0.12-oracle'
CLASS_NAME = 'org.prisena.reference.PaimonDvBitmap32Observer'
IMMUTABLE_MANIFEST_SHA = '9bb2264a05b6d306357985498b9bf180be44244e02cdd4f5fcb6546115b91141'
FORMAT_IDENTITY_SHA = '472954e2f7af0d0773abdbb32b3f1a2b9746f0156aa89d6e8c5afadcba43016c'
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


def sha(data):
    return hashlib.sha256(data).hexdigest()


def canonical_relative(value):
    path = PurePosixPath(value)
    if (path.is_absolute() or not path.parts or path.as_posix() != value
            or any(part in ('.', '..') or '\\' in part for part in path.parts)
            or any(len(part.encode()) > 255 for part in path.parts)):
        raise ValueError('noncanonical reference path')
    return path


def read_relative(root, relative, maximum):
    """No-follow descriptor-relative read; never writes the delivered inputs."""
    parts = canonical_relative(relative).parts
    descriptor = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        for part in parts[:-1]:
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW,
                            dir_fd=descriptor)
            os.close(descriptor)
            descriptor = child
        source = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=descriptor)
        try:
            before = os.fstat(source)
            if (not stat.S_ISREG(before.st_mode) or before.st_nlink != 1
                    or before.st_size > maximum):
                raise ValueError('bounded ordinary, singly linked reference file required')
            chunks = bytearray()
            while True:
                block = os.read(source, min(16384, maximum + 1 - len(chunks)))
                if not block:
                    break
                chunks.extend(block)
                if len(chunks) > maximum:
                    raise ValueError('reference bytes exceeded bound')
            after = os.fstat(source)
            if ((before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns)
                    != (after.st_dev, after.st_ino, after.st_size, after.st_mtime_ns)
                    or len(chunks) != before.st_size):
                raise ValueError('reference changed during read')
            return bytes(chunks)
        finally:
            os.close(source)
    finally:
        os.close(descriptor)


def write_new(path, data):
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(descriptor, 'wb') as stream:
        stream.write(data)


def write_json(path, value):
    write_new(path, (json.dumps(value, ensure_ascii=False, indent=2) + '\n').encode())


def new_output(requested):
    if requested is None:
        return Path(tempfile.mkdtemp(prefix='prisena-paimon-dv-bitmap32-oracle-', dir='/tmp')).resolve()
    requested = requested.expanduser().absolute()
    if '..' in requested.parts:
        raise ValueError('output must have normal components')
    parent = requested.parent.resolve(strict=True)
    temporary = Path('/tmp').resolve(strict=True)
    if (not parent.is_relative_to(temporary) or parent.is_relative_to(ROOT)
            or ROOT.is_relative_to(parent / requested.name)):
        raise ValueError('output must be a new /tmp directory outside the repository')
    result = parent / requested.name
    result.mkdir(mode=0o700, exist_ok=False)
    return result


def execute(run, name, command, environment, timeout=60):
    """Bound the child's combined output before writing, without a shell."""
    log = run / (name + '.log')
    process = subprocess.Popen([str(x) for x in command], cwd=run, env=environment,
                               stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT)
    selector = selectors.DefaultSelector()
    selector.register(process.stdout, selectors.EVENT_READ)
    output = bytearray()
    started = time.monotonic()
    try:
        while selector.get_map():
            if time.monotonic() - started > timeout:
                raise TimeoutError(name + ' timed out')
            for key, _ in selector.select(0.1):
                block = os.read(key.fileobj.fileno(), min(16384, 1024 * 1024 + 1 - len(output)))
                if not block:
                    selector.unregister(key.fileobj)
                    continue
                output.extend(block)
                if len(output) > 1024 * 1024:
                    raise ValueError(name + ' log bound')
        code = process.wait(timeout=5)
    except BaseException:
        process.kill()
        process.wait()
        raise
    finally:
        selector.close()
        process.stdout.close()
        write_new(log, bytes(output))
    result = {'name': name, 'argv': [str(x) for x in command], 'exitCode': code,
              'log': log.name, 'logBytes': len(output), 'logSha256': sha(output)}
    if code:
        raise RuntimeError(name + ' failed; see ' + str(log))
    return result, output.decode('utf-8', errors='replace')


def immutable_state():
    manifest = read_relative(REFERENCE, 'immutable-inputs.json', 64 * 1024)
    if sha(manifest) != IMMUTABLE_MANIFEST_SHA:
        raise ValueError('immutable 84-file fence declaration differs')
    files = json.loads(manifest)['files']
    if len(files) != 84:
        raise ValueError('expected exactly 84 immutable original files')
    result = {}
    for item in files:
        relative = item['path']
        if (relative in result or not relative.startswith(('test-data/paimon-standard-v1/', 'test-data/paimon-pk-oracle-v1/'))):
            raise ValueError('unexpected immutable input member')
        data = read_relative(ROOT, relative, 256 * 1024)
        if len(data) != item['bytes'] or sha(data) != item['sha256']:
            raise ValueError('immutable original input differs: ' + relative)
        result[relative] = {'bytes': len(data), 'sha256': sha(data)}
    # The expected immutable members are exact; refuse newly introduced members too.
    actual = set()
    visits = 0
    for name in ('paimon-standard-v1', 'paimon-pk-oracle-v1'):
        base = ROOT / 'test-data' / name
        def visit(directory, depth):
            nonlocal visits
            if depth > 6:
                raise ValueError('immutable input directory depth')
            with os.scandir(directory) as entries:
                for entry in entries:
                    visits += 1
                    if visits > 256:
                        raise ValueError('immutable input entry bound')
                    if entry.is_symlink():
                        raise ValueError('immutable input link')
                    if entry.is_dir(follow_symlinks=False):
                        visit(Path(directory) / entry.name, depth + 1)
                    elif entry.is_file(follow_symlinks=False):
                        if len(actual) >= 84:
                            raise ValueError('immutable input count bound')
                        actual.add((Path(directory) / entry.name).relative_to(ROOT).as_posix())
                    else:
                        raise ValueError('special immutable input refused')
        visit(base, 0)
    if actual != set(result):
        raise ValueError('immutable original member set differs')
    return result


def reference_sources(source_cache):
    identity_raw = read_relative(REFERENCE, 'format-reference/identity.json', 16 * 1024)
    if sha(identity_raw) != FORMAT_IDENTITY_SHA:
        raise ValueError('frozen format-reference identity differs')
    identity = json.loads(identity_raw)
    if (identity['commit'] != 'e1b736158c29d077f37bd8a969bcc78995f59377'
            or identity['scope'] != 'format reference only; no application dependency selection'
            or [x['path'] for x in identity['files']] != ['README.md', 'LICENSE']):
        raise ValueError('expected format reference only, exact frozen commit and files')
    result = {}
    for item in identity['files']:
        data = read_relative(REFERENCE, 'format-reference/' + item['path'], 32 * 1024)
        blob = hashlib.sha1(('blob ' + str(len(data)) + '\0').encode() + data).hexdigest()
        if len(data) != item['bytes'] or sha(data) != item['sha256'] or blob != item['gitBlobSha1']:
            raise ValueError('frozen portable format source differs')
        result[item['path']] = {'bytes': len(data), 'sha256': sha(data), 'gitBlobSha1': blob}
    verified = 0
    if source_cache:
        original = json.loads(read_relative(ROOT, 'test-data/paimon-pk-oracle-v1/source-identity.json', 128 * 1024))
        if len(original['files']) != 48 or original['commit'] != '3a5ffe7870697e2c2605e63413fb5ac5800aae7e':
            raise ValueError('expected exact existing Paimon source inventory')
        for item in original['files']:
            data = read_relative(source_cache, item['path'], 600 * 1024)
            blob = hashlib.sha1(('blob ' + str(len(data)) + '\0').encode() + data).hexdigest()
            if len(data) != item['bytes'] or sha(data) != item['sha256'] or blob != item['gitBlobSha1']:
                raise ValueError('official Paimon source differs: ' + item['path'])
            verified += 1
    return result, verified


def source_state():
    paths = ['scripts/paimon-dv-bitmap32-oracle.py', SOURCE.relative_to(ROOT).as_posix(),
             (REFERENCE / 'immutable-inputs.json').relative_to(ROOT).as_posix()]
    paths += [(REFERENCE / 'format-reference' / name).relative_to(ROOT).as_posix()
              for name in ('README.md', 'LICENSE', 'identity.json')]
    return {name: sha(read_relative(ROOT, name, 128 * 1024)) for name in paths}


def comparable(value):
    return {k: v for k, v in value.items() if k not in ('loadedObserverClassSha256', 'javaRuntime')}


def validate(oracle):
    expected = [
        ('empty', [], 0), ('array4096', ['array'], 4096),
        ('bitset4097', ['bitset'], 4097), ('fullbitset65536', ['bitset'], 65536),
        ('one-run-optimized', ['run'], 9900),
        ('three-run-containers-no-offsets', ['run'] * 3, 300),
        ('four-run-containers-offsets', ['run'] * 4, 400),
        ('mixed-array-bitset-run', ['array', 'bitset', 'run'], 14000),
        ('signed-high-key', ['array'], 3), ('physical-row-bound-edge', ['array'], 1),
        ('synthetic-adjacent-runs', ['run'], 10)]
    if (oracle['schemaVersion'] != 'prisena-paimon-dv-bitmap32-reference-oracle-v1'
            or len(oracle['variants']) != len(expected)):
        raise ValueError('finite variant report shape')
    for variant, (name, kinds, cardinality) in zip(oracle['variants'], expected, strict=True):
        if (variant['id'] != name or variant['cardinality'] != cardinality
                or variant['roaringLayout']['containerKinds'] != kinds):
            raise ValueError('actual literal variant differs: ' + name)
        frame = bytes.fromhex(variant['storedFrameHex'])
        body = int.from_bytes(frame[:4], 'big', signed=True)
        if (body != variant['declaredBodyLength'] or len(frame) != body + 8
                or len(frame) != variant['storedFrameBytes'] or frame[4:8].hex() != '5e43f2d0'
                or frame[8:-4].hex() != variant['roaringHex']
                or zlib.crc32(frame[4:-4]) != variant['crc32Unsigned']
                or int.from_bytes(frame[-4:], 'big') != variant['crc32Unsigned']):
            raise ValueError('actual frame/body/CRC facts differ: ' + name)
        if (variant['probes'] != variant['portableDeserialize']['probes']
                or variant['probes'] != variant['candidateFrameRead']['probes']
                or variant['candidateFrameRead']['cardinality'] != cardinality
                or not variant['candidateFrameRead']['inputFullyConsumed']):
            raise ValueError('raw portable/candidate public decode facts differ')
        if variant['probes'] != variant['publicRoundtrip']['probes']:
            raise ValueError('public roundtrip probes differ')
        if any(p['ordinal'] < 0 or p['ordinal'] >= variant['physicalRows'] for p in variant['probes']):
            raise ValueError('finite membership probes must be within physical rows')
        if variant['physicalRowBoundary']['ordinal'] != variant['physicalRows']:
            raise ValueError('physical boundary fact differs')
        if name == 'synthetic-adjacent-runs':
            if variant['origin'] != 'synthetic-portable-roaring':
                raise ValueError('synthetic form must be explicitly labelled')
        elif variant['origin'] != 'java-public-roaring':
            raise ValueError('actual Java producer label required')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, help='New directory strictly under /tmp')
    parser.add_argument('--java-home', type=Path, default=DEFAULT_JAVA)
    parser.add_argument('--maven-cache', type=Path, default=Path.home() / '.m2/repository')
    parser.add_argument('--source-cache', type=Path, help='Optional exact existing 48-file Paimon source root; verified, never executed')
    parser.add_argument('--check', action='store_true', help='Compare actual Java report with reviewed tracked golden')
    args = parser.parse_args()
    before = immutable_state()
    sources_before = source_state()
    format_sources, source_count = reference_sources(args.source_cache)
    provenance = json.loads(read_relative(ROOT, 'test-data/paimon-pk-oracle-v1/PROVENANCE.json', 128 * 1024))
    artifacts = {item['file']: item for item in provenance['runtimeJars']}
    jars = []
    jar_identities = []
    cache = args.maven_cache.expanduser().absolute()
    for coordinate in COORDINATES:
        data = read_relative(cache, coordinate, 64 * 1024 * 1024)
        expected = artifacts[Path(coordinate).name]
        if len(data) != expected['bytes'] or sha(data) != expected['sha256']:
            raise ValueError('exact existing JAR identity differs: ' + Path(coordinate).name)
        jars.append(cache / coordinate)
        jar_identities.append({'file': Path(coordinate).name, 'bytes': len(data), 'sha256': sha(data)})
    java = args.java_home.expanduser().resolve(strict=True)
    executables = {}
    for name in ('java', 'javac'):
        path = (java / 'bin' / name).resolve(strict=True)
        data = read_relative(path.parent, path.name, 2 * 1024 * 1024)
        executables[name] = {'bytes': len(data), 'sha256': sha(data)}
    source_bytes = read_relative(REFERENCE, SOURCE.name, 128 * 1024)
    run = new_output(args.output)
    print('RUN_DIRECTORY=' + str(run), flush=True)
    removed = ('JAVA_TOOL_OPTIONS', '_JAVA_OPTIONS', 'JDK_JAVA_OPTIONS', 'JDK_JAVAC_OPTIONS', 'CLASSPATH')
    environment = {k: v for k, v in os.environ.items() if not k.lower().endswith('_proxy') and k not in removed}
    report = {'schemaVersion': 'prisena-paimon-dv-bitmap32-oracle-run-v1', 'status': 'running',
              'scope': 'Reference Java observations only; no native, dependency, P/W or rows qualification',
              'commands': [], 'sourcesBefore': sources_before, 'immutableFilesBefore': before,
              'formatReferenceFiles': format_sources, 'officialPaimonSourceFilesVerified': source_count,
              'runtimeJars': jar_identities, 'jdkExecutables': executables,
              'ambientJavaVariablesRemoved': list(removed)}
    try:
        for name in ('java', 'javac'):
            item, output = execute(run, name + '-version', [java / 'bin' / name, '-version'], environment, 20)
            report['commands'].append(item)
            if not (('version "17.' in output) if name == 'java' else output.startswith('javac 17.')):
                raise ValueError('this reference observer requires Java17')
        classes = run / 'classes'; classes.mkdir(mode=0o700)
        copied = run / SOURCE.name; write_new(copied, source_bytes)
        classpath = os.pathsep.join(str(path) for path in jars)
        item, _ = execute(run, 'javac', [java / 'bin/javac', '-g:none', '--release', '17', '-encoding', 'UTF-8',
                          '-cp', classpath, '-d', classes, copied], environment)
        report['commands'].append(item)
        runtime_classpath = str(classes) + os.pathsep + classpath
        write_new(run / 'classpath.txt', runtime_classpath.encode())
        item, _ = execute(run, 'observe', [java / 'bin/java', '-Xmx256m', '-Dfile.encoding=UTF-8',
                          '-cp', runtime_classpath, CLASS_NAME, run / 'oracle.json', copied], environment)
        report['commands'].append(item)
        raw = read_relative(run, 'oracle.json', 1024 * 1024)
        oracle = json.loads(raw); validate(oracle)
        if oracle['observerSourceSha256'] != sha(source_bytes) or oracle['runtimeJars'] != jar_identities:
            raise ValueError('actual loaded source/JAR identities differ')
        main_class = CLASS_NAME.replace('.', '/') + '.class'
        if sha(read_relative(classes, main_class, 128 * 1024)) != oracle['loadedObserverClassSha256']:
            raise ValueError('actual loaded observer class differs')
        with zipfile.ZipFile(jars[0]) as bundle:
            for name, digest in oracle['apiClassSha256'].items():
                info = bundle.getinfo(name.replace('.', '/') + '.class')
                if info.file_size > 512 * 1024 or sha(bundle.read(info)) != digest:
                    raise ValueError('actual loaded API class differs from exact bundle entry')
        report['compiledObserverClasses'] = []
        for path in sorted(classes.rglob('*.class')):
            data = read_relative(classes, path.relative_to(classes).as_posix(), 128 * 1024)
            if len(report['compiledObserverClasses']) >= 4:
                raise ValueError('compiled observer class count bound')
            report['compiledObserverClasses'].append({'path': path.relative_to(classes).as_posix(), 'bytes': len(data), 'sha256': sha(data)})
        if args.check:
            golden_raw = read_relative(REFERENCE, 'oracle.json', 1024 * 1024)
            if comparable(oracle) != comparable(json.loads(golden_raw)):
                raise ValueError('actual public Java observations differ from golden')
            report['goldenComparison'] = {'status': 'matched-reference-facts', 'byteIdentical': raw == golden_raw,
                                         'excludedIdentityFields': ['loadedObserverClassSha256', 'javaRuntime']}
        else:
            report['goldenComparison'] = {'status': 'not-requested'}
        for coordinate, expected in zip(COORDINATES, jar_identities, strict=True):
            data = read_relative(cache, coordinate, 64 * 1024 * 1024)
            if len(data) != expected['bytes'] or sha(data) != expected['sha256']:
                raise ValueError('runtime JAR changed during replay')
        after = immutable_state(); sources_after = source_state()
        if before != after or sources_before != sources_after or reference_sources(args.source_cache)[0] != format_sources:
            raise ValueError('original inputs or observer/reference sources changed during replay')
        report.update(status='passed-reference-observations', oracleBytes=len(raw), oracleSha256=sha(raw),
                      immutableFilesAfter=after, immutableOriginalFilesUnchanged=84, sourcesAfter=sources_after,
                      actualNineRuntimeJarsAndSevenLoadedApiClassHashesVerified=True)
    except Exception as error:
        report.update(status='failed', failure=str(error)); raise
    finally:
        write_json(run / 'verification.json', report)
    print('PASS: 11 finite Bitmap32 variants; 84 original files unchanged', flush=True)


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        print('ERROR: ' + str(error), file=sys.stderr)
        raise SystemExit(1)
