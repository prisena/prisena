#!/usr/bin/env python3
"""Build and exercise only this excluded offline slice. No network or services."""
import argparse
import hashlib
import json
import os
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent

def run(command, cwd, log, env=None):
    with log.open('wb') as output:
        subprocess.run(command, cwd=cwd, stdout=output, stderr=subprocess.STDOUT,
                       check=True, env=env)

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('archive', type=pathlib.Path)
    parser.add_argument('output', type=pathlib.Path)
    parser.add_argument('--sanitize', action='store_true')
    args = parser.parse_args()
    root = args.output.resolve()
    if root.exists():
        parser.error('output must not exist')
    root.mkdir(parents=True)
    run([sys.executable, str(HERE / 'prepare_source.py'),
         str(args.archive.resolve()), str(root / 'source')], root, root / 'prepare.log')
    build, source, prefix = root / 'build', root / 'source', root / 'install'
    build.mkdir()
    instrumentation = ['-fsanitize=address,undefined', '-fno-omit-frame-pointer'] if args.sanitize else []
    cflags = ['-O1', '-g'] + instrumentation
    configure = [str(source / 'src/configure'), f'--prefix={prefix}',
                 f'--sysconfdir={root / "config"}', '--enable-shared', '--disable-static',
                 '--without-tcl', '--without-system-verto', '--without-libedit', '--disable-nls',
                 'CFLAGS=' + ' '.join(cflags)]
    run(configure, build, root / 'configure.log')
    run(['make', '-j8'], build, root / 'build.log')
    # MIT's object-list dependency refresh may need a second traversal after edits.
    run(['make', '-j8'], build, root / 'build-second-pass.log')
    run(['make', 'install'], build, root / 'install.log')
    strict = ['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-pedantic', '-pthread']
    internal = strict + cflags + ['-DHAVE_CONFIG_H', '-DKRB5_PRIVATE', '-D_GSS_STATIC_LINK=1',
        '-isystem', str(build / 'include'), '-isystem', str(source / 'src/include')]
    for path in ('source/src/lib/gssapi/krb5', 'source/src/lib/gssapi/generic',
                 'source/src/lib/gssapi/mechglue', 'source/src/lib/gssapi',
                 'build/lib/gssapi/krb5', 'build/lib/gssapi/generic'):
        internal.extend(['-I', str(root / path)])
    run(internal + ['-c', str(source / 'src/lib/gssapi/krb5/scoped_gss.c'),
                    '-o', str(root / 'strict-scoped.o')], root, root / 'strict.log')
    binary = root / 'test-scoped'
    command = strict + cflags + ['-I', str(HERE.parent / 'profile'),
        '-I', str(prefix / 'include'), str(HERE.parent / 'profile/immutable_profile.c'),
        str(HERE / 'test_scoped.c'), '-L', str(prefix / 'lib'),
        f'-Wl,-rpath,{prefix / "lib"}', '-lgssapi_krb5', '-lkrb5', '-lk5crypto', '-o', str(binary)]
    run(command, root, root / 'test-build.log')
    env = os.environ.copy()
    env['ASAN_OPTIONS'] = 'detect_leaks=0'
    env['UBSAN_OPTIONS'] = 'halt_on_error=1'
    run([str(binary)], root, root / 'test.log', env)
    passed = (root / 'test.log').read_text().splitlines()
    if len(passed) != 9 or any(not line.startswith('PASS ') for line in passed):
        raise RuntimeError('unexpected finite test result')
    artifact_names = ['libgssapi_krb5.2.2.dylib', 'libkrb5.3.3.dylib',
                      'libk5crypto.3.1.dylib', 'libkrb5support.1.1.dylib', 'libcom_err.3.0.dylib']
    artifacts = {name: digest(prefix / 'lib' / name) for name in artifact_names}
    result = {'schema': 'prisena-offline-scoped-gss-v1', 'root': str(root),
              'sanitizers': ['address', 'undefined'] if args.sanitize else [],
              'leakSanitizer': False, 'artifactSha256': artifacts,
              'binarySha256': digest(binary), 'passed': passed,
              'authenticatedPeer': False, 'privacyEstablished': False,
              'fullAllocationFailureInjection': False, 'accountZeroProven': False,
              'closedCallGraphQualified': False, 'applicationAcceptance': False}
    (root / 'result.json').write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'result': str(root / 'result.json'), 'passed': len(passed)}))

if __name__ == '__main__':
    main()
