#!/usr/bin/env python3
"""Recreate one exact source-only normal cohort; never invoke Cargo or a client."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat

INDEX_SHA256 = '494e575fc0bf3c11b0945f4ac8366acd843f3e412132fddc5e71928470ece9c5'
MAX_FILE = 16 * 1024 * 1024
MAX_TOTAL = 8 * 1024 * 1024
DIR_FLAGS = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
FILE_FLAGS = os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC | os.O_NONBLOCK


class Refusal(Exception):
    pass


def require(condition, code):
    if not condition:
        raise Refusal(code)


def relative_name(value):
    require(type(value) is str and 0 < len(value.encode('utf-8')) <= 4096,
            'relative-path-shape')
    parts = value.split('/')
    require(all(part not in ('', '.', '..') and '\x00' not in part for part in parts)
            and len(parts) <= 32, 'relative-path-components')
    return parts


def absolute_name(path):
    require(path.is_absolute() and '..' not in path.parts and '\x00' not in str(path),
            'canonical-absolute-path-required')
    return path


def open_directory(path):
    """Walk from / using no-follow directory descriptors, including every ancestor."""
    absolute_name(path)
    descriptor = os.open('/', DIR_FLAGS)
    try:
        for part in path.parts[1:]:
            child = os.open(part, DIR_FLAGS, dir_fd=descriptor)
            os.close(descriptor)
            descriptor = child
        return descriptor
    except BaseException:
        os.close(descriptor)
        raise


def descendant_directory(root, parts, create=False):
    descriptor = os.dup(root)
    try:
        for part in parts:
            if create:
                try:
                    os.mkdir(part, 0o700, dir_fd=descriptor)
                except FileExistsError:
                    pass
            child = os.open(part, DIR_FLAGS, dir_fd=descriptor)
            os.close(descriptor)
            descriptor = child
        return descriptor
    except BaseException:
        os.close(descriptor)
        raise


def identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid,
            info.st_nlink, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def read_file(root, alias, maximum=MAX_FILE):
    parts = relative_name(alias)
    parent = descendant_directory(root, parts[:-1])
    descriptor = None
    try:
        descriptor = os.open(parts[-1], FILE_FLAGS, dir_fd=parent)
        before = os.fstat(descriptor)
        named = os.stat(parts[-1], dir_fd=parent, follow_symlinks=False)
        require(stat.S_ISREG(before.st_mode) and identity(before) == identity(named)
                and 0 <= before.st_size <= maximum, 'bounded-regular-input')
        chunks = bytearray()
        while len(chunks) <= before.st_size:
            chunk = os.read(descriptor, min(65536, before.st_size + 1 - len(chunks)))
            if not chunk:
                break
            chunks.extend(chunk)
        require(len(chunks) == before.st_size
                and identity(before) == identity(os.fstat(descriptor))
                and identity(before) == identity(os.stat(parts[-1], dir_fd=parent,
                                                         follow_symlinks=False)),
                'stable-complete-input')
        body = bytes(chunks)
        return body, {'sha256': hashlib.sha256(body).hexdigest(), 'bytes': len(body),
                      'mode': oct(stat.S_IMODE(before.st_mode))}
    finally:
        if descriptor is not None:
            os.close(descriptor)
        os.close(parent)


def write_file(root, alias, body, mode):
    parts = relative_name(alias)
    parent = descendant_directory(root, parts[:-1], create=True)
    descriptor = None
    try:
        descriptor = os.open(parts[-1], os.O_WRONLY | os.O_CREAT | os.O_EXCL
                             | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600, dir_fd=parent)
        pending = memoryview(body)
        while pending:
            written = os.write(descriptor, pending)
            require(written > 0, 'complete-output-write')
            pending = pending[written:]
        os.fchmod(descriptor, mode)
    finally:
        if descriptor is not None:
            os.close(descriptor)
        os.close(parent)


def declared_tree(root, expected):
    """Inspect names and modes only; never interpret upstream test content."""
    actual = set()
    expected_directories = {alias[:position] for alias in expected
                            for position, character in enumerate(alias) if character == '/'}
    directories = 0
    pending = [(os.dup(root), '')]
    try:
        while pending:
            descriptor, prefix = pending.pop()
            try:
                directories += 1
                require(directories <= 512, 'directory-count-bound')
                entries = os.listdir(descriptor)
                require(len(entries) <= 256, 'directory-entry-bound')
                for name in entries:
                    relative_name(name)
                    info = os.stat(name, dir_fd=descriptor, follow_symlinks=False)
                    alias = prefix + name
                    if stat.S_ISDIR(info.st_mode):
                        require(alias in expected_directories, 'declared-directory-only')
                        pending.append((os.open(name, DIR_FLAGS, dir_fd=descriptor), alias + '/'))
                    else:
                        require(stat.S_ISREG(info.st_mode), 'regular-tree-input-only')
                        actual.add(alias)
                        require(len(actual) <= 256, 'file-count-bound')
            finally:
                os.close(descriptor)
        require(actual == expected, 'complete-declared-file-set')
    finally:
        for descriptor, _ in pending:
            os.close(descriptor)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    os.umask(0o077)
    descriptors = []
    created = False
    try:
        # Paths are canonical; symlink ancestors are refused, including /tmp on macOS.
        package = Path(__file__).absolute().parent
        package_fd = open_directory(package)
        descriptors.append(package_fd)
        repository_fd = open_directory(args.repository)
        descriptors.append(repository_fd)
        index_bytes, index_fact = read_file(package_fd, 'source-index.json', 1024 * 1024)
        require(index_fact['sha256'] == INDEX_SHA256 and index_fact['mode'] == '0o644',
                'frozen-source-index')
        index = json.loads(index_bytes)
        require(index.get('schema') == 'prisena-app-auth-nn-directory-normal-source-v1'
                and index.get('sourceOnlyNoRuntime') is True, 'source-index-schema')
        files = index['files']
        require(type(files) is dict and len(files) == 235, 'source-index-count')
        total = 0
        for alias, fact in files.items():
            relative_name(alias)
            require(type(fact) is dict and set(fact) == {'sha256', 'bytes', 'mode'}
                    and type(fact['sha256']) is str
                    and re.fullmatch('[a-f0-9]{64}', fact['sha256']) is not None
                    and type(fact['bytes']) is int and 0 <= fact['bytes'] <= MAX_FILE
                    and fact['mode'] in ('0o644', '0o755'), 'source-index-fact')
            total += fact['bytes']
        require(total <= MAX_TOTAL, 'source-total-bound')
        bindings_alias = 'application-reference/source-bindings.json'
        bindings_bytes, bindings_fact = read_file(
            package_fd, 'inputs/unmapped/' + bindings_alias, 131072)
        require(bindings_fact == files[bindings_alias], 'frozen-root-bindings')
        bindings_document = json.loads(bindings_bytes)
        require(bindings_document.get('schema') == 'prisena-app-auth-nn-directory-normal-root-bindings-v1',
                'root-bindings-schema')
        bindings = bindings_document['bindings']
        require(type(bindings) is dict and len(bindings) == 209
                and set(bindings) <= set(files), 'root-bindings-count')
        for original in bindings.values():
            relative_name(original)
        require(len(set(bindings.values())) == len(bindings), 'unique-root-bindings')
        unmapped = set(files) - set(bindings)
        require(len(unmapped) == 26, 'unmapped-input-count')
        inputs_fd = descendant_directory(package_fd, ['inputs', 'unmapped'])
        descriptors.append(inputs_fd)
        declared_tree(inputs_fd, unmapped)
        # Refuse an existing output; create only a direct child of a canonical temp root.
        output = absolute_name(args.output)
        permitted = {Path('/tmp').resolve(), Path('/private/tmp').resolve()}
        require(output.parent in permitted
                and re.fullmatch('prisena-app-nn-source-[a-z0-9-]{1,48}', output.name),
                'fresh-private-temp-output-required')
        parent_fd = open_directory(output.parent)
        descriptors.append(parent_fd)
        os.mkdir(output.name, 0o700, dir_fd=parent_fd)
        created = True
        output_fd = os.open(output.name, DIR_FLAGS, dir_fd=parent_fd)
        descriptors.append(output_fd)
        output_info = os.fstat(output_fd)
        require(stat.S_IMODE(output_info.st_mode) == 0o700
                and output_info.st_uid == os.getuid(), 'private-owned-output')
        for alias, expected in sorted(files.items()):
            origin, name = (repository_fd, bindings[alias]) if alias in bindings else (inputs_fd, alias)
            body, fact = read_file(origin, name)
            require(fact == expected, 'source-binding-identity')
            write_file(output_fd, alias, body, int(expected['mode'], 8))
        write_file(output_fd, 'source-index.json', index_bytes, 0o644)
        declared_tree(output_fd, set(files) | {'source-index.json'})
        for alias, expected in sorted(files.items()):
            require(read_file(output_fd, alias)[1] == expected, 'reconstructed-source-identity')
            origin, name = (repository_fd, bindings[alias]) if alias in bindings else (inputs_fd, alias)
            require(read_file(origin, name)[1] == expected, 'source-before-after-identity')
        require(read_file(package_fd, 'source-index.json')[1] == index_fact
                and read_file(output_fd, 'source-index.json')[1] == index_fact,
                'index-before-after-identity')
        require(identity(os.fstat(output_fd)) == identity(os.stat(
            output.name, dir_fd=parent_fd, follow_symlinks=False)), 'output-name-identity')
        print(json.dumps({'schema': 'prisena-app-auth-nn-directory-normal-assembly-v1', 'passed': True,
                          'sourceIndexSha256': INDEX_SHA256, 'inputFiles': 235,
                          'repositoryBindings': 209, 'storedUnmappedInputs': 26,
                          'inputBytes': total, 'sourceBeforeAfterEqual': True,
                          'completeReconstructionEqual': True, 'sourceOnly': True,
                          'cargoOrDockerOrClientExecuted': False}, sort_keys=True))
        return 0
    except BaseException as error:
        code = str(error) if isinstance(error, Refusal) else type(error).__name__
        print(json.dumps({'schema': 'prisena-app-auth-nn-directory-normal-assembly-v1', 'passed': False,
                          'failure': code, 'partialPrivateOutputMayRemain': created,
                          'cargoOrDockerOrClientExecuted': False}, sort_keys=True))
        return 1
    finally:
        for descriptor in reversed(descriptors):
            os.close(descriptor)


if __name__ == '__main__':
    raise SystemExit(main())
