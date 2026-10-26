#!/usr/bin/env python3
"""Read-only integrity/coherence check for archived Paimon reference fixtures.

This is a developer fixture verifier, not a format decoder or product parser.
It does not read Avro records, decode Parquet, apply DVs, execute queries, or
establish current Java-writer/provider/plugin/native acceptance. Fresh official
writer and independent current-reference-reader validation remain required.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import sys


ARCHIVE_COMMIT = "ba586c9175ae472aae8860a2ce224dc9df6dca9b"
EXPECTED_FIXTURES = {
    "append_only": (15, 11593, "029135c7005fcfb69bb7aac591c3384ee4c15fef"),
    "pk_mor": (23, 23556, "aea9d03b28d53f67bd35310bfcb4687f9c24d44a"),
    "pk_dv": (44, 46242, "210aefeda026f41e4ebf279ee37b36f19977f1e2"),
    "schema_evo": (15, 11636, "c5942420b36a29bcf31321a2a9261a2771773506"),
}
EXPECTED_CASES = {
    ("append_only", 1), ("append_only", 2),
    ("pk_mor", 1), ("pk_mor", 2), ("pk_mor", 4),
    ("pk_dv", 5), ("pk_dv", 8),
    ("schema_evo", 1), ("schema_evo", 2),
}
SAFE_NAME = re.compile(r"[A-Za-z0-9_.-]+\Z")
HEX40 = re.compile(r"[a-f0-9]{40}\Z")
HEX64 = re.compile(r"[a-f0-9]{64}\Z")
MAX_METADATA_BYTES = 256 * 1024


class VerificationError(Exception):
    """Contextual fixture-integrity failure."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise VerificationError(message)


def integer(value: object, minimum: int = 0) -> bool:
    return type(value) is int and value >= minimum


def regular_file(path: Path) -> None:
    require(stat.S_ISREG(path.lstat().st_mode), f"not a regular file: {path}")


def unique_object(pairs: list[tuple[str, object]]) -> dict:
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate JSON key: {key}")
        result[key] = value
    return result


def read_json(path: Path) -> dict:
    regular_file(path)
    require(path.stat().st_size <= MAX_METADATA_BYTES, f"oversized fixture JSON: {path}")
    value = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_object)
    require(type(value) is dict, f"expected JSON object: {path}")
    return value


def relative_parts(value: object) -> tuple[str, ...]:
    require(type(value) is str and bool(value), "empty or non-string inventory path")
    parts = PurePosixPath(value).parts
    require(
        not value.startswith("/") and "\\" not in value
        and "/".join(parts) == value
        and all(part not in {".", ".."} and SAFE_NAME.fullmatch(part) for part in parts),
        f"unsafe or noncanonical inventory path: {value!r}",
    )
    return parts


def git_hash(kind: str, data: bytes) -> str:
    prefix = f"{kind} {len(data)}\0".encode("ascii")
    return hashlib.sha1(prefix + data, usedforsecurity=False).hexdigest()


def git_tree(entries: dict[tuple[str, ...], str]) -> str:
    """Rebuild Git's directory object from independently hashed regular files."""
    immediate = {}
    directories: dict[str, dict[tuple[str, ...], str]] = {}
    for parts, blob in entries.items():
        if len(parts) == 1:
            require(parts[0] not in immediate, "duplicate Git tree member")
            immediate[parts[0]] = ("100644", blob)
        else:
            directories.setdefault(parts[0], {})[parts[1:]] = blob
    for name, children in directories.items():
        require(name not in immediate, "file/directory inventory collision")
        immediate[name] = ("40000", git_tree(children))
    names = sorted(immediate, key=lambda name: (name + ("/" if name in directories else "")).encode())
    encoded = b"".join(
        f"{immediate[name][0]} {name}\0".encode("utf-8") + bytes.fromhex(immediate[name][1])
        for name in names
    )
    return git_hash("tree", encoded)


