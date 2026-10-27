#!/usr/bin/env python3
"""Verify the full source/mode tree and the exact two-file incremental patch."""
import difflib
import hashlib
import json
import pathlib
import stat
import sys
import tempfile

sys.dont_write_bytecode = True
from prepare_source import prepare, check_predecessor

HERE = pathlib.Path(__file__).resolve().parent

def inventory(root):
    rows = {'.': {'type': 'directory', 'mode': oct(stat.S_IMODE(root.stat().st_mode))}}
    for path in sorted(root.rglob('*')):
        metadata = path.lstat()
        name = str(path.relative_to(root))
        if stat.S_ISLNK(metadata.st_mode):
            raise RuntimeError('unexpected source symlink: ' + name)
        row = {'mode': oct(stat.S_IMODE(metadata.st_mode))}
        if stat.S_ISREG(metadata.st_mode):
            row.update(type='file', bytes=metadata.st_size,
                       sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        elif stat.S_ISDIR(metadata.st_mode):
            row['type'] = 'directory'
        else:
            raise RuntimeError('unexpected source file type: ' + name)
        rows[name] = row
    return rows


def verify(archive, actual):
    check_predecessor()
    manifest = json.loads((HERE / 'source-changes.json').read_text())
    with tempfile.TemporaryDirectory(prefix='prisena-loading-source-check-') as temporary:
        expected = pathlib.Path(temporary) / 'source'
        prepare(archive, expected)
        expected_rows, actual_rows = inventory(expected), inventory(actual)
        if expected_rows != actual_rows:
            changed = [name for name in sorted(set(expected_rows) | set(actual_rows))
                       if expected_rows.get(name) != actual_rows.get(name)]
            raise RuntimeError('actual loading source/mode mismatch: ' + ', '.join(changed[:20]))
        # The exact predecessor verified above retains its official originals in
        # the inventory; configure inputs are unchanged by that predecessor patch.
        old = json.loads((HERE.parent / 'scoped-gss/upstream-inventory.json').read_text())
        originals = {row['path']: row for row in old['entries']}
        patch = []
        import tarfile
        with tarfile.open(archive, 'r:gz') as stream:
            for row in manifest['changes']:
                name = row['path']
                before = stream.extractfile('krb5-1.22.2/' + name).read()
                after = (actual / name).read_bytes()
                found = actual_rows[name]
                if (hashlib.sha256(before).hexdigest() != row['predecessorSha256'] or
                    originals[name]['mode'] != row['predecessorMode'] or
                    found['sha256'] != row['patchedSha256'] or
                    found['mode'] != row['patchedMode']):
                    raise RuntimeError('incremental configure identity mismatch: ' + name)
                patch.extend(difflib.unified_diff(before.decode().splitlines(True),
                    after.decode().splitlines(True), fromfile='a/' + name, tofile='b/' + name))
        patch_bytes = ''.join(patch).encode()
        if set(row['path'] for row in manifest['changes']) != {'src/configure', 'src/configure.ac'}:
            raise RuntimeError('unexpected incremental patch paths')
        if (patch_bytes != (HERE / 'loading-source.patch').read_bytes() or
            hashlib.sha256(patch_bytes).hexdigest() != manifest['patchSha256']):
            raise RuntimeError('incremental patch bytes mismatch')
        return {'sourceEntries': len(actual_rows), 'originalEntries': len(old['entries']),
                'incrementalFiles': 2, 'fullSourceAndModesMatch': True,
                'exactPredecessorAndIncrementalPatchesMatch': True}


def main():
    if len(sys.argv) != 3:
        raise SystemExit('usage: verify_source.py EXACT_ARCHIVE ACTUAL_SOURCE_DIRECTORY')
    print(json.dumps(verify(*(pathlib.Path(value).resolve() for value in sys.argv[1:]))))

if __name__ == '__main__':
    main()
