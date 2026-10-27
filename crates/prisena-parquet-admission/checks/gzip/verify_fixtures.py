#!/usr/bin/env python3
"""Verify/rebuild inventoried immutable v6 COW GZIP copies under finite byte caps."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import struct
import zipfile
import zlib

MAX_RECORD_BYTES = 64 * 1024
MAX_ARCHIVES = 7
MAX_FIXTURES = 23
MAX_ARCHIVE_BYTES = 16 * 1024 * 1024
MAX_INVENTORY = 4096
# Every central-directory item needs at least its 46-byte fixed header. This
# prior byte cap also bounds ZipFile's eager entry materialization, even if EOCD
# dishonestly declares fewer entries. This tool deliberately excludes Zip64.
MAX_DIRECTORY_BYTES = MAX_INVENTORY * 46
MAX_MEMBER_BYTES = 8 * 1024 * 1024
MAX_PAYLOAD_BYTES = 2 * 1024 * 1024
MAX_DECODED_BYTES = 2 * 1024 * 1024
MAX_TOTAL_COPIES_BYTES = 32 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def bounded_read(path, maximum):
    with path.open("rb") as source:
        import os
        assert os.fstat(source.fileno()).st_size <= maximum, f"file byte cap: {path}"
        result = source.read(maximum + 1)
        assert len(result) <= maximum, f"file grew beyond cap: {path}"
        return result


def integer(value, maximum):
    assert type(value) is int and 0 <= value <= maximum, "bounded integer"
    return value


def zip_inventory_preflight(snapshot):
    # Read only the fixed EOCD and its bounded comment tail before ZipFile runs.
    assert 22 <= len(snapshot) <= MAX_ARCHIVE_BYTES
    at = snapshot.rfind(b"PK\x05\x06", max(0, len(snapshot) - 22 - 65535))
    assert at >= 0 and at + 22 <= len(snapshot), "bounded EOCD missing"
    _, disk, start_disk, count_disk, count, size, offset, comment = struct.unpack_from("<4s4H2LH", snapshot, at)
    assert disk == start_disk == 0 and count_disk == count <= MAX_INVENTORY
    assert count != 65535 and size != 0xFFFFFFFF and offset != 0xFFFFFFFF, "Zip64 excluded"
    assert size <= MAX_DIRECTORY_BYTES and offset + size <= at
    assert at + 22 + comment == len(snapshot), "EOCD extent"


def decode(payload, record):
    expected = integer(record["decoded_bytes"], MAX_DECODED_BYTES)
    assert len(payload) <= MAX_PAYLOAD_BYTES
    codec = zlib.decompressobj(31)
    result = codec.decompress(payload, expected + 1)
    assert codec.eof and not codec.unused_data and not codec.unconsumed_tail
    assert len(result) == expected and digest(result) == record["decoded_sha256"]
    return result


def check_record(bind):
    assert bind["official_commit"] == "cc5365b59a4fc84051718fbb40abe2dd444ce0ba"
    assert len(bind["archives"]) == MAX_ARCHIVES and len(bind["files"]) == MAX_FIXTURES
    total = 0
    archives = {}
    tables = set()
    for original in bind["archives"]:
        path = Path(original["archive"])
        assert not path.is_absolute() and ".." not in path.parts
        assert len(str(path).encode()) <= 4096 and str(path) == original["archive"]
        assert original["archive"] not in archives, "duplicate archive identity"
        table = original["table"]
        assert table and len(table.encode()) <= 4096 and table not in tables, "duplicate table identity"
        archives[original["archive"]] = original
        tables.add(table)
        integer(original["hudi_parquet_members"], MAX_FIXTURES)
    counts = dict.fromkeys(archives, 0)
    copies = set()
    members = set()
    for record in bind["files"]:
        assert record["archive"] in archives, "unknown fixture archive"
        counts[record["archive"]] += 1
        size = integer(record["decoded_bytes"], MAX_DECODED_BYTES)
        start = integer(record["start"], MAX_MEMBER_BYTES)
        end = integer(record["end"], MAX_MEMBER_BYTES)
        assert 0 < end - start <= MAX_PAYLOAD_BYTES
        member = record["member"]
        assert len(member.encode()) <= 4096
        assert member.startswith(archives[record["archive"]]["table"] + "/") and member.endswith(".parquet")
        assert member not in members, "duplicate fixture member"
        members.add(member)
        name = record["compressed"]
        assert Path(name).name == name and name.endswith(".gz") and len(name.encode()) <= 255
        for copy in (name, name + ".decoded"):
            assert copy not in copies, "duplicate fixture copy"
            copies.add(copy)
        total += size + end - start
        assert total <= MAX_TOTAL_COPIES_BYTES, "aggregate fixture copy cap"
    assert all(counts[name] == original["hudi_parquet_members"] for name, original in archives.items()), "per-archive fixture coverage"
    assert sum(counts.values()) == MAX_FIXTURES and len(members) == MAX_FIXTURES
    assert len(copies) == 2 * MAX_FIXTURES, "exact fixture copy coverage"


def process(records, archive, here, write):
    paths = set()
    processed = 0
    for record in records:
        path = here / "testdata" / record["compressed"]
        paths.update((path.name, path.name + ".decoded"))
        original_payload = None
        if archive:
            info = archive.getinfo(record["member"])
            assert 0 <= info.file_size <= MAX_MEMBER_BYTES and info.compress_size <= MAX_ARCHIVE_BYTES
            assert 0 <= info.header_offset < MAX_ARCHIVE_BYTES
            start, end = record["start"], record["end"]
            assert end <= info.file_size
            with archive.open(info) as member:
                original = member.read(MAX_MEMBER_BYTES + 1)
            assert len(original) == info.file_size <= MAX_MEMBER_BYTES
            assert digest(original) == record["member_sha256"]
            original_payload = original[start:end]
            assert digest(original_payload) == record["compressed_sha256"]
        if write:
            decoded = decode(original_payload, record)
            path.write_bytes(original_payload)
            path.with_name(path.name + ".decoded").write_bytes(decoded)
        payload = bounded_read(path, MAX_PAYLOAD_BYTES)
        assert len(payload) == record["end"] - record["start"]
        assert digest(payload) == record["compressed_sha256"]
        assert original_payload is None or payload == original_payload
        decoded = bounded_read(path.with_name(path.name + ".decoded"), MAX_DECODED_BYTES)
        assert decoded == decode(payload, record)
        processed += 1
    return paths, processed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream-root", type=Path)
    parser.add_argument("--write", action="store_true", help="Rebuild copies from exact official ZIPs")
    args = parser.parse_args()
    assert not args.write or args.upstream_root, "--write requires exact upstream ZIP inputs"
    here = Path(__file__).resolve().parent
    bind = json.loads(bounded_read(here / "FIXTURE_PROVENANCE.json", MAX_RECORD_BYTES))
    check_record(bind)
    if args.write:
        (here / "testdata").mkdir(exist_ok=True)
    expected_paths = set()
    all_members = set()
    processed = 0
    for original in bind["archives"]:
        records = [r for r in bind["files"] if r["archive"] == original["archive"]]
        assert len(records) == original["hudi_parquet_members"]
        names = {r["member"] for r in records}
        assert len(names) == len(records) and not all_members.intersection(names)
        all_members.update(names)
        if args.upstream_root:
            # One checksum-verified finite snapshot supplies BOTH inventory and
            # member reads; no path reopening after the original hash check.
            snapshot = bounded_read(args.upstream_root / original["archive"], MAX_ARCHIVE_BYTES)
            assert digest(snapshot) == original["sha256"]
            zip_inventory_preflight(snapshot)
            with io.BytesIO(snapshot) as memory, zipfile.ZipFile(memory) as archive:
                assert len(archive.infolist()) <= MAX_INVENTORY
                observed = {n for n in archive.namelist() if n.startswith(original["table"] + "/")
                            and n.endswith(".parquet") and not Path(n).name.startswith("._")}
                assert observed == names
                paths, count = process(records, archive, here, args.write)
        else:
            paths, count = process(records, None, here, False)
        assert count == len(records) and len(paths) == 2 * count
        assert not expected_paths.intersection(paths)
        expected_paths.update(paths)
        processed += count
    assert processed == MAX_FIXTURES and len(all_members) == MAX_FIXTURES, "exact processed fixture coverage"
    assert len(expected_paths) == 2 * MAX_FIXTURES, "exact processed copy coverage"
    # Directory iteration is capped before collecting the local file-name set.
    local = set()
    for path in (here / "testdata").iterdir():
        assert len(local) < 2 * MAX_FIXTURES, "fixture inventory cap"
        assert path.is_file()
        local.add(path.name)
    assert len(local) == 2 * MAX_FIXTURES and expected_paths == local
    print("PASS:23 exact GZIP Page streams/46 copies; all7 inventoried official v6 COW ZIP inventories" if args.upstream_root
          else "PASS:23 local GZIP Page streams/46 checksum-bound copies (upstream verification not requested)")


if __name__ == "__main__":
    main()
