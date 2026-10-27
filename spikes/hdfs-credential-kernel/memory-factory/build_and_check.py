#!/usr/bin/env python3
"""Build the excluded MEMORY factory and run finite public local-data consumers."""
import argparse
import importlib.util
import json
import os
import pathlib
import platform
import stat
import subprocess
import sys

sys.dont_write_bytecode = True
from prepare_source import prepare, sha
from verify_source import verify

HERE = pathlib.Path(__file__).resolve().parent
LOADING = HERE.parent / 'loading'
spec = importlib.util.spec_from_file_location('frozen_loading_metadata', LOADING / 'check_loading.py')
loading = importlib.util.module_from_spec(spec)
spec.loader.exec_module(loading)


def run(command, cwd, log, env, timeout=None):
    with log.open('wb') as stream:
        subprocess.run(command, cwd=cwd, stdout=stream, stderr=subprocess.STDOUT, env=env, check=True, timeout=timeout)


def inventory(root):
    rows = []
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
            raise RuntimeError('unexpected installed artifact type: ' + str(path))
        rows.append(row)
    return rows


def check_runtime(root, text):
    prefix = root / 'install'
    lines = text.splitlines()
    images = [line.removeprefix('IMAGE\t') for line in lines if line.startswith('IMAGE\t')]
    if not images or len(images) > 1024 or any(value in image for image in images for value in loading.FORBIDDEN):
        raise RuntimeError('unexpected/forbidden runtime image set')
    built = {}
    for name in loading.LIBRARIES:
        expected = (prefix / 'lib' / name).resolve()
        matches = [pathlib.Path(value).resolve() for value in images if pathlib.Path(value).name == name]
        if matches != [expected]:
            raise RuntimeError('built MIT runtime missing/substituted/duplicated: ' + name)
        built[name] = {'loadedPath': str(expected), 'sha256': sha(expected)}
    symbols = {}
    for line in lines:
        if line.startswith('SYMBOL\t'):
            _, name, path = line.split('\t')
            if pathlib.Path(path).resolve() != (prefix / 'lib/libkrb5.3.3.dylib').resolve():
                raise RuntimeError('factory/public keytab symbol bound outside built libkrb5: ' + name)
            symbols[name] = path
    expected_symbols = {'prisena_kt_memory_create_exclusive', 'krb5_kt_get_type', 'krb5_kt_add_entry',
        'krb5_kt_get_entry', 'krb5_kt_start_seq_get', 'krb5_kt_next_entry', 'krb5_kt_end_seq_get',
        'krb5_kt_dup', 'krb5_kt_have_content', 'krb5_kt_close', 'krb5_free_keytab_entry_contents',
        'krb5_init_context_profile', 'krb5_free_context', 'krb5_kt_get_name',
        'krb5_parse_name_flags', 'krb5_free_principal', 'krb5_kt_resolve'}
    if set(symbols) != expected_symbols:
        raise RuntimeError('runtime symbol metadata incomplete')
    passes = [line for line in lines if line.startswith('PASS ')]
    if passes != ['PASS actual controlled factory symbols and runtime images',
                  'PASS fresh factory creates one empty MEMORY table and closes its reference',
                  'PASS observed collisions and null arguments publish no reference',
                  'PASS all 32 identifier bytes distinguish bounded private names',
                  'PASS official consumers preserve public copies and true aliases until last close',
                  'PASS two real threads produce one fresh winner and one collision before retirement',
                  'PASS factory admits 64 tables refuses the next and reuses released capacity',
                  'PASS factory refuses bounded admission under longer foreign registry pressure']:
        raise RuntimeError('unexpected finite factory consumer groups')
    if [line for line in lines if line.startswith('ABI\t')] != ['ABI\tidBytes\t32\tidAlignment\t1\tcontextBytes\t8\tkeytabBytes\t8']:
        raise RuntimeError('unexpected target native ABI dimensions')
    if any(not line.startswith(('IMAGE\t', 'SYMBOL\t', 'PASS ', 'ABI\t')) for line in lines):
        raise RuntimeError('unexpected consumer output')
    return {'passed': passes, 'allReportedImages': images, 'loadedBuiltLibraries': built,
            'symbolImages': symbols, 'nativeAbi': {'idBytes': 32, 'idAlignment': 1, 'contextBytes': 8, 'keytabBytes': 8},
            'binarySha256': sha(root / 'test-factory')}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=pathlib.Path)
    parser.add_argument('output', type=pathlib.Path)
    parser.add_argument('--sanitize', action='store_true')
    args = parser.parse_args()
    root, archive = args.output.resolve(), args.archive.resolve()
    if root.exists():
        parser.error('output must not exist; prior artifacts are retained')
    root.mkdir(mode=0o700, parents=True)
    temp, source, build, prefix = (root / name for name in ('temporary', 'source', 'build', 'install'))
    temp.mkdir(mode=0o700)
    build.mkdir()
    env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'LANG': 'C', 'LC_ALL': 'C',
           'TMPDIR': str(temp), 'CONFIG_SITE': '/dev/null', 'PYTHONDONTWRITEBYTECODE': '1'}
    if args.sanitize:
        env.update(ASAN_OPTIONS='detect_leaks=0', UBSAN_OPTIONS='halt_on_error=1')
    prepare(archive, source)
    flags = ['-O1', '-g'] + (['-fsanitize=address,undefined', '-fno-omit-frame-pointer'] if args.sanitize else [])
    configure = [str(source / 'src/configure'), '--prefix=' + str(prefix),
        '--sysconfdir=' + str(root / 'unused-config'), '--enable-shared', '--disable-static',
        '--without-tcl', '--without-system-verto', '--without-libedit', '--disable-nls',
        '--with-krb5-config=no', 'CC=/usr/bin/clang', 'CFLAGS=' + ' '.join(flags),
        'DEFCCNAME=MEMORY:prisena-factory-no-default',
        'DEFKTNAME=MEMORY:prisena-factory-no-default', 'DEFCKTNAME=MEMORY:prisena-factory-no-default']
    run(configure, build, root / 'configure.log', env)
    run(['make', '-j4'], build, root / 'build.log', env)
    run(['make', '-j4'], build, root / 'build-second-pass.log', env)
    run(['make', 'install'], build, root / 'install.log', env)
    source_verified = verify(archive, source)
    metadata = loading.inspect(prefix)
    if metadata['failures']:
        raise RuntimeError('native loading metadata refused: ' + ', '.join(metadata['failures']))
    compile_command = ['/usr/bin/clang', '-std=c11', '-Wall', '-Wextra', '-Werror', '-pedantic',
        '-pthread', *flags, '-I', str(prefix / 'include'), '-I', str(source / 'src/include'),
        '-I', str(HERE.parent / 'profile'), str(HERE / 'test_factory.c'),
        str(HERE.parent / 'profile/immutable_profile.c'), '-L', str(prefix / 'lib'),
        '-Wl,-rpath,' + str(prefix / 'lib'), '-lgssapi_krb5', '-lkrb5', '-lk5crypto',
        '-o', str(root / 'test-factory')]
    run(compile_command, root, root / 'consumer-build.log', env)
    run([str(root / 'test-factory')], root, root / 'consumer.log', env, timeout=30)
    runtime = check_runtime(root, (root / 'consumer.log').read_text())
    result = {'schema': 'prisena-memory-factory-verification-v1', 'root': str(root),
        'platform': {'machine': platform.machine(), 'macOS': platform.mac_ver()[0]},
        'sanitizers': ['address', 'undefined'] if args.sanitize else [], 'leakSanitizer': False,
        'configureCommand': configure, 'compileCommand': compile_command, 'childEnvironment': env,
        'sourceVerified': source_verified, 'staticMetadata': metadata, 'runtime': runtime,
        'installedInventory': inventory(prefix),
        'inputSha256': {p.name: sha(p) for p in sorted(HERE.iterdir()) if p.is_file() and p.name != 'verification.json'},
        'profileAdapterSha256': sha(HERE.parent / 'profile/immutable_profile.c'),
        'authenticationAsTgsGssSaslExecuted': False, 'kdcServicesNetworkExecuted': False,
        'realUserKeytabOrCredentialsRead': False, 'newGssFunctionalCohortQualified': False,
        'allocationReleaseFailureMatrixQualified': False, 'nativeFundingOrErasureQualified': False,
        'closedNativeLoadingOrGenericRegistryBoundQualified': False, 'applicationAcceptance': False}
    (root / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'result': str(root / 'result.json'), 'passedGroups': len(runtime['passed'])}))

if __name__ == '__main__':
    main()
