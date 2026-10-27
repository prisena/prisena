#!/usr/bin/env python3
"""Exact original-byte fixture preparation/verification only; no log parser.

The immutable eight ZIPs and eleven exact members are declared in the sealed
manifest. This tool performs no Cargo, network, production I/O or row decoding.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path, PurePosixPath
import os
import zipfile

HERE = Path(__file__).resolve().parent
MANIFEST = HERE / 'FIXTURE_PROVENANCE.json'
EXPECTED_MANIFEST = 'fab7eecf9435dd9e0a38bbbce384e3bee7aec237936f413c270604dd82edad32'
MAX_ZIP = 32 * 1024 * 1024
MAX_MEMBER = 64 * 1024


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_bounded(path, limit):
    with path.open('rb') as handle:
        data = handle.read(limit + 1)
    if len(data) > limit:
        raise ValueError('bounded file limit: ' + str(path))
    return data


def manifest():
    raw = read_bounded(MANIFEST, 128 * 1024)
    if sha(raw) != EXPECTED_MANIFEST:
        raise ValueError('fixture manifest identity differs')
    data = json.loads(raw)
    if data['official_commit'] != 'cc5365b59a4fc84051718fbb40abe2dd444ce0ba':
        raise ValueError('wrong official source')
    entries = data['fixtures']
    if len(entries) != 11 or len(data['archives']) != 8:
        raise ValueError('expected exactly eleven members in eight archives')
    if [x['local'] for x in entries] != [f'{i:02}.hudi-log' for i in range(11)]:
        raise ValueError('local membership differs')
    pairs = {(x['archive'], x['member']) for x in entries}
    if len(pairs) != 11 or {x['archive'] for x in entries} != set(data['archives']):
        raise ValueError('duplicate or unused archive/member')
    for item in [*data['archives'], *(x['member'] for x in entries)]:
        path = PurePosixPath(item)
        if path.is_absolute() or any(p in ('', '.', '..') for p in path.parts):
            raise ValueError('noncanonical original path')
    return data


def verify_local(data):
    folder = HERE / 'fixtures'
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError('local fixtures must be a real directory')
    expected = {entry['local'] for entry in data['fixtures']}
    actual = {p.name for p in folder.iterdir()}
    if actual != expected:
        raise ValueError('local fixture inventory differs')
    for entry in data['fixtures']:
        path = folder / entry['local']
        if path.is_symlink() or not path.is_file():
            raise ValueError('local fixture must be regular')
        raw = read_bounded(path, MAX_MEMBER)
        if len(raw) != entry['bytes'] or sha(raw) != entry['sha256']:
            raise ValueError('local fixture identity differs: ' + entry['local'])


def prepare(data, original):
    folder = HERE / 'fixtures'
    if folder.exists():
        raise ValueError('preparation requires a fresh fixture directory')
    # Verify/hash every bounded snapshot BEFORE ZipFile sees its central directory.
    originals = {}
    for name, entry in data['archives'].items():
        raw = read_bounded(original / name, MAX_ZIP)
        if len(raw) != entry['bytes'] or sha(raw) != entry['sha256']:
            raise ValueError('original ZIP identity differs: ' + name)
        originals[name] = raw
    outputs = []
    for entry in data['fixtures']:
        with zipfile.ZipFile(io.BytesIO(originals[entry['archive']])) as archive:
            info = archive.infolist()
            if len(info) > 512 or len({x.filename for x in info}) != len(info):
                raise ValueError('bounded unique ZIP inventory required')
            member = archive.getinfo(entry['member'])
            if member.is_dir() or member.file_size != entry['bytes'] or member.file_size > MAX_MEMBER:
                raise ValueError('original member length/kind differs')
            with archive.open(member) as handle:
                raw = handle.read(MAX_MEMBER + 1)
            if len(raw) != entry['bytes'] or sha(raw) != entry['sha256']:
                raise ValueError('original member identity differs')
            outputs.append((entry['local'], raw))
    folder.mkdir()
    for name, raw in outputs:
        fd = os.open(folder / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
        with os.fdopen(fd, 'wb') as handle:
            handle.write(raw)
    verify_local(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=['prepare', 'verify'])
    parser.add_argument('--original-root', type=Path)
    args = parser.parse_args()
    data = manifest()
    if args.mode == 'prepare':
        if args.original_root is None:
            parser.error('prepare requires the exact original source root')
        prepare(data, args.original_root)
    else:
        if args.original_root is not None:
            parser.error('verify has no upstream read')
        verify_local(data)
    print('PASS exact original log fixtures: 11 members / 8 ZIPs; no payload decode')


if __name__ == '__main__':
    main()
