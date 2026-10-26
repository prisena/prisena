#!/usr/bin/env python3
"""Verify only exact official commit metadata copies and declared ZIP inventories."""
import argparse,hashlib,json,zipfile
from pathlib import Path

def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--upstream-root',type=Path)
    args=parser.parse_args();here=Path(__file__).resolve().parent
    provenance=json.loads((here/'SOURCE_PROVENANCE.json').read_text());repo=here.parents[3]
    for record in provenance['sourceFiles']+provenance['unchangedBaselineTests']:
        assert digest(repo/record['path'])==record['sha256'],record['path']
    bind=json.loads((here/'FIXTURE_PROVENANCE.json').read_text());source=(here.parent.parent/'src/commit_fixture_sources.rs').read_text()
    metadata=0;expected=set()
    for table in bind['fixtures']:
        archive=None
        if args.upstream_root:
            original=args.upstream_root/table['archive']
            assert digest(original)==table['archiveSha256'],original
            archive=zipfile.ZipFile(original)
        try:
            for entry in table['entries']:
                name=entry['path']
                if archive:
                    member=table['table']+'/'+name
                    assert archive.getinfo(member).file_size==entry['bytes'],member
                if name.endswith(('.commit','.replacecommit')):
                    relative=table['table']+'/'+name;expected.add(relative);path=here/'testdata'/relative
                    assert path.stat().st_size==entry['bytes'],path
                    assert digest(path)==entry['sha256'],path
                    assert json.dumps('../checks/commit/testdata/'+relative) in source,relative
                    if archive:assert hashlib.sha256(archive.read(table['table']+'/'+name)).hexdigest()==entry['sha256']
                    metadata+=1
                elif name.endswith('.parquet'):
                    # Source-coded Rust inventory is metadata/size evidence,
                    # never a row oracle or copied Parquet payload.
                    assert '('+json.dumps(name)+','+str(entry['bytes'])+')' in source,name
        finally:
            if archive:archive.close()
    actual={p.relative_to(here/'testdata').as_posix() for p in (here/'testdata').rglob('*') if p.is_file()}
    assert actual==expected,(actual^expected)
    assert metadata==12
    print(f"PASS: {metadata} exact metadata copies; seven archive binds; compiled inventory references"+('; original ZIP metadata/size verification' if args.upstream_root else ''))

if __name__=='__main__':main()
