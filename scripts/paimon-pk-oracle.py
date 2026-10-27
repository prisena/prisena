#!/usr/bin/env python3
"""Replay finite official Java PK observations; write only a new /tmp directory.

No Maven, Cargo, target, download, table writer or application runtime is used.
The input corpus and published runtime are immutable reference inputs, not
application source/payment authority. Golden comparison is a replay regression,
not an independent Rust reader or native Query qualification.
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

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / 'test-data/paimon-standard-v1'
REFERENCE = ROOT / 'test-data/paimon-pk-oracle-v1'
SOURCE = ROOT / 'spikes/paimon-reintroduction/java-writer/src/main/java/org/prisena/spike/PaimonPkOracleObserver.java'
DEFAULT_JAVA = Path.home() / '.sdkman/candidates/java/17.0.12-oracle'
PROVENANCE_SHA = '8612b72a722574bf53d925e2e041efc375eb06df883b928c0ff5d151268f2cd8'
INVENTORY_SHA = '85cd760b18a076cb28d562a63da062563cb5a16a64a4f8ead99a3f8362df7c0b'
TABLES = ('append', 'pk_mor', 'pk_dv')
CLASS_NAME = 'org.prisena.spike.PaimonPkOracleObserver'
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


def table_paths():
    """Enumerate only the three known reference tables, with count before growth."""
    observed = set()
    visits = 0

    def visit(directory, prefix, depth):
        nonlocal visits
        if depth > 4:
            raise ValueError('reference directory depth')
        with os.scandir(directory) as entries:
            for entry in entries:
                visits += 1
                if visits > 256 or entry.is_symlink():
                    raise ValueError('reference entry/link bound')
                relative = prefix + '/' + entry.name
                canonical_relative(relative)
                if entry.is_dir(follow_symlinks=False):
                    visit(Path(directory) / entry.name, relative, depth + 1)
                elif entry.is_file(follow_symlinks=False):
                    if len(observed) >= 77:
                        raise ValueError('unexpected reference file count')
                    observed.add(relative)
                else:
                    raise ValueError('special reference file refused')

    for name in TABLES:
        directory = CORPUS / name
        if directory.is_symlink() or not directory.is_dir():
            raise ValueError('reference table directory required')
        visit(directory, name, 1)
    return observed


def fixture_state():
    inventory = read_relative(CORPUS, 'inventory.json', 128 * 1024)
    provenance = read_relative(CORPUS, 'PROVENANCE.json', 128 * 1024)
    if sha(inventory) != INVENTORY_SHA or sha(provenance) != PROVENANCE_SHA:
        raise ValueError('immutable current fixture provenance/inventory differs')
    declarations = json.loads(inventory)
    files = declarations['files']
    if len(files) != 77:
        raise ValueError('expected 77 reference table files')
    result = {}
    for item in files:
        relative = item['path']
        if canonical_relative(relative).parts[0] not in TABLES or relative in result:
            raise ValueError('unexpected/duplicate reference path')
        data = read_relative(CORPUS, relative, 64 * 1024)
        digest = sha(data)
        if len(data) != item['bytes'] or digest != item['sha256']:
            raise ValueError('reference fixture hash differs: ' + relative)
        result[relative] = {'bytes': len(data), 'sha256': digest}
    if (set(result) != table_paths() or sum(x['bytes'] for x in result.values()) != 88880):
        raise ValueError('complete frozen table corpus differs')
    return result, json.loads(provenance)


def write_new(path, data):
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(descriptor, 'wb') as stream:
        stream.write(data)


def write_json(path, value):
    write_new(path, (json.dumps(value, ensure_ascii=False, indent=2) + '\n').encode())


def new_output(requested):
    if requested is None:
        return Path(tempfile.mkdtemp(prefix='prisena-paimon-pk-oracle-', dir='/tmp')).resolve()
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


def validate_observations(oracle):
    if (oracle['schemaVersion'] != 'prisena-paimon-pk-reference-oracle-v1'
            or len(oracle['physicalFiles']) != 8 or len(oracle['deletionVectors']) != 2
            or len(oracle['officialSortMergeCases']) != 32):
        raise ValueError('finite observation shape differs')
    if sum(len(f['rows']) for f in oracle['physicalFiles']) != 14:
        raise ValueError('expected 14 physical rows')
    for item in oracle['physicalFiles']:
        if [(f['name'], f['id']) for f in item['fields'][:3]] != [
                ('_KEY_id', 1073741823), ('_SEQUENCE_NUMBER', 2147483646), ('_VALUE_KIND', 2147483645)]:
            raise ValueError('actual PK hidden identity differs')
        if item['fields'][2]['logical'] != 'INTEGER(8,true)':
            raise ValueError('hidden TINYINT annotation differs')
    ambiguous = []
    for case in oracle['officialSortMergeCases']:
        if len(case['inputReaders']) != 2 or len(case['resultBeforeDropDelete']) != 1:
            raise ValueError('finite sort group shape')
        if case['case'] == 'equal-seq-add-add-different-values':
            if case['finiteProfileDisposition'] != 'UnsupportedAmbiguousEqualSequence':
                raise ValueError('ambiguous add ties must explicitly refuse the finite profile')
            ambiguous.append(case['resultBeforeDropDelete'][0]['payload'])
    if len(ambiguous) != 4 or set(ambiguous) != {'A', 'B'}:
        raise ValueError('official ambiguity observation differs')
    for item, positions in zip(oracle['deletionVectors'], ([1], [1, 2]), strict=True):
        if (item['fullStoredSpanBytes'] != item['declaredLength'] + 8
                or item['fullStoredSpanEndExclusive'] != item['bytes']
                or item['officialDeletedPhysicalFileOrdinals'] != positions
                or item['crc32StoredUnsigned'] != item['crc32ObservedUnsigned']):
            raise ValueError('actual Bitmap32 span/cardinality/CRC observation differs')


def comparable(oracle):
    # A different JDK17 can compile different observer bytes. Keep that actual
    # class/runtime identity in the report; reference facts and source/JAR/API
    # identities still all have to match the golden exactly.
    return {k: v for k, v in oracle.items() if k not in ('loadedObserverClassSha256', 'javaRuntime')}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, help='New directory strictly under /tmp')
    parser.add_argument('--java-home', type=Path, default=DEFAULT_JAVA)
    parser.add_argument('--maven-cache', type=Path, default=Path.home() / '.m2/repository')
    parser.add_argument('--source-cache', type=Path, help='Optional existing exact Java source root; verified, never executed')
    parser.add_argument('--check', action='store_true', help='Compare actual reference observations with the tracked golden')
    args = parser.parse_args()
    before, provenance = fixture_state()
    runner_bytes = read_relative(ROOT, 'scripts/paimon-pk-oracle.py', 128 * 1024)
    source_bytes = read_relative(ROOT, SOURCE.relative_to(ROOT).as_posix(), 128 * 1024)
    identity_bytes = read_relative(ROOT, (REFERENCE / 'source-identity.json').relative_to(ROOT).as_posix(), 128 * 1024)
    identity = json.loads(identity_bytes)
    if identity['commit'] != '3a5ffe7870697e2c2605e63413fb5ac5800aae7e' or len(identity['files']) != 48:
        raise ValueError('expected finite immutable official source identities')
    verified_sources = 0
    if args.source_cache:
        cache = args.source_cache.expanduser().absolute()
        for item in identity['files']:
            data = read_relative(cache, item['path'], 600 * 1024)
            blob = hashlib.sha1(('blob ' + str(len(data)) + '\0').encode() + data).hexdigest()
            if len(data) != item['bytes'] or sha(data) != item['sha256'] or blob != item['gitBlobSha1']:
                raise ValueError('official source blob differs: ' + item['path'])
            verified_sources += 1
    artifacts = {item['file']: item for item in provenance['writerRuntime']['runtimeArtifacts']}
    cache = args.maven_cache.expanduser().absolute()
    jars = []
    for coordinate in COORDINATES:
        data = read_relative(cache, coordinate, 64 * 1024 * 1024)
        expected = artifacts[Path(coordinate).name]
        if len(data) != expected['bytes'] or sha(data) != expected['sha256']:
            raise ValueError('pinned runtime artifact differs: ' + Path(coordinate).name)
        jars.append(cache / coordinate)
    java = args.java_home.expanduser().resolve(strict=True)
    if not (java / 'bin/java').is_file() or not (java / 'bin/javac').is_file():
        raise ValueError('JDK17 with java and javac required')
    run = new_output(args.output)
    print('RUN_DIRECTORY=' + str(run), flush=True)
    environment = {k: v for k, v in os.environ.items() if not k.lower().endswith('_proxy')
                   and k not in ('JAVA_TOOL_OPTIONS', '_JAVA_OPTIONS', 'JDK_JAVA_OPTIONS', 'JDK_JAVAC_OPTIONS', 'CLASSPATH')}
    report = {'schemaVersion': 'prisena-paimon-pk-oracle-run-v1', 'status': 'running',
              'scope': 'Reference observation replay only; no application/INT8/source/native/PW/row qualification',
              'commands': [], 'observerSourceSha256': sha(source_bytes),
              'runnerSourceSha256': sha(runner_bytes),
              'sourceIdentitySha256': sha(identity_bytes), 'officialSourceFilesVerified': verified_sources,
              'fixtureFilesBefore': before}
    try:
        for name, executable in [('java-version', 'java'), ('javac-version', 'javac')]:
            item, output = execute(run, name, [java / ('bin/' + executable), '-version'], environment, 20)
            report['commands'].append(item)
            valid_version = ('version "17.' in output) if executable == 'java' else output.startswith('javac 17.')
            if not valid_version:
                raise ValueError('this reference replay requires Java17')
        classes = run / 'classes'
        classes.mkdir(mode=0o700)
        copied = run / 'PaimonPkOracleObserver.java'
        write_new(copied, source_bytes)
        classpath = os.pathsep.join(str(path) for path in jars)
        item, _ = execute(run, 'javac', [java / 'bin/javac', '-g:none', '--release', '17',
                          '-encoding', 'UTF-8', '-cp', classpath, '-d', classes, copied], environment)
        report['commands'].append(item)
        runtime_classpath = str(classes) + os.pathsep + classpath
        write_new(run / 'classpath.txt', runtime_classpath.encode())
        item, _ = execute(run, 'observe', [java / 'bin/java', '-Xmx512m', '-Dfile.encoding=UTF-8',
                          '-cp', runtime_classpath, CLASS_NAME, CORPUS, run / 'oracle.json', copied], environment)
        report['commands'].append(item)
        raw = read_relative(run, 'oracle.json', 256 * 1024)
        oracle = json.loads(raw)
        validate_observations(oracle)
        if oracle['observerSourceSha256'] != sha(source_bytes):
            raise ValueError('loaded observer source identity differs')
        main_class = classes / (CLASS_NAME.replace('.', '/') + '.class')
        if sha(main_class.read_bytes()) != oracle['loadedObserverClassSha256']:
            raise ValueError('loaded observer main class identity differs')
        with zipfile.ZipFile(jars[0]) as bundle:
            for name, digest in oracle['apiClassSha256'].items():
                if sha(bundle.read(name.replace('.', '/') + '.class')) != digest:
                    raise ValueError('loaded API class differs from actual pinned bundle')
        report['compiledObserverClasses'] = []
        for path in sorted(classes.rglob('*.class')):
            data = path.read_bytes()
            if len(report['compiledObserverClasses']) >= 8 or len(data) > 128 * 1024:
                raise ValueError('finite observer class inventory')
            report['compiledObserverClasses'].append({'path': path.relative_to(classes).as_posix(),
                                                     'bytes': len(data), 'sha256': sha(data)})
        if args.check:
            golden = json.loads(read_relative(REFERENCE, 'oracle.json', 256 * 1024))
            if comparable(oracle) != comparable(golden):
                raise ValueError('actual official observations differ from the golden')
            report['goldenComparison'] = {'status': 'matched-reference-facts',
                                         'byteIdentical': raw == (REFERENCE / 'oracle.json').read_bytes(),
                                         'excludedIdentityFields': ['loadedObserverClassSha256', 'javaRuntime']}
        else:
            report['goldenComparison'] = {'status': 'not-requested'}
        after, _ = fixture_state()
        if (before != after or source_bytes != read_relative(ROOT, SOURCE.relative_to(ROOT).as_posix(), 128 * 1024)
                or runner_bytes != read_relative(ROOT, 'scripts/paimon-pk-oracle.py', 128 * 1024)
                or identity_bytes != read_relative(ROOT, (REFERENCE / 'source-identity.json').relative_to(ROOT).as_posix(), 128 * 1024)):
            raise ValueError('fixture, source identities or observer/runner source changed during replay')
        report.update(status='passed-reference-observations', oracleBytes=len(raw), oracleSha256=sha(raw),
                      fixtureFilesUnchanged=77, fixtureBytesUnchanged=88880,
                      actualNineRuntimeJarsAndLoadedApiZipHashesVerified=True)
    except Exception as error:
        report.update(status='failed', failure=str(error))
        raise
    finally:
        write_json(run / 'verification.json', report)
    print('PASS reference observations: 8 files/14 rows, 2 DV frames, 32 sort cases', flush=True)


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        print('ERROR: ' + str(error), file=sys.stderr)
        raise SystemExit(1)
