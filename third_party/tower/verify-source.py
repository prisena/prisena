#!/usr/bin/env python3
"""Verify the exact published source and maintained native ownership patch."""
import difflib
import hashlib
import json
from pathlib import Path
import stat
import tarfile

ROOT = Path(__file__).resolve().parent


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    policy = json.loads((ROOT / "source-policy.json").read_text())
    archive = ROOT / "upstream" / f"{policy['name']}-{policy['version']}.crate"
    assert sha(archive.read_bytes()) == policy["archiveSha256"], "archive identity"
    upstream = json.loads((ROOT / "upstream/inventory.json").read_text())
    assert upstream["archiveSha256"] == policy["archiveSha256"]
    expected_originals = {row["path"]: row for row in upstream["inventory"]}
    originals = {}
    with tarfile.open(archive) as source:
        for member in source.getmembers():
            if member.isdir():
                continue
            assert member.isfile() and not member.issym() and not member.islnk()
            path = "/".join(member.name.split("/")[1:])
            assert path and ".." not in Path(path).parts and not Path(path).is_absolute()
            assert path not in originals, f"duplicate {path}"
            data = source.extractfile(member).read()
            row = expected_originals[path]
            assert member.mode == int(row["mode"], 8), f"archive mode {path}"
            assert len(data) == row["bytes"] and sha(data) == row["sha256"], path
            current = ROOT / path
            assert not current.is_symlink() and current.is_file(), f"missing {path}"
            assert stat.S_IMODE(current.stat().st_mode) == member.mode, f"mode {path}"
            if path not in policy["patched"]:
                assert current.read_bytes() == data, f"unapproved edit {path}"
            originals[path] = data
    assert set(originals) == set(expected_originals), "incomplete original inventory"
    patch = "".join(
        line
        for path in policy["patched"]
        for line in difflib.unified_diff(
            originals.get(path, b"").decode().splitlines(keepends=True),
            (ROOT / path).read_text().splitlines(keepends=True),
            fromfile="a/" + path if path in originals else "/dev/null",
            tofile="b/" + path,
        )
    )
    assert (ROOT / "native-ownership.patch").read_text() == patch, "exact patch drift"
    inventory = json.loads((ROOT / "source-inventory.json").read_text())
    assert inventory["upstreamArchiveSha256"] == policy["archiveSha256"]
    actual = {
        str(path.relative_to(ROOT))
        for path in ROOT.rglob("*")
        if path.is_file() and "__pycache__" not in path.relative_to(ROOT).parts
    }
    assert actual == set(inventory["maintained"]) | {"source-inventory.json"}
    for path, row in inventory["maintained"].items():
        file = ROOT / path
        assert not file.is_symlink(), path
        assert file.stat().st_size == row["bytes"] and sha(file.read_bytes()) == row["sha256"], path
        assert stat.S_IMODE(file.stat().st_mode) == int(row["mode"], 8), path
    print(f"{policy['name']} {policy['version']}: complete {len(originals)} upstream files, exact patch, {len(actual)} maintained files/modes verified")


if __name__ == "__main__":
    main()
