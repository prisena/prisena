#!/usr/bin/env python3
"""One Maven process, one Java oracle, source/artifact/output provenance in /tmp."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parent
DEFAULT_JAVA = Path.home() / '.sdkman/candidates/java/17.0.12-oracle'
DEFAULT_MAVEN = Path.home() / '.sdkman/candidates/maven/3.9.11/bin/mvn'
REFERENCE_COMMIT = '3a5ffe7870697e2c2605e63413fb5ac5800aae7e'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def inventory(directory):
    result = []
    for path in sorted(directory.rglob('*')):
        if path.is_symlink():
            raise ValueError(f'symlink in inventory: {path}')
        if path.is_file():
            result.append({'path': path.relative_to(directory).as_posix(),
                           'bytes': path.stat().st_size, 'sha256': digest(path)})
    return result


def ocf_headers(directory):
    headers = []
    for path in sorted(directory.rglob('*')):
        if not path.is_file():
            continue
        with path.open('rb') as stream:
            data = stream.read(65536)
        if data[:4] != b'Obj\x01':
            continue
        position = 4
        def number():
            nonlocal position
            encoded = 0
            for shift in range(0, 70, 7):
                byte = data[position]
                position += 1
                encoded |= (byte & 127) << shift
                if not byte & 128:
                    return (encoded >> 1) ^ -(encoded & 1)
            raise ValueError('OCF header integer exceeds 10 bytes')
        def binary():
            nonlocal position
            length = number()
            if length < 0 or position + length > len(data):
                raise ValueError('OCF header exceeds finite inspection window')
            value = data[position:position + length]
            position += length
            return value
        values = {}
        count = number()
        entries = 0
        while count:
            if count < 0:
                count = -count
                number()  # Encoded map-block byte length.
            entries += count
            if entries > 128:
                raise ValueError('OCF header metadata entry bound')
            for _ in range(count):
                key = binary().decode('utf-8')
                value = binary()
                values[key] = value
            count = number()
        schema = values.get('avro.schema', b'')
        headers.append({'path': path.relative_to(directory).as_posix(),
                        'codec': values.get('avro.codec', b'null').decode('utf-8'),
                        'writerSchemaSha256': hashlib.sha256(schema).hexdigest(),
                        'headerMetadataBytes': position - 4})
    return headers


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path,
                        help='New directory; defaults to a fresh /tmp run directory')
    parser.add_argument('--offline', action='store_true', help='Maven cache only')
    parser.add_argument('--java-home', type=Path, default=DEFAULT_JAVA,
                        help='JDK directory; defaults to SDKMAN Oracle17.0.12 under the current home')
    parser.add_argument('--maven', type=Path, default=DEFAULT_MAVEN,
                        help='Maven executable; defaults to SDKMAN3.9.11 under the current home')
    args = parser.parse_args()
    java = args.java_home.expanduser().resolve(strict=True)
    maven = args.maven.expanduser().resolve(strict=True)
    if args.output:
        run = args.output.absolute()
        run.mkdir(parents=False, exist_ok=False)
    else:
        run = Path(tempfile.mkdtemp(prefix='prisena-paimon-java-writer-', dir='/tmp'))
    print(f'RUN_DIRECTORY={run}', flush=True)
    env = {k: v for k, v in os.environ.items() if not k.lower().endswith('_proxy')}
    env['JAVA_HOME'] = str(java)
    env['PATH'] = f'{java / "bin"}:{maven.parent}:{env.get("PATH", "")}'
    report = {
        'schemaVersion': 'prisena-independent-paimon-writer-v1',
        'scope': 'Independent official Java writer/oracle; no application or native acceptance',
        'referenceSource': {
            'repository': 'https://github.com/apache/paimon', 'tag': 'release-2.1.0',
            'commit': REFERENCE_COMMIT,
            'publishedArtifact': 'org.apache.paimon:paimon-bundle:2.1.0',
            'qualification': 'Reference source coordinate only; no source archive/signature or source-to-jar reproducibility verification'},
        'javaHome': str(java), 'maven': str(maven),
        'proxyVariablesRemoved': True, 'commands': [], 'status': 'running'}

    def execute(name, command, timeout=1200):
        log = run / f'{name}.log'
        item = {'name': name, 'argv': [str(x) for x in command], 'log': log.name}
        report['commands'].append(item)
        print(f'RUN {name}', flush=True)
        with log.open('w') as out:
            try:
                result = subprocess.run(command, cwd=ROOT, env=env, stdout=out,
                                        stderr=subprocess.STDOUT, timeout=timeout, check=False)
                item['exitCode'] = result.returncode
            except subprocess.TimeoutExpired:
                item['timedOutSeconds'] = timeout
                item['exitCode'] = 124
        for line in log.read_text(errors='replace').splitlines()[-25:]:
            print(line, flush=True)
        if item['exitCode']:
            raise RuntimeError(f'{name} failed with exit {item["exitCode"]}; see {log}')

    try:
        execute('java-version', [str(java / 'bin/java'), '-version'], 20)
        execute('maven-version', [str(maven), '-version'], 20)
        command = [str(maven), '-B', '-ntp', '-Dstyle.color=never', '-DskipTests',
                   '-Dmaven.wagon.http.retryHandler.count=1',
                   '-Daether.connector.connectTimeout=10000',
                   '-Daether.connector.requestTimeout=30000']
        if args.offline:
            command.append('--offline')
        command += ['org.apache.maven.plugins:maven-dependency-plugin:3.8.1:tree',
                    '-DoutputType=text', f'-DoutputFile={run / "dependency-tree.txt"}',
                    'org.apache.maven.plugins:maven-dependency-plugin:3.8.1:build-classpath',
                    f'-Dmdep.outputFile={run / "classpath.txt"}', 'compile']
        execute('maven-build', command)
        classpath = os.pathsep.join([str(ROOT / 'target/classes'),
                                   (run / 'classpath.txt').read_text().strip()])
        execute('java-oracle', [str(java / 'bin/java'), '-Xmx512m', '-cp', classpath,
                               'org.prisena.spike.PaimonFixtureMain', str(run / 'generated')])
        report['status'] = 'passed'
        report['tables'] = {name: str(run / 'generated/warehouse/fixture.db' / name)
                            for name in ('append', 'pk_mor', 'pk_dv')}
        # Tar headers are stable; upstream UUIDs/timestamps in original bytes are not rewritten.
        archive = run / 'official-java-tables.tar'
        with tarfile.open(archive, 'w', format=tarfile.PAX_FORMAT) as tar:
            generated = run / 'generated'
            for path in sorted(generated.rglob('*')):
                info = tar.gettarinfo(str(path), path.relative_to(generated).as_posix())
                info.uid = info.gid = 0
                info.uname = info.gname = ''
                info.mtime = 0
                info.mode = 0o755 if path.is_dir() else 0o644
                info.pax_headers = {}
                if path.is_file():
                    with path.open('rb') as stream:
                        tar.addfile(info, stream)
                else:
                    tar.addfile(info)
        report['archive'] = {'path': archive.name, 'sha256': digest(archive),
                             'bytes': archive.stat().st_size}
    except Exception as error:
        report['status'] = 'failed'
        report['failure'] = str(error)
        print(f'FAIL {error}', flush=True)
    finally:
        report['generatorSource'] = [entry for entry in inventory(ROOT)
                                     if not entry['path'].startswith(('target/', '__pycache__/'))]
        classpath_file = run / 'classpath.txt'
        if classpath_file.exists():
            artifacts = []
            for text in classpath_file.read_text().strip().split(os.pathsep):
                path = Path(text)
                if path.is_file():
                    artifacts.append({'path': str(path), 'bytes': path.stat().st_size,
                                      'sha256': digest(path)})
            report['runtimeArtifacts'] = artifacts
        generated = run / 'generated'
        if generated.exists():
            report['generatedFiles'] = inventory(generated)
            report['ocfHeaders'] = ocf_headers(generated)
        report['logFiles'] = [{'path': p.name, 'sha256': digest(p), 'bytes': p.stat().st_size}
                              for p in sorted(run.glob('*.log'))]
        (run / 'report.json').write_text(json.dumps(report, indent=2, ensure_ascii=False) + '\n')
        print(f'RESULT={report["status"]} REPORT={run / "report.json"}', flush=True)
    return 0 if report['status'] == 'passed' else 1


if __name__ == '__main__':
    sys.exit(main())
