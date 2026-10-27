#!/usr/bin/env python3
"""Verify every source entry/mode and exact three-file incremental patch."""
import difflib
import hashlib
import json
import pathlib
import stat
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
from prepare_source import FILES, LOADING, prepare, sha

HERE = pathlib.Path(__file__).resolve().parent


def inventory(root):
    result = {'.': {'type': 'directory', 'mode': oct(stat.S_IMODE(root.stat().st_mode))}}
    for path in sorted(root.rglob('*')):
        name, metadata = str(path.relative_to(root)), path.lstat()
        row = {'mode': oct(stat.S_IMODE(metadata.st_mode))}
        if stat.S_ISREG(metadata.st_mode):
            row.update(type='file', bytes=metadata.st_size, sha256=sha(path))
        elif stat.S_ISDIR(metadata.st_mode):
            row['type'] = 'directory'
        else:
            raise RuntimeError('unexpected source entry type: ' + name)
        result[name] = row
    return result


def verify(archive, actual):
    manifest = json.loads((HERE / 'source-changes.json').read_text())
    with tempfile.TemporaryDirectory(prefix='prisena-memory-factory-source-check-') as temporary:
        temporary = pathlib.Path(temporary)
        expected = temporary / 'expected'
        prepare(archive, expected)
        expected_rows, actual_rows = inventory(expected), inventory(actual)
        if expected_rows != actual_rows:
            changed = [name for name in sorted(set(expected_rows) | set(actual_rows))
                       if expected_rows.get(name) != actual_rows.get(name)]
            raise RuntimeError('factory full source/mode mismatch: ' + ', '.join(changed[:20]))
        predecessor = temporary / 'predecessor'
        subprocess.run([sys.executable, str(LOADING / 'prepare_source.py'), str(archive),
                        str(predecessor)], check=True, stdout=subprocess.DEVNULL)
        old_rows = inventory(predecessor)
        changed = {name for name in set(old_rows) | set(actual_rows)
                   if old_rows.get(name) != actual_rows.get(name)}
        if changed != set(FILES) or set(row['path'] for row in manifest['changes']) != set(FILES):
            raise RuntimeError('incremental source/mode path set mismatch')
        patch = []
        for row in manifest['changes']:
            name = row['path']
            before = (predecessor / name).read_bytes() if name in old_rows else b''
            after = (actual / name).read_bytes()
            if (row['predecessorSha256'] != (hashlib.sha256(before).hexdigest() if name in old_rows else None) or
                row['predecessorMode'] != (old_rows[name]['mode'] if name in old_rows else None) or
                row['patchedSha256'] != actual_rows[name]['sha256'] or
                row['patchedMode'] != actual_rows[name]['mode']):
                raise RuntimeError('incremental source/mode identity mismatch: ' + name)
            patch.extend(difflib.unified_diff(before.decode().splitlines(True), after.decode().splitlines(True),
                fromfile='a/' + name if name in old_rows else '/dev/null', tofile='b/' + name))
        value = ''.join(patch).encode()
        if value != (HERE / 'memory-factory.patch').read_bytes() or hashlib.sha256(value).hexdigest() != manifest['patchSha256']:
            raise RuntimeError('exact incremental factory patch mismatch')
        return {'originalEntries': 4865, 'predecessorEntries': len(old_rows),
                'actualEntries': len(actual_rows), 'incrementalFiles': len(FILES),
                'fullSourceAndModesMatch': True, 'allPredecessorAndIncrementalPatchesVerified': True}


def main():
    if len(sys.argv) != 3:
        raise SystemExit('usage: verify_source.py EXACT_ARCHIVE ACTUAL_SOURCE_DIRECTORY')
    print(json.dumps(verify(*(pathlib.Path(value).resolve() for value in sys.argv[1:]))))

if __name__ == '__main__':
    main()
