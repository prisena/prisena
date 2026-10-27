#!/usr/bin/env python3
"""Build only the loading cohort; execute profile/context and image smoke only."""
import argparse
import hashlib
import json
import os
import pathlib
import platform
import stat
import subprocess
import sys

sys.dont_write_bytecode = True
from check_loading import FORBIDDEN, LIBRARIES, inspect, sha
from prepare_source import prepare
from verify_source import verify

HERE = pathlib.Path(__file__).resolve().parent


def run(command, cwd, log, env):
    with log.open('wb') as stream:
        subprocess.run(command, cwd=cwd, env=env, stdout=stream,
                       stderr=subprocess.STDOUT, check=True)


def check_runtime(prefix, binary, text):
    lines = text.splitlines()
    passes = [line for line in lines if line.startswith('PASS ')]
    if passes != [
        'PASS explicit immutable profile survives caller mutation and refuses update',
        'PASS copied MIT context and profile outlive original owners and release',
        'PASS runtime image and public MIT symbol metadata emitted',
    ]:
        raise RuntimeError('unexpected public profile/context smoke result')
    images = [line.removeprefix('IMAGE\t') for line in lines if line.startswith('IMAGE\t')]
    if not images or len(images) > 1024 or any(value in name for name in images for value in FORBIDDEN):
        raise RuntimeError('unexpected/forbidden runtime image set')
    expected = {name: (prefix / 'lib' / name).resolve() for name in LIBRARIES}
    found = {}
    for name, expected_path in expected.items():
        matches = [pathlib.Path(image).resolve() for image in images
                   if pathlib.Path(image).name == name]
        if matches != [expected_path]:
            raise RuntimeError('runtime library missing/substituted/duplicated: ' + name)
        found[name] = {'loadedPath': str(expected_path), 'sha256': sha(expected_path)}
    symbols = {}
    for line in lines:
        if line.startswith('SYMBOL\t'):
            _, name, path = line.split('\t')
            if pathlib.Path(path).resolve() != expected['libkrb5.3.3.dylib']:
                raise RuntimeError('public MIT symbol bound outside built libkrb5: ' + name)
            symbols[name] = path
    if set(symbols) != {'krb5_init_context_profile', 'krb5_copy_context',
                       'krb5_get_profile', 'profile_get_string'}:
        raise RuntimeError('public symbol metadata incomplete')
    if any(not line.startswith(('PASS ', 'IMAGE\t', 'SYMBOL\t')) for line in lines):
        raise RuntimeError('unexpected smoke output')
    return {'passed': passes, 'loadedBuiltLibraries': found, 'symbolImages': symbols,
            'allReportedImages': images, 'binarySha256': sha(binary)}