def inventory_check(root: Path, inventory: dict) -> dict[str, dict]:
    require(inventory.get("schemaVersion") == "prisena-paimon-reference-inventory-v1", "inventory version differs")
    require(inventory.get("archiveCommit") == ARCHIVE_COMMIT, "inventory archive commit differs")
    require((inventory.get("fileCount"), inventory.get("bytes")) == (97, 93027), "inventory totals differ")
    require(type(inventory.get("files")) is list, "missing file inventory")
    expected = {}
    fixture_trees: dict[str, dict[tuple[str, ...], str]] = {name: {} for name in EXPECTED_FIXTURES}
    for record in inventory["files"]:
        require(type(record) is dict, "invalid inventory record")
        parts = relative_parts(record.get("path"))
        path = record["path"]
        require(len(parts) > 1 and parts[0] in EXPECTED_FIXTURES, f"unknown fixture: {path}")
        require(path not in expected, f"duplicate inventory path: {path}")
        require(record.get("archivePath") == "test-data/paimon/" + path, f"archive path differs: {path}")
        require(record.get("gitMode") == "100644", f"non-regular archived mode: {path}")
        require(integer(record.get("bytes")), f"invalid byte count: {path}")
        require(type(record.get("sha256")) is str and HEX64.fullmatch(record["sha256"]), f"invalid SHA-256: {path}")
        require(type(record.get("gitBlob")) is str and HEX40.fullmatch(record["gitBlob"]), f"invalid Git blob: {path}")
        expected[path] = record

    require(list(expected) == sorted(expected), "inventory paths are not sorted")
    expected_directories = {""}
    for path in expected:
        parts = relative_parts(path)
        expected_directories.update("/".join(parts[:count]) for count in range(1, len(parts)))
    observed = set()
    pending = [root]
    while pending:
        directory = pending.pop()
        require(stat.S_ISDIR(directory.lstat().st_mode), f"not a regular directory: {directory}")
        with os.scandir(directory) as scan:
            for entry in scan:
                relative = Path(entry.path).relative_to(root).as_posix()
                require(not entry.is_symlink(), f"symlink is forbidden: {relative}")
                if entry.is_dir(follow_symlinks=False):
                    require(relative in expected_directories, f"unknown fixture directory: {relative}")
                    pending.append(Path(entry.path))
                    continue
                require(entry.is_file(follow_symlinks=False), f"non-regular fixture entry: {relative}")
                if relative in {"inventory.json", "PROVENANCE.json"}:
                    continue
                require(relative in expected, f"unknown fixture file: {relative}")
                record = expected[relative]
                require(entry.stat(follow_symlinks=False).st_size == record["bytes"], f"byte count differs: {relative}")
                data = Path(entry.path).read_bytes()
                require(hashlib.sha256(data).hexdigest() == record["sha256"], f"SHA-256 differs: {relative}")
                blob = git_hash("blob", data)
                require(blob == record["gitBlob"], f"Git blob differs: {relative}")
                parts = relative_parts(relative)
                fixture_trees[parts[0]][parts[1:]] = blob
                observed.add(relative)
    require(observed == set(expected), f"missing fixture files: {sorted(set(expected) - observed)}")
    require(len(expected) == 97 and sum(item["bytes"] for item in expected.values()) == 93027, "actual inventory totals differ")
    declarations = inventory.get("fixtures")
    require(type(declarations) is list and len(declarations) == len(EXPECTED_FIXTURES), "fixture summaries differ")
    declared_names = set()
    for fixture in declarations:
        name = fixture["id"]
        require(name in EXPECTED_FIXTURES and name not in declared_names, f"unknown/duplicate fixture summary: {name}")
        declared_names.add(name)
        count, size, tree = EXPECTED_FIXTURES[name]
        group = [item for path, item in expected.items() if path.startswith(name + "/")]
        require((len(group), sum(item["bytes"] for item in group)) == (count, size), f"fixture totals differ: {name}")
        require((fixture.get("fileCount"), fixture.get("bytes"), fixture.get("gitTree")) == (count, size, tree), f"fixture summary differs: {name}")
        require(fixture.get("archivePath") == "test-data/paimon/" + name, f"fixture source differs: {name}")
        require(git_tree(fixture_trees[name]) == tree, f"complete archived Git tree differs: {name}")
    return expected


