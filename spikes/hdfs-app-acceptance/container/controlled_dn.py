#!/usr/bin/env python3
"""Rebuild the controlled dual-listener DataNode for the `read` profile.

Runs inside the cached image only, with javac/jar from its Temurin 17.0.18+8.
Inputs are the already-reviewed spike sources staged by `acceptance.py` from
`spikes/hdfs-jdk-metadata/` and `spikes/hdfs-dn-coexistence/` (hash-checked
against their compile cohorts). The compiler flags are the producers' flags.

The gate is class identity: every produced class must equal, byte for byte,
the class recorded for the qualified normal H cohort
(`spikes/hdfs-dn-coexistence/integration/dual-listener/normal/cohort.json`,
`moduleBuild.jars` and `serverBuild.jars`). JAR bytes are reported but not
required to match, because entry order depends on directory traversal.

This is a fixture build, not a qualified producer run: it omits the producers'
A/B double compiles and exact warning-baseline comparisons, and grants no
server qualification beyond the class identity it checks.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import zipfile

JAVA = Path('/opt/java/openjdk/bin')
COMMON = ['-source', '17', '-target', '17', '--system', '/opt/java/openjdk']
LINT = ['-encoding', 'UTF-8', '-g:source,lines', '-proc:none', '-implicit:none', '-Xlint:all']
MODULE_SOURCES = {
    'java.security.jgss': 'sun/security/jgss/krb5/Krb5Context.java',
    'jdk.security.jgss': 'com/sun/security/jgss/InquireType.java',
}


class BuildError(Exception):
    pass


def check(condition, code):
    if not condition:
        raise BuildError(code)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def classes(root):
    return {p.relative_to(root).as_posix(): sha(p) for p in sorted(Path(root).rglob('*.class'))}


def run(label, arguments, logs, timeout=300):
    log = logs / (label + '.log')
    with open(log, 'wb') as out:
        result = subprocess.run(arguments, stdout=out, stderr=subprocess.STDOUT, timeout=timeout,
                                cwd='/tmp')
    return result.returncode, log.stat().st_size


def jar_entries(path):
    with zipfile.ZipFile(path) as archive:
        return {name: hashlib.sha256(archive.read(name)).hexdigest()
                for name in sorted(archive.namelist()) if not name.endswith('/')}


def package(label, stage, target, date, logs):
    code, _ = run('package-' + label, [str(JAVA / 'jar'), '--create', '--file', str(target),
                                       '--date=' + date, '-C', str(stage), '.'], logs, 60)
    check(code == 0, 'package-' + label)
    return {'sha256': sha(target), 'bytes': target.stat().st_size, 'entries': jar_entries(target)}


def stage_classes(stage, source_root, names):
    for name in names:
        target = stage / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source_root / name, target)


def within(name, prefixes):
    return name.endswith('.class') and any(name == p + '.class' or name.startswith(p + '$')
                                           for p in prefixes)


def build(input_dir, output, record):
    plan = json.loads((input_dir / 'plan.json').read_text())
    expected = plan['expected']
    hadoop = plan['classpath']
    logs = output / 'logs'
    logs.mkdir(parents=True)
    empty = output / 'empty-sourcepath'
    empty.mkdir()
    started = time.monotonic()

    def mark(name):
        record['timingsMillis'][name] = round((time.monotonic() - started) * 1000)

    # 1. Module overlays from the hash-checked metadata preparer.
    prepared = output / 'prepared'
    code, _ = run('prepare-source', ['/usr/bin/python3', '-I', '-B',
                                     str(input_dir / 'metadata' / 'prepare_source.py'),
                                     '--output', str(prepared)], logs, 60)
    check(code == 0, 'metadata-source-preparation')
    modules = output / 'modules'
    modules.mkdir()
    record['modules'] = {}
    for module, source in MODULE_SOURCES.items():
        root = prepared / 'modified' / module
        destination = output / 'module-classes' / module
        destination.mkdir(parents=True)
        lint = ['-Xmaxwarns', '1000'] if module == 'java.security.jgss' else ['-Werror']
        code, diagnostics = run('compile-' + module, [
            str(JAVA / 'javac'), '-J-Xmx384m', *COMMON, '-proc:none', '-implicit:none',
            '-encoding', 'UTF-8', '-g:source,lines', '-Xlint:all', *lint,
            '--patch-module', module + '=' + str(root), '-d', str(destination), str(root / source)], logs)
        check(code == 0, 'compile-' + module)
        jar = modules / (module + '-prototype.jar')
        packaged = package(module, destination, jar, '2026-10-27T00:00:00Z', logs)
        want = expected['modules'][module]
        record['modules'][module] = {
            'diagnosticBytes': diagnostics, 'jar': packaged['sha256'], 'bytes': packaged['bytes'],
            'entriesEqualQualified': packaged['entries'] == want['entries'],
            'jarBytesEqualQualified': packaged['sha256'] == want['sha256']}
        check(packaged['entries'] == want['entries'], 'module-classes-differ-' + module)
    mark('modules')

    overlays = []
    for module in MODULE_SOURCES:
        overlays += ['--patch-module', f'{module}={modules}/{module}-prototype.jar']

    # 2. The receiver's eight owned sources (receiver-only.jar keeps exactly their classes).
    receiver_classes = output / 'receiver-classes'
    receiver_classes.mkdir()
    code, diagnostics = run('compile-receiver', [
        str(JAVA / 'javac'), '-J-Xmx384m', *COMMON, '--add-modules', 'jdk.security.jgss',
        '--patch-module', f'jdk.security.jgss={modules}/jdk.security.jgss-prototype.jar', *LINT,
        '-Werror', '-Xmaxwarns', '1000', '-sourcepath', str(empty), '-classpath', ':'.join(hadoop),
        '-d', str(receiver_classes),
        *[str(input_dir / 'receiver' / name) for name in plan['receiverOwnedSources']]], logs)
    check(code == 0 and diagnostics == 0, 'compile-receiver-owned')
    server = output / 'server'
    server.mkdir()
    stage = output / 'receiver-only-stage'
    produced = classes(receiver_classes)
    stage_classes(stage, receiver_classes, produced)
    for name in ('LICENSE.txt', 'NOTICE.txt'):
        shutil.copyfile(input_dir / 'dual' / 'upstream' / 'hadoop' / name, stage / name)
    receiver_only = package('receiver-only', stage, server / 'receiver-only.jar', '2026-10-28T00:00:00Z', logs)
    want = expected['server']['receiver-only.jar']
    record['receiverOnly'] = {'jar': receiver_only['sha256'], 'bytes': receiver_only['bytes'],
                              'classes': len(produced),
                              'entriesEqualQualified': receiver_only['entries'] == want['entries'],
                              'jarBytesEqualQualified': receiver_only['sha256'] == want['sha256']}
    check(receiver_only['entries'] == want['entries'], 'receiver-only-entries-differ')
    mark('receiverOnly')

    # 3. The real lifecycle class, strict and dependency-free.
    lifecycle = output / 'lifecycle-classes'
    lifecycle.mkdir()
    code, diagnostics = run('compile-lifecycle', [
        str(JAVA / 'javac'), '-J-Xmx384m', *COMMON, *LINT, '-Werror', '-Xmaxwarns', '1000',
        '-sourcepath', str(empty), '-classpath', str(empty), '-d', str(lifecycle),
        str(input_dir / 'dual' / plan['lifecycleSource'])], logs)
    check(code == 0 and diagnostics == 0, 'compile-lifecycle')

    # 4. The joint derivative + owned compile with the paired module overlays.
    joint = output / 'joint-classes'
    joint.mkdir()
    code, diagnostics = run('compile-joint', [
        str(JAVA / 'javac'), '-J-Xmx384m', *COMMON, '--add-modules', 'jdk.security.jgss', *overlays,
        *LINT, '-Xmaxwarns', '1000', '-sourcepath', str(empty),
        '-classpath', ':'.join([str(server / 'receiver-only.jar'), str(lifecycle), *hadoop]),
        '-d', str(joint),
        *[str(input_dir / 'dual' / name) for name in plan['derivativeSources'] + plan['ownedSources']]], logs)
    check(code == 0, 'compile-joint')
    joint_classes = classes(joint)
    selected = [n for n in joint_classes
                if within(n, plan['classPrefixes']) or within(n, plan['ownedClassPrefixes'])]
    check(len(selected) == len(joint_classes), 'joint-unexpected-class-namespace')
    stage = output / 'dual-listener-stage'
    stage_classes(stage, joint, selected)
    stage_classes(stage, lifecycle, classes(lifecycle))
    for name in ('LICENSE.txt', 'NOTICE.txt'):
        shutil.copyfile(input_dir / 'dual' / 'upstream' / 'hadoop' / name, stage / name)
    dual = package('dual-listener', stage, server / 'dual-listener.jar', '2026-10-28T00:00:00Z', logs)
    want = expected['server']['dual-listener.jar']
    record['dualListener'] = {'jar': dual['sha256'], 'bytes': dual['bytes'], 'jointDiagnosticBytes': diagnostics,
                              'classes': sum(1 for n in dual['entries'] if n.endswith('.class')),
                              'entriesEqualQualified': dual['entries'] == want['entries'],
                              'jarBytesEqualQualified': dual['sha256'] == want['sha256']}
    check(dual['entries'] == want['entries'], 'dual-listener-entries-differ')
    mark('dualListener')
    record['passed'] = True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--input', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    args.output.mkdir(mode=0o700)
    record = {'schema': 'prisena-hdfs-acceptance-controlled-dn-build-v1', 'passed': False,
              'gate': 'every class equals the qualified normal H cohort class', 'timingsMillis': {}}
    try:
        build(args.input, args.output, record)
    except BaseException as error:  # noqa: BLE001 - the receipt records the failure code
        record['failure'] = error.args[0] if isinstance(error, BuildError) else type(error).__name__
    (args.output / 'build.json').write_text(json.dumps(record, indent=1, sort_keys=True) + '\n')
    print(json.dumps({'passed': record['passed']}))
    return 0 if record['passed'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
