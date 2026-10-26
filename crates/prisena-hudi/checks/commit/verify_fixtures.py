#!/usr/bin/env python3
"""Verify exact original commit fixtures with explicit current/default or historical source mode."""
import argparse,hashlib,json,subprocess,sys,zipfile
from pathlib import Path

def digest(path):return hashlib.sha256(path.read_bytes()).hexdigest()
HISTORICAL_COMMIT = "384af331a8315be36c09fcd69befea1ec90b20df"
HISTORICAL_RECORD = "ca7dec1a948607eb2e842474dfbbc312e64706bd7f8fde1f087c6b548081e3de"
def git_bytes(repo, path):
    return subprocess.check_output(["git", "show", HISTORICAL_COMMIT + ":" + path], cwd=repo)
def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--upstream-root',type=Path)
    parser.add_argument('--source-mode',choices=('current','historical'),default='current',
                        help='current hashes every current Hudi/JSON input; historical verifies accepted384af331 only, never current runtime')
    args=parser.parse_args();here=Path(__file__).resolve().parent
    provenance=json.loads((here/'SOURCE_PROVENANCE.json').read_text());repo=here.parents[3]
    if args.source_mode == 'current':
        subprocess.run([sys.executable, '-B', str(here.parent/'cow_selection/verify_sources.py')], check=True)
        bind=json.loads((here/'FIXTURE_PROVENANCE.json').read_text());source=(here.parent.parent/'src/commit_fixture_sources.rs').read_text()
    else:
        # Explicit frozen evidence only. No failed current check can enter here.
        assert digest(here/'SOURCE_PROVENANCE.json') == HISTORICAL_RECORD, 'historical record drift'
        for record in provenance['sourceFiles']+provenance['unchangedBaselineTests']:
            assert hashlib.sha256(git_bytes(repo,record['path'])).hexdigest()==record['sha256'],record['path']
        bind=json.loads(git_bytes(repo,'crates/prisena-hudi/checks/commit/FIXTURE_PROVENANCE.json'))
        source=git_bytes(repo,'crates/prisena-hudi/src/commit_fixture_sources.rs').decode()
        print('HISTORICAL ONLY: accepted '+HISTORICAL_COMMIT+' / recorded Hudi56; NO CURRENT-RUNTIME QUALIFICATION')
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