def metadata_check(root: Path, inventory: dict[str, dict]) -> dict[str, dict]:
    result = {}
    for name in EXPECTED_FIXTURES:
        schemas = {}
        snapshots = {}
        for path in inventory:
            if path.startswith(name + "/schema/schema-"):
                value = read_json(root / path)
                identifier = int(path.rsplit("-", 1)[1])
                require(value.get("id") == identifier and value.get("version") == 3, f"schema identity differs: {path}")
                fields = value.get("fields")
                require(type(fields) is list and bool(fields), f"invalid schema fields: {path}")
                ids = [field["id"] for field in fields]
                names = [field["name"] for field in fields]
                require(all(integer(field_id) for field_id in ids) and len(set(ids)) == len(ids), f"duplicate/invalid schema field IDs: {path}")
                require(all(type(field_name) is str for field_name in names) and len(set(names)) == len(names), f"duplicate/invalid schema names: {path}")
                require(value.get("highestFieldId") >= max(ids), f"invalid highest field ID: {path}")
                require(set(value.get("primaryKeys", [])) <= set(names), f"unknown primary key: {path}")
                schemas[identifier] = value
            if path.startswith(name + "/snapshot/snapshot-"):
                value = read_json(root / path)
                identifier = int(path.rsplit("-", 1)[1])
                require(value.get("id") == identifier and value.get("version") == 3, f"Snapshot identity differs: {path}")
                snapshots[identifier] = value
        require(bool(schemas) and bool(snapshots), f"missing schema/Snapshot: {name}")
        for identifier, snapshot in snapshots.items():
            require(snapshot.get("schemaId") in schemas, f"missing Snapshot schema: {name}/{identifier}")
            for key in ("baseManifestList", "deltaManifestList", "changelogManifestList", "indexManifest"):
                reference = snapshot.get(key)
                if reference is None:
                    require(key in {"changelogManifestList", "indexManifest"}, f"missing {key}: {name}/{identifier}")
                    continue
                require(type(reference) is str and SAFE_NAME.fullmatch(reference) and reference not in {".", ".."}, f"unsafe {key}: {name}/{identifier}")
                member = f"{name}/manifest/{reference}"
                require(member in inventory, f"missing referenced {key}: {member}")
                size = snapshot.get(key + "Size")
                if size is not None:
                    require(integer(size) and size == inventory[member]["bytes"], f"declared {key} size differs: {name}/{identifier}")
        hints = {}
        for hint in ("EARLIEST", "LATEST"):
            value = (root / name / "snapshot" / hint).read_text(encoding="ascii")
            require(re.fullmatch(r"[1-9][0-9]*", value) is not None, f"invalid {hint} hint: {name}")
            hints[hint] = int(value)
        require(hints == {"EARLIEST": min(snapshots), "LATEST": max(snapshots)}, f"Snapshot hint differs: {name}")
        result[name] = {"schemas": schemas, "snapshots": snapshots, "head": hints["LATEST"]}
    return result