def installed_inventory(prefix):
    rows = []
    for path in sorted(prefix.rglob('*')):
        metadata = path.lstat()
        row = {'path': str(path.relative_to(prefix)), 'mode': oct(stat.S_IMODE(metadata.st_mode))}
        if stat.S_ISLNK(metadata.st_mode):
            row.update(type='symlink', target=os.readlink(path))
        elif stat.S_ISREG(metadata.st_mode):
            row.update(type='file', bytes=metadata.st_size, sha256=sha(path))
        elif stat.S_ISDIR(metadata.st_mode):
            row['type'] = 'directory'
        else:
            raise RuntimeError('unexpected installed file type: ' + str(path))
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=pathlib.Path)
    parser.add_argument('output', type=pathlib.Path)
    args = parser.parse_args()
    archive, root = args.archive.resolve(), args.output.resolve()
    if root.exists():
        parser.error('output must not exist; prior artifacts are retained')
    root.mkdir(mode=0o700, parents=True)
    temporary, build, prefix, source = (root / name for name in ('temporary', 'build', 'install', 'source'))
    temporary.mkdir(mode=0o700)
    build.mkdir()
    # No inherited authentication, loader, proxy, config, HOME or default-cache environment.
    env = {'PATH': '/usr/bin:/bin:/usr/sbin:/sbin', 'LANG': 'C', 'LC_ALL': 'C',
           'TMPDIR': str(temporary), 'CONFIG_SITE': '/dev/null', 'PYTHONDONTWRITEBYTECODE': '1'}
    prepare(archive, source)
    cflags = ['-O1', '-g']
    configure = [str(source / 'src/configure'), '--prefix=' + str(prefix),
        '--sysconfdir=' + str(root / 'unused-config'), '--enable-shared', '--disable-static',
        '--without-tcl', '--without-system-verto', '--without-libedit', '--disable-nls',
        '--with-krb5-config=no', 'CC=/usr/bin/clang', 'CFLAGS=' + ' '.join(cflags),
        'DEFCCNAME=MEMORY:prisena-loading-no-credentials',
        'DEFKTNAME=MEMORY:prisena-loading-no-credentials',
        'DEFCKTNAME=MEMORY:prisena-loading-no-credentials']
    run(configure, build, root / 'configure.log', env)
    header = (build / 'include/autoconf.h').read_text()
    if ('#define USE_CCAPI_MACOS 1' in header or
        '#define DEFCCNAME "MEMORY:prisena-loading-no-credentials"' not in header or
        '-framework Kerberos' in (build / 'lib/krb5/Makefile').read_text()):
        raise RuntimeError('configured native-cache/default policy mismatch')
    run(['make', '-j4'], build, root / 'build.log', env)
    run(['make', '-j4'], build, root / 'build-second-pass.log', env)
    run(['make', 'install'], build, root / 'install.log', env)
    source_verified = verify(archive, source)
    metadata = inspect(prefix)
    if metadata['failures']:
        raise RuntimeError('built loading metadata refused: ' + ', '.join(metadata['failures']))
    binary = root / 'smoke-profile-context'
    command = ['/usr/bin/clang', '-std=c11', '-Wall', '-Wextra', '-Werror', '-pedantic',
        '-pthread', *cflags, '-I', str(HERE.parent / 'profile'), '-I', str(prefix / 'include'),
        str(HERE / 'smoke_profile_context.c'), str(HERE.parent / 'profile/immutable_profile.c'),
        '-L', str(prefix / 'lib'), '-Wl,-rpath,' + str(prefix / 'lib'),
        '-lgssapi_krb5', '-lkrb5', '-lk5crypto', '-o', str(binary)]
    run(command, root, root / 'smoke-build.log', env)
    run([str(binary)], root, root / 'smoke.log', env)
    runtime = check_runtime(prefix, binary, (root / 'smoke.log').read_text())
    result = {'schema': 'prisena-mit-loading-verification-v1', 'root': str(root),
        'platform': {'machine': platform.machine(), 'macOS': platform.mac_ver()[0]},
        'configureCommand': configure, 'compileCommand': command,
        'childEnvironment': env, 'sourceVerified': source_verified, 'staticMetadata': metadata,
        'runtimeSmoke': runtime, 'installedInventory': installed_inventory(prefix),
        'inputSha256': {str(path.relative_to(HERE)): sha(path) for path in sorted(HERE.rglob('*'))
                        if path.is_file() and '__pycache__' not in path.parts and path.name != 'verification.json'},
        'profileAdapterSha256': sha(HERE.parent / 'profile/immutable_profile.c'),
        'credentialOperationsExecuted': False, 'gssOrSaslExchangeExecuted': False,
        'kdcServicesOrNetworkRun': False, 'functionalGssCohortQualified': False,
        'completeNativeClosureQualified': False, 'applicationAcceptance': False}
    (root / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'result': str(root / 'result.json'), 'profileContextGroups': 3,
                      'builtRuntimeLibraries': len(runtime['loadedBuiltLibraries'])}))

if __name__ == '__main__':
    main()
