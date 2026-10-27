#!/usr/bin/env python3
"""Snapshot/compile finite non-acquiring owner consumers against frozen MIT libs."""
import argparse
import datetime
import hashlib
import json
import os
import pathlib
import stat
import subprocess
import sys

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
FACTORY = HERE.parent / 'memory-factory'
PROFILE = HERE.parent / 'profile'
COMPILED = ('owner.h', 'owner.c', 'test_owner.c')
EXPECTED_PASSES = [
    'PASS one explicit public entry returns native confirmation and retires',
    'PASS only one exact selected20 key is imported and ambiguous or malformed used roles refuse',
    'PASS canonical escaping structured identity and configured realm remain exact',
    'PASS UTF8 controls and inferred special client kinds refuse without normalization',
    'PASS raw count key aggregate and descriptor limits reject before span content',
    'PASS exact255 fields eight components and1024 canonical bytes admit with plus-one refusal',
    'PASS real factory capacity observes owner lifetime rejection unwind and pressure refusal',
    'PASS caller source mutation and release leaves safe snapshot and ordinary retirement usable',
    'PASS actual owner and MIT symbol origins images and public native layouts recorded',
]


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def file_record(path):
    meta = path.lstat()
    if not stat.S_ISREG(meta.st_mode):
        raise RuntimeError('input must be a regular file: ' + str(path))
    return {'sha256': sha(path), 'bytes': meta.st_size, 'mode': oct(stat.S_IMODE(meta.st_mode)),
            'device': meta.st_dev, 'inode': meta.st_ino, 'mtimeNs': meta.st_mtime_ns}


def current_inputs():
    return {p.name: file_record(p) for p in sorted(HERE.iterdir())
            if p.name != 'verification.json' and p.is_file()}


def installed_inventory(root):
    result = []
    for path in sorted(root.rglob('*')):
        meta = path.lstat()
        row = {'path': str(path.relative_to(root)), 'mode': oct(stat.S_IMODE(meta.st_mode))}
        if stat.S_ISLNK(meta.st_mode):
            row.update(type='symlink', target=os.readlink(path))
        elif stat.S_ISREG(meta.st_mode):
            row.update(type='file', bytes=meta.st_size, sha256=sha(path))
        elif stat.S_ISDIR(meta.st_mode):
            row['type'] = 'directory'
        else:
            raise RuntimeError('unsupported installed entry')
        result.append(row)
    return result


def predecessor(mode):
    frozen = json.loads((HERE / 'predecessor.json').read_text())
    for name, expected in frozen['factoryInputSha256'].items():
        if sha(FACTORY / name) != expected:
            raise RuntimeError('frozen factory input changed: ' + name)
    record = json.loads((FACTORY / 'verification.json').read_text())
    for name, expected in record['currentInputSha256'].items():
        if sha(FACTORY / name) != expected:
            raise RuntimeError('factory current-input verification mismatch: ' + name)
    run = next(item for item in record['runs'] if bool(item['sanitizers']) == (mode == 'sanitized'))
    root = pathlib.Path(run['root'])
    for row in run['runtime']['loadedBuiltLibraries'].values():
        if sha(pathlib.Path(row['loadedPath'])) != row['sha256']:
            raise RuntimeError('frozen MIT library changed')
    actual_inventory = installed_inventory(root / 'install')
    if actual_inventory != run['installedInventory']:
        raise RuntimeError('actual installed artifact inventory changed')
    return record, run, root, actual_inventory