def oracle_check(oracles: dict, metadata: dict, inventory: dict) -> int:
    require(oracles.get("schemaVersion") == "prisena-paimon-reference-oracles-v1", "oracle version differs")
    require(oracles.get("archiveCommit") == ARCHIVE_COMMIT, "oracle archive commit differs")
    require(oracles.get("claims") == {"currentProviderExecuted": False, "currentJava21OracleRun": False, "currentNativeAcceptance": False}, "oracle scope claims differ")
    require(type(oracles.get("cases")) is list, "missing oracle cases")
    cases = {}
    for case in oracles["cases"]:
        name, identifier = case["fixture"], case["snapshotId"]
        require(name in metadata and integer(identifier, 1), "invalid oracle fixture/Snapshot")
        key = (name, identifier)
        require(key in EXPECTED_CASES and key not in cases, f"unexpected/duplicate oracle: {key}")
        require(case.get("id") == f"{name}-snapshot-{identifier}", f"oracle identity differs: {key}")
        require(type(case.get("isHead")) is bool and case["isHead"] == (metadata[name]["head"] == identifier), f"oracle head selection differs: {key}")
        snapshot = metadata[name]["snapshots"][identifier]
        require(case.get("schemaId") == snapshot["schemaId"], f"oracle exact schema differs: {key}")
        schema = metadata[name]["schemas"][snapshot["schemaId"]]
        expected_schema = []
        for field in schema["fields"]:
            logical_type = {"INT": "int32", "INT NOT NULL": "int32", "STRING": "string"}.get(field["type"])
            require(logical_type is not None, f"unsupported reference logical type: {field['type']}")
            expected_schema.append({"fieldId": field["id"], "name": field["name"], "logicalType": logical_type, "nullable": not field["type"].endswith(" NOT NULL")})
        require(case.get("expectedLogicalSchema") == expected_schema, f"oracle logical schema differs: {key}")
        columns = ", ".join(field["name"] for field in expected_schema)
        require(case.get("query") == f"SELECT {columns} FROM data ORDER BY id", f"oracle projection/order differs: {key}")
        rows = case.get("expectedRows")
        require(type(rows) is list and bool(rows), f"missing literal expected rows: {key}")
        for row in rows:
            require(type(row) is list and len(row) == len(expected_schema), f"oracle row width differs: {key}")
            for value, field in zip(row, expected_schema):
                valid = value is None and field["nullable"]
                valid = valid or (field["logicalType"] == "int32" and type(value) is int and -(2**31) <= value < 2**31)
                valid = valid or (field["logicalType"] == "string" and type(value) is str)
                require(valid, f"oracle row value type/nullability differs: {key}/{field['name']}")
        row_ids = [row[0] for row in rows]
        require(all(type(value) is int for value in row_ids) and row_ids == sorted(set(row_ids)), f"oracle ordering/unique logical IDs differ: {key}")
        evidence = case.get("oracleEvidence", {})
        require(type(evidence) is dict, f"invalid archived oracle evidence: {key}")
        require(evidence.get("archivePath") in {"docs/research/paimon-snapshot-correctness-verification.md", "docs/research/paimon-deep-inspection-fixture-matrix.md"} and bool(evidence.get("basis")), f"missing archived oracle basis: {key}")
        dv = case.get("recordedDeletionVectorEvidence")
        if name == "pk_dv":
            require(type(dv) is dict and dv.get("indexManifest") == snapshot.get("indexManifest"), f"recorded DV Snapshot binding differs: {key}")
            parts = relative_parts(dv.get("payloadPath"))
            require(parts[0] == "index", f"recorded DV payload family differs: {key}")
            payload = inventory.get(name + "/" + dv["payloadPath"])
            require(payload is not None and payload["bytes"] == dv.get("payloadBytes"), f"recorded DV payload extent differs: {key}")
            ranges = dv.get("ranges")
            require(type(ranges) is list and (bool(ranges) == (identifier == 5)), f"recorded DV active/empty distinction differs: {key}")
            require(dv.get("state") == ("nonEmpty" if identifier == 5 else "empty"), f"recorded DV state differs: {key}")
            for extent in ranges:
                offset, length, cardinality = (extent.get(field) for field in ("offset", "length", "cardinality"))
                require(integer(offset) and integer(length, 1) and integer(cardinality, 1) and offset + length <= payload["bytes"], f"invalid recorded DV extent: {key}")
            if ranges:
                require(ranges == [{"offset": 1, "length": 22, "cardinality": 1}], "non-empty DV historical extent differs")
                require(name + "/" + dv.get("dataPath", "") in inventory, "missing recorded DV data member")
        else:
            require(dv is None, f"unexpected DV evidence: {key}")
        cases[key] = case
    require(set(cases) == EXPECTED_CASES, "missing required Snapshot oracle cases")
    require(cases[("pk_dv", 5)]["expectedRows"] != cases[("pk_dv", 8)]["expectedRows"], "non-empty DV and empty-successor oracles collapsed")
    return len(cases)


def verify(probe: Path) -> tuple[int, int, int]:
    root = probe / "fixtures"
    require(stat.S_ISDIR(root.lstat().st_mode), "fixture root must be a regular directory")
    inventory = read_json(root / "inventory.json")
    provenance = read_json(root / "PROVENANCE.json")
    require(provenance.get("schemaVersion") == "prisena-paimon-reference-provenance-v1", "provenance version differs")
    require(provenance.get("archiveCommit") == ARCHIVE_COMMIT, "provenance archive commit differs")
    require(provenance.get("originalWriter", {}).get("paimonJavaVersion") == "1.3.1" and provenance.get("originalWriter", {}).get("sparkVersion") == "3.5.3", "historical writer provenance differs")
    require(provenance.get("claims") == {"unchangedArchivedReferenceFixtures": True, "currentJavaWriterAcceptance": False, "currentPaimonJava21Acceptance": False, "currentDecoderProviderAcceptance": False, "currentNativeAcceptance": False, "freshWriterAndIndependentOracleValidationRequired": True}, "provenance acceptance boundaries differ")
    files = inventory_check(root, inventory)
    metadata = metadata_check(root, files)
    count = oracle_check(read_json(probe / "fixture_oracles.json"), metadata, files)
    return len(files), sum(item["bytes"] for item in files.values()), count


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).absolute().parent, help="probe directory containing fixtures/ and fixture_oracles.json")
    args = parser.parse_args()
    try:
        files, size, cases = verify(args.root)
    except (VerificationError, OSError, UnicodeError, ValueError, KeyError, TypeError) as error:
        print(f"Paimon archived fixture check failed: {error}", file=sys.stderr)
        return 1
    print(f"Paimon archived fixture integrity: {files} files, {size} bytes, 4 exact Git trees; {cases} literal Snapshot oracles coherent.")
    print("No decoder/provider/Java 2.1/native acceptance; fresh writer and independent current oracle remain required.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
