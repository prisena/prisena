#!/usr/bin/env python3
"""Explicit Maven Central cache recovery, without modifying POMs or settings.

Each coordinate is group:artifact:version or group:artifact:version:pom.
Cache traversal is descriptor-relative and refuses symlinks. Existing files must
be regular with one link. Completed downloads publish atomically without replace.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import subprocess
import tempfile


def coordinate_parts(coordinate):
    parts = coordinate.split(':')
    if len(parts) not in (3, 4) or (len(parts) == 4 and parts[3] != 'pom'):
        raise ValueError('expected group:artifact:version[:pom]')
    if any(not re.fullmatch(r'[A-Za-z0-9_.-]+', p) or '..' in p for p in parts):
        raise ValueError('invalid explicit Maven coordinate')
    if any(not p for p in parts[0].split('.')):
        raise ValueError('invalid Maven group components')
    return parts


def directory_fd(path):
    """Open/create absolute directory components without following any link."""
    path = path.expanduser().absolute()
    fd = os.open('/', os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        for component in path.parts[1:]:
            if component in ('', '.', '..'):
                raise ValueError('non-normal cache path component')
            try:
                os.mkdir(component, 0o755, dir_fd=fd)
            except FileExistsError:
                pass
            child = os.open(component, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC,
                            dir_fd=fd)
            os.close(fd)
            fd = child
        return fd
    except BaseException:
        os.close(fd)
        raise


def artifact_info(parent_fd, name):
    try:
        fd = os.open(name, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW | os.O_CLOEXEC,
                     dir_fd=parent_fd)
    except FileNotFoundError:
        return None
    with os.fdopen(fd, 'rb') as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1:
            raise ValueError('cache artifact must be a regular file with one link')
        sha256 = hashlib.file_digest(stream, 'sha256').hexdigest()
        after = os.fstat(stream.fileno())
        fields = ('st_dev', 'st_ino', 'st_size', 'st_mtime_ns', 'st_ctime_ns', 'st_nlink')
        if any(getattr(before, field) != getattr(after, field) for field in fields):
            raise ValueError('cache artifact changed during hashing')
        return {'bytes': after.st_size, 'sha256': sha256}


def publish_exclusive(parent_fd, name, staging):
    temporary = '.prisena-download-' + secrets.token_hex(16)
    fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                 0o644, dir_fd=parent_fd)
    try:
        with os.fdopen(fd, 'wb') as output, staging.open('rb') as source:
            shutil.copyfileobj(source, output)
            output.flush()
            os.fsync(output.fileno())
        # link() is an atomic create-if-absent; it never replaces a raced target.
        os.link(temporary, name, src_dir_fd=parent_fd, dst_dir_fd=parent_fd,
                follow_symlinks=False)
    finally:
        os.unlink(temporary, dir_fd=parent_fd)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--maven-cache', type=Path,
                        default=Path.home() / '.m2/repository',
                        help='Explicit cache directory; all existing path components must be no-follow directories')
    parser.add_argument('coordinate', nargs='+')
    args = parser.parse_args()
    coordinates = [coordinate_parts(value) for value in args.coordinate]
    evidence = Path(tempfile.mkdtemp(prefix='prisena-paimon-central-cache-', dir='/tmp'))
    cache = args.maven_cache.expanduser().absolute()
    records = []
    print('CACHE_EVIDENCE=' + str(evidence), flush=True)
    try:
        for coordinate, parts in zip(args.coordinate, coordinates):
            group, artifact, version = parts[:3]
            suffixes = ('pom',) if len(parts) == 4 else ('pom', 'jar')
            for suffix in suffixes:
                relative = Path(*group.split('.')) / artifact / version / f'{artifact}-{version}.{suffix}'
                destination = cache / relative
                url = 'https://repo.maven.apache.org/maven2/' + relative.as_posix()
                parent_fd = directory_fd(destination.parent)
                try:
                    existing = artifact_info(parent_fd, destination.name)
                    record = {'coordinate': coordinate, 'suffix': suffix, 'url': url,
                              'path': str(destination), 'alreadyPresent': existing is not None}
                    records.append(record)
                    if existing is None:
                        staging = evidence / (secrets.token_hex(8) + '-' + destination.name)
                        subprocess.run(['curl', '--noproxy', '*', '--connect-timeout', '10',
                                        '--max-time', '180', '--retry', '1', '-fsSL', url,
                                        '-o', str(staging)], check=True)
                        checksum = subprocess.check_output([
                            'curl', '--noproxy', '*', '--connect-timeout', '10', '--max-time', '30',
                            '-fsSL', url + '.sha1'], text=True).split()[0]
                        if hashlib.sha1(staging.read_bytes()).hexdigest() != checksum:
                            raise ValueError('official SHA-1 mismatch: ' + url)
                        publish_exclusive(parent_fd, destination.name, staging)
                        record['officialSha1Verified'] = checksum
                    record.update(artifact_info(parent_fd, destination.name))
                    print('READY ' + coordinate + ' ' + suffix + ' ' + str(record['bytes']), flush=True)
                finally:
                    os.close(parent_fd)
    finally:
        (evidence / 'downloads.json').write_text(json.dumps(records, indent=2) + '\n')


if __name__ == '__main__':
    main()
