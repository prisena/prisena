#!/usr/bin/env python3
"""Verify immutable http archive and exact maintained candidate, offline."""
import difflib
import hashlib
import json
from pathlib import Path
import stat
import tarfile

ROOT = Path(__file__).resolve().parent
ARCHIVE_SHA = '6970f50e31d6fc17d3fa27329444bfa74e196cf62e95052a3f6fee181dba6425'
PATCHED = ('src/byte_str.rs', 'src/header/map.rs', 'src/header/name.rs', 'src/header/value.rs', 'src/lib.rs', 'src/method.rs', 'src/request.rs', 'src/response.rs', 'src/uri/mod.rs', 'src/native_funding.rs', 'tests/header_map.rs')

def sha(data):
    return hashlib.sha256(data).hexdigest()

def exact_patch(originals):
    result = []
    for path in PATCHED:
        old = originals.get(path, b'').decode().splitlines(keepends=True)
        new = (ROOT / path).read_text().splitlines(keepends=True)
        result.extend(difflib.unified_diff(old, new, fromfile='a/' + path if path in originals else '/dev/null', tofile='b/' + path))
    return ''.join(result).encode()

def main():
    archive = ROOT / 'upstream/http-1.4.2.crate'
    assert sha(archive.read_bytes()) == ARCHIVE_SHA, 'immutable archive identity changed'
    upstream = json.loads((ROOT / 'upstream/inventory.json').read_text())
    assert upstream['archiveSha256'] == ARCHIVE_SHA
    recorded = {item['path']: item for item in upstream['inventory']}
    originals = {}
    with tarfile.open(archive) as tar:
        for member in tar.getmembers():
            assert member.isfile(), f'unexpected archive entry {member.name}'
            path = '/'.join(member.name.split('/')[1:])
            data = tar.extractfile(member).read()
            item = recorded[path]
            assert member.mode == int(item['mode'], 8), f'archive mode {path}'
            assert len(data) == item['bytes'] and sha(data) == item['sha256'], f'archive data {path}'
            originals[path] = data
    assert len(originals) == 35 and originals.keys() == recorded.keys(), 'full archive inventory changed'
    for path, original in originals.items():
        current = ROOT / path
        assert stat.S_IMODE(current.stat().st_mode) == int(recorded[path]['mode'], 8), f'original mode {path}'
        if path not in PATCHED:
            assert current.read_bytes() == original, f'unapproved upstream edit {path}'
    assert (ROOT / 'native-funding.patch').read_bytes() == exact_patch(originals), 'exact patch drift'
    inventory = json.loads((ROOT / 'source-inventory.json').read_text())
    expected = inventory['maintained']
    actual = {str(p.relative_to(ROOT)) for p in ROOT.rglob('*') if p.is_file() and 'target' not in p.relative_to(ROOT).parts and '__pycache__' not in p.relative_to(ROOT).parts}
    assert actual == set(expected) | {'source-inventory.json'}, f'unexpected/missing files: {sorted(actual ^ (set(expected) | {"source-inventory.json"}))}'
    for path, item in expected.items():
        file = ROOT / path
        assert not file.is_symlink(), f'unexpected symlink {path}'
        assert file.stat().st_size == item['bytes'] and sha(file.read_bytes()) == item['sha256'], f'maintained data {path}'
        assert stat.S_IMODE(file.stat().st_mode) == int(item['mode'], 8), f'maintained mode {path}'
    assert inventory['upstreamArchiveSha256'] == ARCHIVE_SHA
    print(f'http 1.4.2: complete {len(originals)}-file upstream inventory, exact patch and {len(expected)} maintained files verified')

if __name__ == '__main__':
    main()
