#!/usr/bin/env python3
"""Bounded exact original-ZIP check only; no Rust/schema/record admission."""
import hashlib, io, json, struct, zipfile
from pathlib import Path
HERE = Path(__file__).resolve().parent
MANIFEST = HERE / 'FIXTURE_PROVENANCE.json'
ARCHIVE_PATH = '/private/tmp/prisena-hudi-cohort-run-03/upstream/crates/test/data/sample_table/mor/parquet/v6_nonpartitioned.zip'
ARCHIVE_BYTES = 28935
ARCHIVE_SHA = '3f94b2b1ffd21485ea3f3a0c0c7dfa8fd298fa83694c8d7a7b64d7c849d32bd1'

def sha(raw):
    return hashlib.sha256(raw).hexdigest()

def snapshot(path, size, digest):
    with path.open('rb') as handle:
        raw = handle.read(size + 1)
    if len(raw) != size or sha(raw) != digest:
        raise ValueError('exact original archive changed')
    end = raw.rfind(b'PK\x05\x06', max(0, len(raw) - 65557))
    if end < 0 or len(raw) - end < 22:
        raise ValueError('missing ZIP EOCD')
    _, disk, cd_disk, disk_count, count, cd_bytes, cd_offset, comment = struct.unpack_from('<4s4H2IH', raw, end)
    if disk or cd_disk or disk_count != count or count > 512 or cd_offset + cd_bytes > end or end + 22 + comment != len(raw):
        raise ValueError('unsupported ZIP inventory extent/count')
    archive = zipfile.ZipFile(io.BytesIO(raw))
    entries = archive.infolist()
    if len(entries) != count or len({e.filename for e in entries}) != count or any(len(e.filename.encode()) > 1024 for e in entries):
        raise ValueError('ZIP name inventory differs')
    return archive

def member(z, name, maximum):
    info = z.getinfo(name)
    if info.is_dir() or info.file_size > maximum:
        raise ValueError('member exceeds finite read')
    with z.open(info) as stream:
        raw = stream.read(maximum + 1)
    if len(raw) != info.file_size or len(raw) > maximum:
        raise ValueError('member size changed')
    return raw

def main():
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('mode', choices=['verify'])
    parser.add_argument('--archive', type=Path, default=Path(ARCHIVE_PATH),
                        help='location only; exact original archive size/hash remain mandatory')
    args = parser.parse_args()
    with MANIFEST.open('rb') as handle:
        manifest_bytes = handle.read(16385)
    if len(manifest_bytes) > 16384:
        raise ValueError('fixture manifest exceeds finite input')
    data = json.loads(manifest_bytes)
    if data['archive'] != {'path': ARCHIVE_PATH, 'bytes': ARCHIVE_BYTES, 'sha256': ARCHIVE_SHA} or data['table_prefix'] != 'v6_nonpartitioned':
        raise ValueError('unknown original archive/table identity')
    z = snapshot(args.archive, ARCHIVE_BYTES, ARCHIVE_SHA)
    prefix = data['table_prefix']
    expected_members = {e.filename for e in z.infolist() if not e.is_dir() and e.filename.startswith(prefix + '/')
                        and not e.filename.endswith('.hoodie_partition_metadata')}
    declared_members = [e['member'] for e in data['members']]
    if len(declared_members) != 10 or len(set(declared_members)) != 10 or set(declared_members) != expected_members:
        raise ValueError('incomplete/duplicate/unknown original declaration members')
    if data['local_fixture_names'] != ['05.hudi-log']:
        raise ValueError('unknown local fixture identity')
    names = sorted(e.filename[len(prefix + '/.hoodie/'):] for e in z.infolist()
                   if not e.is_dir() and e.filename.startswith(prefix + '/.hoodie/')
                   and e.filename.endswith(('.deltacommit', '.deltacommit.inflight', '.deltacommit.requested')))
    if names != data['timeline_names']:
        raise ValueError('actual timeline state occurrences differ')
    for original in data['members']:
        maximum = 1024 * 1024 if original['member'].endswith('.parquet') else 32768
        if original['read_cap'] != maximum:
            raise ValueError('member read cap changed')
        raw = member(z, original['member'], maximum)
        if len(raw) != original['bytes'] or sha(raw) != original['sha256']:
            raise ValueError('original member differs: ' + original['member'])
        if 'local' in original:
            if original['local'] != 'fixtures/05.hudi-log' or '.log.' not in original['member']:
                raise ValueError('unknown copied member reference')
            local = HERE / original['local']
            with local.open('rb') as handle:
                copied = handle.read(original['read_cap'] + 1)
            if copied != raw:
                raise ValueError('exact local fixture differs')
    if sum('local' in e for e in data['members']) != 1:
        raise ValueError('copied member occurrence count differs')
    actual = {str(p.relative_to(HERE / 'fixtures')) for p in (HERE / 'fixtures').rglob('*') if p.is_file()}
    if actual != set(data['local_fixture_names']):
        raise ValueError('extra/missing local fixture')
    print('PASS exact original ZIP, one copied log and actual timeline/base declarations; Rust tests UNCOMPILED/UNRUN')

if __name__ == '__main__':
    main()