def runtime_metadata(output, native, previous, stdout):
    lines = stdout.splitlines()
    passes = [line for line in lines if line.startswith('PASS ')]
    if passes != EXPECTED_PASSES:
        raise RuntimeError('unexpected public consumer groups')
    images = [line.removeprefix('IMAGE\t') for line in lines if line.startswith('IMAGE\t')]
    if not images or len(images) > 1024 or any(fragment in image for image in images
        for fragment in ('Kerberos.framework', 'GSS.framework', 'Heimdal.framework')):
        raise RuntimeError('unexpected or forbidden runtime image set')
    libraries = {}
    for name, expected in previous['runtime']['loadedBuiltLibraries'].items():
        matches = [pathlib.Path(image).resolve() for image in images if pathlib.Path(image).name == name]
        path = pathlib.Path(expected['loadedPath']).resolve()
        if matches != [path] or sha(path) != expected['sha256']:
            raise RuntimeError('owner runtime library missing/substituted/duplicated: ' + name)
        libraries[name] = {'loadedPath': str(path), 'sha256': sha(path)}
    binary = (output / 'test-owner').resolve()
    krb5 = (native / 'install/lib/libkrb5.3.3.dylib').resolve()
    crypto = (native / 'install/lib/libk5crypto.3.1.dylib').resolve()
    symbols = {}
    for line in lines:
        if not line.startswith('SYMBOL\t'):
            continue
        _, name, raw = line.split('\t')
        path = pathlib.Path(raw).resolve()
        expected = binary if name in ('hko_owner_create', 'hko_owner_retire', 'hdfs_profile_create') else (
            crypto if name in ('krb5_c_keylengths', 'krb5_c_random_make_octets') else krb5)
        if path != expected or name in symbols:
            raise RuntimeError('actual owner/native symbol bound unexpectedly: ' + name)
        symbols[name] = raw
    if len(symbols) != 21:
        raise RuntimeError('actual symbol metadata incomplete')
    abi = [line for line in lines if line.startswith('ABI\t')]
    if abi != ['ABI\tbytes\t16\tprincipal\t152\tentry\t184\tinput\t56\tconfirmation\t1048\tstatus\t16']:
        raise RuntimeError('unexpected actual native header layout')
    if any(not line.startswith(('PASS ', 'IMAGE\t', 'SYMBOL\t', 'ABI\t')) for line in lines):
        raise RuntimeError('unexpected consumer output')
    return {'passed': passes, 'allReportedImages': images, 'actualLoadedLibraries': libraries,
            'actualSymbolImages': symbols, 'actualHeaderLayout': abi[0],
            'sanitizerRuntimeImages': {image: sha(pathlib.Path(image)) for image in images if 'clang_rt.asan' in image}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mode', choices=['normal', 'sanitized'], required=True)
    parser.add_argument('--output', type=pathlib.Path, required=True)
    parser.add_argument('--archive', type=pathlib.Path,
        default=pathlib.Path('/private/tmp/prisena-mit1222-explicit-proof/krb5-1.22.2.tar.gz'))
    args = parser.parse_args()
    started = utc()
    before = current_inputs()
    record, previous, native, installed_before = predecessor(args.mode)
    output = args.output.resolve()
    if output.exists():
        parser.error('output must not exist')
    output.mkdir(mode=0o700, parents=True)
    temporary, snapshot = output / 'temporary', output / 'inputs'
    temporary.mkdir(mode=0o700)
    snapshot.mkdir(mode=0o700)
    for name in COMPILED:
        (snapshot / name).write_bytes((HERE / name).read_bytes())
        if sha(snapshot / name) != before[name]['sha256']:
            raise RuntimeError('source changed while copying snapshot: ' + name)
    profile_before = {name: file_record(PROFILE / name) for name in ('immutable_profile.c', 'immutable_profile.h')}
    source_header = native / 'source/src/include/prisena_kt_memory.h'
    source_header_before = file_record(source_header)
    (snapshot / 'prisena_kt_memory.h').write_bytes(source_header.read_bytes())
    if sha(snapshot / 'prisena_kt_memory.h') != source_header_before['sha256']:
        raise RuntimeError('native source header changed during snapshot')
    for name in profile_before:
        (snapshot / name).write_bytes((PROFILE / name).read_bytes())
        if sha(snapshot / name) != profile_before[name]['sha256']:
            raise RuntimeError('profile changed while copying snapshot')
    env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'LANG': 'C', 'LC_ALL': 'C',
           'TMPDIR': str(temporary), 'CONFIG_SITE': '/dev/null', 'PYTHONDONTWRITEBYTECODE': '1'}
    if args.mode == 'sanitized':
        env.update(ASAN_OPTIONS='detect_leaks=0', UBSAN_OPTIONS='halt_on_error=1')
    with (output / 'source-check.log').open('wb') as log:
        subprocess.run([sys.executable, str(FACTORY / 'verify_source.py'), str(args.archive.resolve()),
            str(native / 'source')], stdout=log, stderr=subprocess.STDOUT, env=env, check=True)
    flags = ['-O1', '-g'] + (['-fsanitize=address,undefined', '-fno-omit-frame-pointer'] if args.mode == 'sanitized' else [])
    command = ['/usr/bin/clang', '-std=c11', '-Wall', '-Wextra', '-Werror', '-pedantic', '-pthread',
        *flags, '-I', str(snapshot), '-I', str(native / 'install/include'),
        '-I', str(native / 'source/src/include'), str(snapshot / 'owner.c'), str(snapshot / 'test_owner.c'),
        str(snapshot / 'immutable_profile.c'), '-L', str(native / 'install/lib'),
        '-Wl,-rpath,' + str(native / 'install/lib'), '-lgssapi_krb5', '-lkrb5', '-lk5crypto',
        '-o', str(output / 'test-owner')]
    compile_started = utc()
    with (output / 'compile.log').open('wb') as log:
        subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, env=env, check=True)
    run_started = utc()
    run = subprocess.run([str(output / 'test-owner')], env=env, capture_output=True, text=True, timeout=30)
    (output / 'stdout.log').write_text(run.stdout)
    (output / 'stderr.log').write_text(run.stderr)
    after = current_inputs()
    profile_after = {name: file_record(PROFILE / name) for name in profile_before}
    _, _, _, installed_after = predecessor(args.mode)
    source_header_after = file_record(source_header)
    stable = (before == after and profile_before == profile_after and installed_before == installed_after
              and source_header_before == source_header_after)
    result = {'schema': 'prisena-keytab-owner-consumer-v2', 'mode': args.mode, 'root': str(output),
        'timestamps': {'started': started, 'compileStarted': compile_started, 'runStarted': run_started, 'finished': utc()},
        'factoryCommit': '152322bb', 'factoryVerificationSha256': sha(FACTORY / 'verification.json'),
        'predecessorExpectedLibraries': previous['runtime']['loadedBuiltLibraries'],
        'sourceVerification': json.loads((output / 'source-check.log').read_text().splitlines()[-1]),
        'command': command, 'environment': env, 'exitCode': run.returncode,
        'passed': [line for line in run.stdout.splitlines() if line.startswith('PASS ')],
        'inputBefore': before, 'inputAfter': after, 'profileBefore': profile_before, 'profileAfter': profile_after,
        'snapshotSha256': {p.name: sha(p) for p in sorted(snapshot.iterdir())},
        'sourceHeaderBefore': source_header_before, 'sourceHeaderAfter': source_header_after,
        'installedBefore': installed_before, 'installedAfter': installed_after,
        'inputsAndArtifactsStable': stable, 'binarySha256': sha(output / 'test-owner'),
        'syntheticMemoryKeytabOperationsExecuted': True, 'realCredentialMaterialUsed': False,
        'authenticationAsTgsGssSaslNetworkExecuted': False, 'newGssFunctionalCohortQualified': False,
        'allocationReleaseFailureHardDeathFundingErasureQualified': False, 'applicationAcceptance': False}
    if run.returncode == 0 and not run.stderr and stable:
        result['actualRuntime'] = runtime_metadata(output, native, previous, run.stdout)
    (output / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'result': str(output / 'result.json'), 'exitCode': run.returncode,
                      'passed': len(result['passed']), 'stderrBytes': len(run.stderr.encode()), 'inputsStable': stable}))
    if run.returncode:
        raise SystemExit(run.returncode)
    if run.stderr or not stable:
        raise RuntimeError('consumer stderr or mutable input/artifact race')

if __name__ == '__main__':
    main()
