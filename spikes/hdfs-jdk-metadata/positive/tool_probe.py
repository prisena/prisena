#!/usr/bin/env python3
"""Read static metadata only. Never execute the inspected Kerberos/Java files."""
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import stat
import subprocess
import sys
import time

OUT = Path('/owned-output')
INPUT = Path('/input')
MAX_FILE = 268435456
MAX_OUTPUT = 3145728
ENV = {'PATH': '/usr/bin:/bin', 'LANG': 'C', 'HOME': '/tmp/tool-probe-home'}
COMMANDS = []
ALLOWED_COMMANDS = {'/usr/bin/dpkg-query', '/usr/bin/readelf', '/sbin/ldconfig'}
TOOL_CANDIDATES = {
    'krb5kdc': ['/usr/sbin/krb5kdc', '/usr/bin/krb5kdc'],
    'kadmin.local': ['/usr/sbin/kadmin.local', '/usr/bin/kadmin.local'],
    'kdb5_util': ['/usr/sbin/kdb5_util', '/usr/bin/kdb5_util'],
}
MAN_CANDIDATES = [
    '/usr/share/man/man8/krb5kdc.8.gz', '/usr/share/man/man8/kdb5_util.8.gz',
    '/usr/share/man/man1/kadmin.1.gz', '/usr/share/man/man8/kadmin.8.gz',
    '/usr/share/man/man1/kadmin.local.1.gz', '/usr/share/man/man8/kadmin.local.8.gz',
    '/usr/share/man/man5/kdc.conf.5.gz', '/usr/share/man/man5/krb5.conf.5.gz',
]


def file_fact(raw):
    path = Path(raw)
    if not path.is_absolute() or '..' in path.parts:
        raise RuntimeError('absolute system-file candidate required')
    if not path.exists() and not path.is_symlink():
        return {'path': raw, 'present': False}
    links = []
    current = path
    for _ in range(16):
        metadata = current.lstat()
        if not stat.S_ISLNK(metadata.st_mode):
            break
        target = os.readlink(current)
        links.append({'path': str(current), 'target': target})
        current = Path(os.path.normpath(str(current.parent / target))) if not target.startswith('/') else Path(target)
    else:
        raise RuntimeError('symlink depth exceeded')
    resolved = path.resolve(strict=True)
    if resolved.parts[1] not in ('usr', 'lib', 'lib64', 'bin', 'sbin', 'opt'):
        raise RuntimeError('candidate escaped finite system roots')
    metadata = resolved.stat()
    if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > MAX_FILE:
        raise RuntimeError('bounded regular metadata file required')
    digest = hashlib.sha256()
    with resolved.open('rb') as stream:
        for block in iter(lambda: stream.read(65536), b''):
            digest.update(block)
    return {'path': raw, 'present': True, 'resolved': str(resolved), 'symlinkChain': links,
            'bytes': metadata.st_size, 'mode': oct(stat.S_IMODE(metadata.st_mode)),
            'uid': metadata.st_uid, 'gid': metadata.st_gid, 'sha256': digest.hexdigest()}


