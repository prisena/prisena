#!/usr/bin/env python3
"""Copy reviewed reference-written tables into a portable local demo workspace.

No JVM, network, artifact rewriting, or writes to existing output trees.
Run from any directory; --output defaults to test-data/paimon-demo.
"""

import argparse
import hashlib
import json
import shutil
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
TABLES = (
    ("append_only", "id, name", 5),
    ("pk_mor", "id, name", 3),
    ("partitioned_buckets", "region, id, name", 12),
    ("pk_changelog", "id, name", 2),
    ("dynamic_pk", "id, payload", 8),
    ("showcase_pk_dv", "id, name", 3),
    ("pk_dv", "id, name", 3),
    ("schema_evo", "id, name, age", 3),
    ("orc_append", "id, name", 3),
    ("avro_append", "id, name", 4),
)


def inventory(directory):
    result = {}
    for path in sorted(directory.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"Unexpected symlink: {path}")
        if path.is_file() and path != directory / "checksums.json":
            result[path.relative_to(directory).as_posix()] = {
                "bytes": path.stat().st_size,
                "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
            }
    return result


def verify(directory):
    expected = json.loads((directory / "checksums.json").read_text())
    actual = inventory(directory)
    if actual != expected:
        raise ValueError("Demo files differ from checksums.json")
    print(f"Verified {len(actual)} files, {sum(f['bytes'] for f in actual.values())} bytes: {directory}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "test-data/paimon-demo")
    parser.add_argument("--verify", action="store_true", help="Verify an existing export only")
    args = parser.parse_args()
    output = args.output.absolute()
    if args.verify:
        verify(output)
        return

    # Validate sources before creating output; never replace existing data.
    for name, _, _ in TABLES:
        source = ROOT / "test-data/paimon" / name
        inventory(source)
        latest = int((source / "snapshot/LATEST").read_text())
        snapshot = json.loads((source / "snapshot" / f"snapshot-{latest}").read_text())
        if snapshot["id"] != latest:
            raise ValueError(f"Snapshot identity mismatch: {name}")
    output.mkdir(parents=True, exist_ok=False)
    queries = output / "queries"
    queries.mkdir()
    for name, columns, count in TABLES:
        source = ROOT / "test-data/paimon" / name
        destination = output / name
        shutil.copytree(source, destination)
        if inventory(source) != inventory(destination):
            raise ValueError(f"Copy verification failed: {name}")
        order = "region, id" if name == "partitioned_buckets" else "id"
        (queries / f"{name}.sql").write_text(
            f"-- Open {name}; expected {count} logical rows.\n"
            f"SELECT {columns} FROM data ORDER BY {order};\n", encoding="utf-8"
        )
    shutil.copyfile(Path(__file__).with_name("DEMO.zh-CN.md"), output / "README.md")
    shutil.copyfile(ROOT / "test-data/paimon/SHOWCASE.md", output / "PROVENANCE.md")
    (output / "checksums.json").write_text(
        json.dumps(inventory(output), indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    verify(output)
    print("Open this directory as a local Workspace Root in Prisena.")


if __name__ == "__main__":
    main()
