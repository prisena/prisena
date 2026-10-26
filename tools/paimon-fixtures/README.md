# Current Paimon reference fixtures

[`test-data/paimon-standard-v1`](../../test-data/paimon-standard-v1) contains
three complete tables from the official Java Paimon 2.1.0 writer: `append`,
`pk_mor` and `pk_dv`. These are new current-writer fixtures, independent of the
archived V1 application and its older Java 1.3.1 corpus. No old adapter,
frontend or dependency selection is restored.

The corpus freezes 77 original table files, totaling 88,880 bytes:

| Table | Files | Bytes | Retained Snapshots |
| --- | ---: | ---: | --- |
| `append` | 12 | 11,876 | 1–2 |
| `pk_mor` | 22 | 25,951 | 1–4 |
| `pk_dv` | 43 | 51,053 | 1–8 |

All Schema, Snapshot, LATEST hint, Manifest, Index and data bytes are unchanged.
The [inventory](../../test-data/paimon-standard-v1/inventory.json) records each
file's length, SHA-256 and Git blob, plus complete table tree identities.
The [provenance](../../test-data/paimon-standard-v1/PROVENANCE.json) binds the
immutable official source reference, nine runtime jars, generator source/class
identities, executed commands and ten independent literal row observations.
Machine paths in that record identify the observed run; they are not runtime
configuration or permission grants.

The actual producer is
[`spikes/paimon-reintroduction/java-writer/run-oracle.py`](../../spikes/paimon-reintroduction/java-writer/run-oracle.py).
Its [guide](../../spikes/paimon-reintroduction/java-writer/README.md) describes
the exact JDK/Maven defaults and overrides. Run from the repository root:

```sh
python3 -B spikes/paimon-reintroduction/java-writer/run-oracle.py --offline
```

Each invocation creates a fresh `/tmp` output. An explicit `--output` must name
a new directory. The generator never silently replaces this tracked corpus.
Require a `passed` report, the `SUCCESS` marker and all ten literal comparisons;
inspect actual Snapshot IDs, schema declarations, artifact families and codecs
before choosing replacement files. Then explicitly replace the three table
directories and update provenance, inventory and affected Rust assertions in one
reviewed fixture change. Do not hand-edit any table bytes or LATEST hint.

Regeneration preserves the intended semantics but creates new UUIDs, commit
times, names and byte hashes. A repeated logical oracle pass is separate from
byte identity. Append retains its duplicate; MOR exercises update, delete and
reinsert; DV observations require actual positive deletion cardinality after
batches 2–4. The recorded reference reader uses Java's read API. SQL strings in
the provenance name future reader queries and were not executed by the producer.

All 44 Manifest-family OCF headers retain default Zstandard. The existing
Complete metadata profile's null/strict-Deflate contract does not admit those
bytes. Current Rust provider, source/working ownership and native
Open/Preview/Query remain separate acceptance gates.

A read-only inventory check, requiring only Python's standard library:

```sh
python3 -B - <<'PY'
from pathlib import Path
import hashlib, json

root = Path("test-data/paimon-standard-v1")
assert root.is_dir() and not root.is_symlink()
inventory = json.loads((root / "inventory.json").read_text())
expected = {item["path"]: item for item in inventory["files"]}
actual = set()
for name in ("append", "pk_mor", "pk_dv"):
    assert (root / name).is_dir() and not (root / name).is_symlink()
    for path in (root / name).rglob("*"):
        assert not path.is_symlink(), path
        if path.is_dir():
            continue
        assert path.is_file(), path
        relative = path.relative_to(root).as_posix()
        assert relative in expected, relative
        data = path.read_bytes()
        item = expected[relative]
        assert len(data) == item["bytes"], relative
        assert hashlib.sha256(data).hexdigest() == item["sha256"], relative
        blob = hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest()
        assert blob == item["gitBlob"], relative
        actual.add(relative)
assert actual == set(expected)
assert len(actual) == inventory["fileCount"] == 77
assert sum(item["bytes"] for item in expected.values()) == inventory["bytes"] == 88880
print("77 current Java table files / 88,880 bytes match the frozen inventory")
PY
```

This checks integrity only. It does not decode OCF/Parquet, apply deletion
vectors, execute a query or establish native acceptance.