def command(arguments):
    if arguments[0] not in ALLOWED_COMMANDS:
        raise RuntimeError('executable not in metadata-only allowlist')
    if arguments[0] == '/sbin/ldconfig' and arguments != ['/sbin/ldconfig', '-p']:
        raise RuntimeError('ldconfig may only print the existing cache')
    identity = file_fact(arguments[0])
    if not identity['present']:
        return {'arguments': arguments, 'notInstalled': True}
    result = {'arguments': arguments, 'executable': identity}
    process = subprocess.Popen(arguments, env=ENV, stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    streams = selectors.DefaultSelector()
    streams.register(process.stdout, selectors.EVENT_READ, 'stdout')
    streams.register(process.stderr, selectors.EVENT_READ, 'stderr')
    captured = {'stdout': bytearray(), 'stderr': bytearray()}
    deadline = time.monotonic() + 10
    try:
        while streams.get_map():
            if time.monotonic() >= deadline:
                raise RuntimeError('metadata subprocess deadline exceeded')
            for key, _ in streams.select(timeout=min(0.1, max(0, deadline-time.monotonic()))):
                data = os.read(key.fileobj.fileno(), 16384)
                if not data:
                    streams.unregister(key.fileobj)
                else:
                    captured[key.data].extend(data)
                    if sum(len(part) for part in captured.values()) > 262144:
                        raise RuntimeError('metadata subprocess output exceeded256KiB')
        result['exitCode'] = process.wait(timeout=max(0.01, deadline-time.monotonic()))
    finally:
        if process.poll() is None:
            process.kill()
        process.wait(timeout=5)
        result['actualPidReaped'] = process.returncode is not None
        streams.close()
        process.stdout.close()
        process.stderr.close()
        for name, data in captured.items():
            result[name] = bytes(data).decode('utf-8', errors='strict')
            result[name+'Bytes'] = len(data)
            result[name+'Sha256'] = hashlib.sha256(data).hexdigest()
        COMMANDS.append(result)
    return result


def bounded_text(path, compressed=False, limit=262144):
    opener = gzip.open if compressed else open
    with opener(path, 'rb') as stream:
        data = stream.read(limit+1)
    if len(data) > limit:
        raise RuntimeError('bounded installed text exceeded')
    return {'text': data.decode('utf-8', errors='strict'), 'decodedBytes': len(data),
            'decodedSha256': hashlib.sha256(data).hexdigest()}


def main():
    record = {'schema': 'prisena-jdk-positive-static-tool-metadata-v1',
              'scope': 'static file/package/man metadata; not runtime dependency closure',
              'kerberosToolsExecuted': False, 'javaExecuted': False,
              'servicesStarted': False, 'authenticationExecuted': False,
              'commands': COMMANDS, 'passed': False}
    try:
        cohort = json.loads((INPUT/'tool-cohort.json').read_text())
        if cohort['allowedProbeExecutables'] != sorted(ALLOWED_COMMANDS):
            # Compare membership, retaining an exact fixed allowlist below.
            if set(cohort['allowedProbeExecutables']) != ALLOWED_COMMANDS:
                raise RuntimeError('probe/cohort executable allowlist differs')
        record['inputSha256'] = {name: hashlib.sha256((INPUT/name).read_bytes()).hexdigest()
                                for name in cohort['inputFiles']}
        record['python'] = {'version': sys.version, 'file': file_fact(sys.executable)}
        record['auxiliaryFiles'] = {name: file_fact(name) for name in [
            '/usr/bin/dpkg-query', '/usr/bin/readelf', '/sbin/ldconfig',
            '/usr/bin/timeout', '/usr/bin/env', '/opt/java/openjdk/bin/java',
            '/opt/java/openjdk/lib/modules', '/opt/java/openjdk/release',
            '/opt/java/openjdk/conf/security/java.security']}
        record['toolCandidates'] = {name: [file_fact(path) for path in paths]
                                    for name, paths in TOOL_CANDIDATES.items()}
        packages = ['krb5-kdc', 'krb5-admin-server', 'krb5-user', 'libkrb5-3',
                    'libgssapi-krb5-2', 'libk5crypto3', 'libkrb5support0', 'libc6',
                    'python3-minimal', 'binutils']
        record['packageVersions'] = command(['/usr/bin/dpkg-query', '-W',
            '-f=${binary:Package}\t${Version}\t${Architecture}\n', *packages])
        selected = sorted({item['resolved'] for group in record['toolCandidates'].values()
                           for item in group if item['present']})
        if len(selected) > 6:
            raise RuntimeError('finite candidate count exceeded')
        record['packageOwners'] = command(['/usr/bin/dpkg-query', '-S', *selected]) if selected else None
        record['staticElf'] = {}
        needed = set()
        for path in selected:
            dynamic = command(['/usr/bin/readelf', '-W', '-d', path])
            program = command(['/usr/bin/readelf', '-W', '-l', path])
            record['staticElf'][path] = {'dynamic': dynamic, 'programHeaders': program}
            needed.update(re.findall(r'\(NEEDED\).*\[([^\]]+)\]', dynamic.get('stdout', '')))
        cache = command(['/sbin/ldconfig', '-p'])
        record['existingLdconfigCache'] = cache
        record['staticDependencyCandidates'] = []
        if len(needed) > 48:
            raise RuntimeError('finite direct ELF dependency count exceeded')
        for line in cache.get('stdout', '').splitlines():
            match = re.match(r'\s*(\S+)\s+\([^)]*\)\s+=>\s+(\S+)\s*$', line)
            if match and match.group(1) in needed:
                record['staticDependencyCandidates'].append(file_fact(match.group(2)))
                if len(record['staticDependencyCandidates']) > 64:
                    raise RuntimeError('finite dependency candidate count exceeded')
        record['installedManpages'] = {}
        for path in MAN_CANDIDATES:
            fact = file_fact(path)
            if fact['present']:
                fact.update(bounded_text(path, compressed=True))
            record['installedManpages'][path] = fact
        record['installedLegal'] = {}
        for package in packages:
            path = '/usr/share/doc/'+package+'/copyright'
            fact = file_fact(path)
            if fact['present']:
                fact.update(bounded_text(path, limit=65536))
            record['installedLegal'][path] = fact
        record['jdkLegal'] = {}
        legal = Path('/opt/java/openjdk/legal')
        for path in sorted(legal.rglob('*')):
            if path.is_file():
                record['jdkLegal'][str(path)] = file_fact(str(path))
                if len(record['jdkLegal']) > 512:
                    raise RuntimeError('finite JDK legal path count exceeded')
        record['passed'] = True
    except BaseException as error:
        record['failureType'] = type(error).__name__
        record['failure'] = str(error)
    data = (json.dumps(record, indent=2)+'\n').encode()
    if len(data) > MAX_OUTPUT:
        raise RuntimeError('tool metadata receipt exceeds3MiB')
    (OUT/'tool-metadata.json').write_bytes(data)
    print(json.dumps({'passed': record['passed'], 'receiptBytes': len(data),
                      'receiptSha256': hashlib.sha256(data).hexdigest()}))
    if not record['passed']:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
