#!/usr/bin/env python3
"""Verify exact original JSON metadata only; no Rust/rows/source acceptance."""
from pathlib import Path
import argparse, hashlib, io, json, zipfile
HERE=Path(__file__).resolve().parent
EXPECTED_MANIFEST='b042832f58375d521f3af53ab6e1db9bc748ca230ccb7d3582ebe291eee160f8'
def sha(raw): return hashlib.sha256(raw).hexdigest()
def read(path, cap):
    with path.open('rb') as stream: raw=stream.read(cap+1)
    assert len(raw)<=cap, 'bounded input exceeded: '+str(path)
    return raw
def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--original-root', type=Path)
    args=p.parse_args()
    raw=read(HERE/'FIXTURE_PROVENANCE.json',65536)
    assert sha(raw)==EXPECTED_MANIFEST, 'fixed fixture manifest identity changed'
    data=json.loads(raw)
    assert data['commit']=='cc5365b59a4fc84051718fbb40abe2dd444ce0ba'
    assert len(data['tables'])==10 and len(data['fixtures'])==17
    expected={f['local'] for f in data['fixtures']}
    assert len(expected)==17
    actual={p.relative_to(HERE).as_posix() for p in (HERE/'testdata').iterdir()}
    assert actual==expected, 'local JSON member inventory differs'
    for f in data['fixtures']:
        file=HERE/f['local']
        assert file.is_file() and not file.is_symlink()
        body=read(file,32768)
        assert len(body)==f['bytes'] and sha(body)==f['sha256']
    if args.original_root is not None:
        for t in data['tables']:
            raw=read(args.original_root/t['archive'],32*1024*1024)
            assert len(raw)==t['bytes'] and sha(raw)==t['sha256']
            z=zipfile.ZipFile(io.BytesIO(raw)); infos=z.infolist()
            assert len(infos)<=512 and len({i.filename for i in infos})==len(infos)
            declared=[f for f in data['fixtures'] if f['archive']==t['archive']]
            actual={i.filename for i in infos if not i.is_dir() and '/.hoodie/' in i.filename and i.filename.endswith('.deltacommit') and not i.filename.startswith('__MACOSX/')}
            assert actual=={f['member'] for f in declared} and len(actual)==t['completed_deltacommits']
            for f in declared:
                info=z.getinfo(f['member']);assert info.file_size<=32768 and not info.is_dir()
                with z.open(info) as stream: original=stream.read(32769)
                assert original==read(HERE/f['local'],32768) and len(original)==info.file_size
        print('PASS exact10 original ZIPs /17 JSON members; Rust and native acceptance NOT RUN')
    else:
        print('PASS local17 exact JSON metadata copies; original ZIP verification NOT RUN; no Rust/native qualification')
if __name__=='__main__': main()
