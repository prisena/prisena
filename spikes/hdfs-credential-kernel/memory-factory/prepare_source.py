#!/usr/bin/env python3
"""Reconstruct exact loading source and add only the controlled MEMORY factory."""
import hashlib
import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
LOADING = HERE.parent / 'loading'
ARCHIVE_SHA256 = '3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13'
FILES = ('src/include/prisena_kt_memory.h', 'src/lib/krb5/keytab/kt_memory.c',
         'src/lib/krb5/libkrb5.exports')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_predecessor():
    frozen = json.loads((HERE / 'predecessor.json').read_text())
    for name, expected in frozen['sha256'].items():
        if sha(LOADING / name) != expected:
            raise RuntimeError('frozen loading predecessor changed: ' + name)
    record = json.loads((LOADING / 'verification.json').read_text())
    for name, expected in record['inputSha256'].items():
        if sha(LOADING / name) != expected:
            raise RuntimeError('loading verification/source mismatch: ' + name)
    if sha(HERE.parent / 'profile/immutable_profile.c') != record['profileAdapterSha256']:
        raise RuntimeError('immutable-profile predecessor changed')


def prepare(archive, destination):
    check_predecessor()
    if sha(archive) != ARCHIVE_SHA256:
        raise RuntimeError('official MIT archive identity mismatch')
    if destination.exists():
        raise RuntimeError('source destination must not exist')
    subprocess.run([sys.executable, str(LOADING / 'prepare_source.py'), str(archive),
                    str(destination)], check=True, stdout=subprocess.DEVNULL)
    subprocess.run([sys.executable, str(LOADING / 'verify_source.py'), str(archive),
                    str(destination)], check=True, stdout=subprocess.DEVNULL)
    header = destination / FILES[0]
    if header.exists():
        raise RuntimeError('controlled header unexpectedly exists')
    header.write_bytes((HERE / 'native_factory.h').read_bytes())
    header.chmod(0o644)
    path = destination / FILES[1]
    text = path.read_text()
    needle = '#include "kt-int.h"\n'
    marker = '/*\n * This is an implementation specific resolver.'
    if text.count(needle) != 1 or text.count(marker) != 1:
        raise RuntimeError('exact MEMORY factory source context mismatch')
    text = text.replace(needle, needle + '#include "prisena_kt_memory.h"\n')
    text = text.replace(marker, (HERE / 'factory.inc').read_text() + '\n' + marker)
    path.write_text(text)
    exports = destination / FILES[2]
    text = exports.read_text()
    if 'prisena_kt_memory_create_exclusive' in text:
        raise RuntimeError('factory export unexpectedly exists')
    exports.write_text(text + 'prisena_kt_memory_create_exclusive\n')


def main():
    if len(sys.argv) != 3:
        raise SystemExit('usage: prepare_source.py EXACT_ARCHIVE NEW_SOURCE_DIRECTORY')
    archive, source = (pathlib.Path(value).resolve() for value in sys.argv[1:])
    prepare(archive, source)
    print(json.dumps({'source': str(source), 'incrementalFiles': list(FILES),
                      'allPredecessorSourceModesAndPatchesVerified': True}))

if __name__ == '__main__':
    main()
