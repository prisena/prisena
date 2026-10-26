#!/usr/bin/env python3
"""Verify current leaf source and exact original v6 COW properties/inventories.

Without --upstream-root only local binds are checked; the option additionally
checks all seven exact official ZIPs, complete table-root member inventories and bytes.
No archive extraction, engine invocation, source writes or row materialization.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import zipfile


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def rust_fixture(table):
    name = table["table"]
    active, physical = [], []
    for entry in table["entries"]:
        path = entry["path"].rstrip("/")
        if not path:
            continue
        kind = "Directory" if entry["kind"] == "directory" else "File"
        prefix = 'Member{name:' + json.dumps(path) + ',kind:Kind::' + kind + ',bytes:' + str(entry["bytes"])
        physical.append(prefix + ',payload:None}')
        if path.startswith(".hoodie/") and "/" not in path[len(".hoodie/"):]:
            short = path[len(".hoodie/"):]
            payload = "None"
            if short == "hoodie.properties":
                payload = 'Some(include_bytes!(' + json.dumps('../checks/cow_selection/testdata/' + name + '/' + path) + '))'
            elif short.endswith((".commit", ".replacecommit")):
                payload = 'Some(include_bytes!(' + json.dumps('../checks/commit/testdata/' + name + '/' + path) + '))'
            active.append('Member{name:' + json.dumps(short) + ',kind:Kind::' + kind + ',bytes:' + str(entry["bytes"]) + ',payload:' + payload + '}')
    latest = 'Some(' + json.dumps(table["expectedLatest"]) + ')' if table["expectedLatest"] else 'None'
    properties = '../checks/cow_selection/testdata/' + name + '/.hoodie/hoodie.properties'
    return ('Fixture{name:' + json.dumps(name) + ',input:Input{properties:include_bytes!(' + json.dumps(properties)
            + '),active:Namespace{directory:".hoodie",members:&[' + ','.join(active)
            + '],truncated:false},archive:Namespace{directory:".hoodie/archived",members:&[],truncated:false},physical:PhysicalInventory{members:&['
            + ','.join(physical) + '],truncated:false}},latest:' + latest + ',expected:&['
            + ','.join(json.dumps(path) for path in table["expectedSelected"]) + ']},')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream-root", type=Path)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    repo = here.parents[3]
    subprocess.run([sys.executable, '-B', str(here/'verify_sources.py')], check=True)
    binding = json.loads((here/'FIXTURE_PROVENANCE.json').read_text())
    assert binding["officialHudiCommit"] == "cc5365b59a4fc84051718fbb40abe2dd444ce0ba"
    assert len(binding["fixtures"]) == 7
    fixture_source = (repo/'crates/prisena-hudi/src/cow_selection_fixture_sources.rs').read_text()
    generated = fixture_source[fixture_source.index('pub(crate) static ALL:'):]
    expected_source = 'pub(crate) static ALL:&[Fixture]=&[\n' + '\n'.join(rust_fixture(table) for table in binding["fixtures"]) + '\n];\n'
    assert generated == expected_source, 'compiled source fixture/inventory/selection drift'
    lib = (repo/'crates/prisena-hudi/src/lib.rs').read_text()
    assert '#[cfg(test)]\nmod cow_selection_fixture_sources;' in lib, 'fixtures must be test-only'
    expected_copies = set()
    payloads = 0
    for table in binding["fixtures"]:
        name = table["table"]
        entries = table["entries"]
        assert len({entry["path"] for entry in entries}) == len(entries), name
        assert table["expectedSelected"] == sorted(set(table["expectedSelected"])), name
        for selected in table["expectedSelected"]:
            assert any(entry["path"] == selected and entry["kind"] == "file" and selected.endswith('.parquet') for entry in entries), selected
        for entry in entries:
            path = entry["path"]
            if path == '.hoodie/hoodie.properties':
                relative = name + '/' + path
                expected_copies.add(relative)
                copied = here/'testdata'/relative
                assert copied.stat().st_size == entry["bytes"] and digest(copied) == entry["sha256"], copied
            elif path.endswith(('.commit', '.replacecommit')):
                copied = here.parent/'commit/testdata'/name/path
                assert copied.stat().st_size == entry["bytes"] and digest(copied) == entry["sha256"], copied
                payloads += 1
        if args.upstream_root:
            original = args.upstream_root/table["archive"]
            assert digest(original) == table["archiveSha256"], original
            with zipfile.ZipFile(original) as archive:
                prefix = name + '/'
                actual = {member.filename[len(prefix):]: member for member in archive.infolist() if member.filename.startswith(prefix) and member.filename != prefix}
                assert len(actual) == sum(member.filename.startswith(prefix) and member.filename != prefix for member in archive.infolist()), 'duplicate table-root ZIP member'
                assert set(actual) == {entry["path"] for entry in entries}, name
                for entry in entries:
                    member = actual[entry["path"]]
                    assert member.file_size == entry["bytes"], member.filename
                    assert ('directory' if member.is_dir() else 'file') == entry["kind"], member.filename
                    assert oct(member.external_attr >> 16) == entry["zipMode"], member.filename
                    assert hashlib.sha256(archive.read(member)).hexdigest() == entry["sha256"], member.filename
    actual_copies = {path.relative_to(here/'testdata').as_posix() for path in (here/'testdata').rglob('*') if path.is_file()}
    assert actual_copies == expected_copies, actual_copies ^ expected_copies
    assert len(expected_copies) == 7 and payloads == 12
    print('PASS CURRENT: seven exact properties copies, reused12 original payloads, complete compiled inventories/selected-path expectations'
          + ('; seven exact official ZIPs and table-root inventories/modes/content hashes' if args.upstream_root else '; original ZIP verification NOT RUN'))


if __name__ == '__main__':
    main()
