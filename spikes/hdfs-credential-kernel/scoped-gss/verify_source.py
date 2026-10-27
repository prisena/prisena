#!/usr/bin/env python3
"""Compare an actual experiment tree with exact archive + checked constructors."""
import difflib
import hashlib
import json
import pathlib
import stat
import subprocess
import sys
import tempfile
import tarfile

HERE = pathlib.Path(__file__).resolve().parent

def inventory(root):
    result = {'.': {'mode': oct(stat.S_IMODE(root.stat().st_mode)), 'type': 'directory'}}
    for path in sorted(root.rglob('*')):
        relative = str(path.relative_to(root))
        metadata = path.lstat()
        if stat.S_ISLNK(metadata.st_mode):
            raise RuntimeError(f'unexpected symlink: {relative}')
        row = {'mode': oct(stat.S_IMODE(metadata.st_mode))}
        if path.is_file():
            row.update(type='file', sha256=hashlib.sha256(path.read_bytes()).hexdigest())
        elif path.is_dir():
            row['type'] = 'directory'
        else:
            raise RuntimeError(f'unexpected source entry: {relative}')
        result[relative] = row
    return result

def main():
    archive, actual = map(pathlib.Path, sys.argv[1:])
    with tempfile.TemporaryDirectory(prefix='prisena-scoped-source-check-') as temporary:
        root = pathlib.Path(temporary)
        subprocess.run([sys.executable, str(HERE / 'prepare_source.py'), str(archive),
                        str(root / 'source')], check=True, stdout=subprocess.DEVNULL)
        expected, found = inventory(root / 'source'), inventory(actual)
        if expected != found:
            changed = [name for name in sorted(set(expected) | set(found))
                       if expected.get(name) != found.get(name)]
            raise RuntimeError('source/mode mismatch: ' + ', '.join(changed[:20]))
        committed = json.loads((HERE / 'upstream-inventory.json').read_text())
        rebuilt = json.loads((root / 'upstream-inventory.json').read_text())
        if committed != rebuilt:
            raise RuntimeError('original source/mode inventory mismatch')
        originals = {row['path']: row for row in committed['entries']}
        manifest = json.loads((HERE / 'source-changes.json').read_text())
        patch = (HERE / 'scoped-source.patch').read_bytes()
        if hashlib.sha256(patch).hexdigest() != manifest['patchSha256']:
            raise RuntimeError('exact patch digest mismatch')
        changed = {name for name, row in found.items() if row['type'] == 'file' and
                   (name not in originals or row['sha256'] != originals[name].get('sha256') or
                    row['mode'] != originals[name]['mode'])}
        if changed != {row['path'] for row in manifest['changes']}:
            raise RuntimeError('exact patch path set mismatch')
        original_bytes = {}
        with tarfile.open(archive, 'r:gz') as stream:
            for member in stream:
                if member.isfile():
                    name = str(pathlib.PurePosixPath(member.name).relative_to('krb5-1.22.2'))
                    if name in changed:
                        original_bytes[name] = stream.extractfile(member).read()
        exact_patch = []
        for name in sorted(changed):
            before = original_bytes.get(name, b'')
            after = (actual / name).read_bytes()
            exact_patch.extend(difflib.unified_diff(
                before.decode().splitlines(True), after.decode().splitlines(True),
                fromfile='a/' + name if name in original_bytes else '/dev/null', tofile='b/' + name))
        if ''.join(exact_patch).encode() != patch:
            raise RuntimeError('patch bytes do not describe actual source')
        for row in manifest['changes']:
            name = row['path']
            original = originals.get(name)
            if (row['patchedSha256'] != found[name]['sha256'] or
                row['patchedMode'] != found[name]['mode'] or
                row['originalSha256'] != (original['sha256'] if original else None) or
                row['originalMode'] != (original['mode'] if original else None)):
                raise RuntimeError('changed-source identity mismatch: ' + name)
        print(json.dumps({'matchedEntries': len(found), 'originalEntries': len(committed['entries'])}))

if __name__ == '__main__':
    main()
