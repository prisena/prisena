#!/usr/bin/env python3
"""Bounded opaque full-member copies; no Parquet parser or row oracle here."""
import argparse
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import zipfile

HERE = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("bounded_gzip_fixtures", HERE.parent / "gzip/verify_fixtures.py")
GZIP = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GZIP)
MAX_TOTAL_BYTES = 32 * 1024 * 1024


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream-root", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    assert not args.write or args.upstream_root
    original_bytes = GZIP.bounded_read(HERE.parent / "gzip/FIXTURE_PROVENANCE.json", GZIP.MAX_RECORD_BYTES)
    originals = json.loads(original_bytes)
    GZIP.check_record(originals)
    bind = json.loads(GZIP.bounded_read(HERE / "FIXTURE_PROVENANCE.json", GZIP.MAX_RECORD_BYTES))
    assert bind["official_commit"] == originals["official_commit"]
    assert bind["gzip_provenance_sha256"] == hashlib.sha256(original_bytes).hexdigest()
    assert len(bind["files"]) == GZIP.MAX_FIXTURES
    inventory = json.loads(GZIP.bounded_read(HERE / "FOOTER_INVENTORY.json", GZIP.MAX_RECORD_BYTES))
    assert len(inventory["files"]) == GZIP.MAX_FIXTURES
    footer_records = {row["file"]: row for row in inventory["files"]}
    assert len(footer_records) == GZIP.MAX_FIXTURES
    assert inventory["max_footer_bytes"] == max(row["footer_bytes"] for row in footer_records.values())
    assert inventory["large_footers"] == sum(row["footer_bytes"] > 256 * 1024 for row in footer_records.values()) == 20
    source_members = {(r["archive"], r["member"]): r for r in originals["files"]}
    copies = set()
    seen_members = set()
    total = 0
    for row in bind["files"]:
        identity = (row["archive"], row["member"])
        assert identity in source_members and identity not in seen_members
        seen_members.add(identity)
        assert row["sha256"] == source_members[identity]["member_sha256"]
        assert type(row["bytes"]) is int and 0 < row["bytes"] <= GZIP.MAX_MEMBER_BYTES
        total += row["bytes"]
        assert total <= MAX_TOTAL_BYTES
        name = row["copy"]
        assert Path(name).name == name and name.endswith(".parquet") and len(name.encode()) <= 255
        assert name not in copies and name in footer_records
        diagnostic = footer_records[name]
        assert diagnostic["file_sha256"] == row["sha256"]
        assert type(diagnostic["footer_bytes"]) is int and 0 < diagnostic["footer_bytes"] <= 512 * 1024
        assert 0 <= diagnostic["max_kv_value_bytes"] <= diagnostic["kv_total_value_bytes"]
        assert diagnostic["kv_total_key_bytes"] + diagnostic["kv_total_value_bytes"] <= diagnostic["footer_bytes"]
        copies.add(name)
    assert seen_members == set(source_members) and len(copies) == GZIP.MAX_FIXTURES
    verified = 0
    for source in originals["archives"]:
        rows = [r for r in bind["files"] if r["archive"] == source["archive"]]
        if args.upstream_root:
            snapshot = GZIP.bounded_read(args.upstream_root / source["archive"], GZIP.MAX_ARCHIVE_BYTES)
            assert GZIP.digest(snapshot) == source["sha256"]
            GZIP.zip_inventory_preflight(snapshot)
            with zipfile.ZipFile(io.BytesIO(snapshot)) as archive:
                names = {n for n in archive.namelist() if n.startswith(source["table"] + "/")
                         and n.endswith(".parquet") and not Path(n).name.startswith("._")}
                assert names == {r["member"] for r in rows}
                for row in rows:
                    info = archive.getinfo(row["member"])
                    assert info.file_size == row["bytes"] <= GZIP.MAX_MEMBER_BYTES
                    assert 0 <= info.compress_size <= GZIP.MAX_ARCHIVE_BYTES
                    with archive.open(info) as member:
                        data = member.read(GZIP.MAX_MEMBER_BYTES + 1)
                    assert len(data) == row["bytes"] and GZIP.digest(data) == row["sha256"]
                    path = HERE / "testdata" / row["copy"]
                    if args.write:
                        path.write_bytes(data)
                    assert GZIP.bounded_read(path, GZIP.MAX_MEMBER_BYTES) == data
        for row in rows:
            data = GZIP.bounded_read(HERE / "testdata" / row["copy"], GZIP.MAX_MEMBER_BYTES)
            assert len(data) == row["bytes"] and GZIP.digest(data) == row["sha256"]
            assert data[:4] == data[-4:] == b"PAR1"
            assert int.from_bytes(data[-8:-4], "little") == footer_records[row["copy"]]["footer_bytes"]
            verified += 1
    assert verified == GZIP.MAX_FIXTURES
    local = set()
    for path in (HERE / "testdata").iterdir():
        assert len(local) < GZIP.MAX_FIXTURES and path.is_file()
        local.add(path.name)
    assert local == copies
    print(f"verified {verified} complete official v6 COW Parquet copies/{total} bytes; "
          + ("all seven exact ZIP inventories" if args.upstream_root else "local hashes only"))


if __name__ == "__main__":
    main()
