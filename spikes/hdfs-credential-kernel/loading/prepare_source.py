#!/usr/bin/env python3
"""Reconstruct exact merged scoped source, then disable native macOS CCAPI."""
import hashlib
import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
SCOPED = HERE.parent / 'scoped-gss'
ARCHIVE_SHA256 = '3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13'
OLD = '''  # macOS 10.6 (Darwin 11) uses the KCM type by default.  macOS 11
  # (Darwin 20) uses an xpc-based cache type called XCACHE by default.
  # We can access either of these collections via a macos-specific
  # implementation of the API cache type.  Build the KCM Mach RPC
  # support.
  OSX=osx
  macos_defccname=API:
  MACOS_FRAMEWORK="-framework Kerberos"
'''
NEW = '''  # Prisena loading-only cohort: omit native macOS CCAPI registration
  # and the Apple Kerberos framework dependency.  MEMORY is a build
  # default only; explicit owned profiles remain mandatory at the facade.
  # KCM Mach RPC support is still built and is NOT qualified by this change.
  OSX=osx
  macos_defccname=MEMORY:prisena-loading-no-credentials
'''

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def check_predecessor():
    frozen = json.loads((HERE / 'predecessor.json').read_text())
    for relative, expected in frozen['sha256'].items():
        if sha(HERE.parent / relative) != expected:
            raise RuntimeError('merged predecessor input changed: ' + relative)
    record = json.loads((SCOPED / 'verification.json').read_text())
    if record['archiveSha256'] != ARCHIVE_SHA256:
        raise RuntimeError('predecessor archive identity mismatch')
    for name in frozen['recordedSourceInputs']:
        if sha(SCOPED / name) != record['inputSha256'][name]:
            raise RuntimeError('predecessor verification/source mismatch: ' + name)


def apply_policy(source):
    for name in ('src/configure.ac', 'src/configure'):
        path = source / name
        text = path.read_text()
        if text.count(OLD) != 1:
            raise RuntimeError('exact Darwin configure context mismatch: ' + name)
        path.write_text(text.replace(OLD, NEW))


def prepare(archive, destination):
    check_predecessor()
    if sha(archive) != ARCHIVE_SHA256:
        raise RuntimeError('official MIT archive identity mismatch')
    if destination.exists():
        raise RuntimeError('source destination must not exist')
    subprocess.run([sys.executable, str(SCOPED / 'prepare_source.py'), str(archive),
                    str(destination)], check=True, stdout=subprocess.DEVNULL)
    # This performs full original inventory/mode and exact predecessor-patch checks.
    subprocess.run([sys.executable, str(SCOPED / 'verify_source.py'), str(archive),
                    str(destination)], check=True, stdout=subprocess.DEVNULL)
    apply_policy(destination)


def main():
    if len(sys.argv) != 3:
        raise SystemExit('usage: prepare_source.py EXACT_ARCHIVE NEW_SOURCE_DIRECTORY')
    archive, destination = (pathlib.Path(value).resolve() for value in sys.argv[1:])
    prepare(archive, destination)
    print(json.dumps({'source': str(destination), 'configurationFilesChanged': 2,
                      'predecessorInventoryAndPatchVerified': True}))

if __name__ == '__main__':
    main()
