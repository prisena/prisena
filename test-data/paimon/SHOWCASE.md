# Paimon UI showcase dataset

This directory is the native, read-only Workspace Root for inspecting every
currently implemented Paimon presentation path.  The showcase is a small suite
instead of one artificial table: ordinary data format, partitioning, dynamic
bucket indexes, deletion vectors, changelog production, and schema evolution
are independent or mutually exclusive Paimon table configurations.

Open `test-data/paimon` as a local Workspace Root, then open the table named in
the first column.  Browser Mock remains illustrative; these tables are the
native inputs built from Java-reference-written artifacts. The one derived
table is identified explicitly below.

## Recommended inspection order

| Table | Open these routes | Evidence exercised | Query smoke |
| --- | --- | --- | --- |
| `pk_mor` | Overview → Bound Revision → Metadata lineage → Manifest occurrences; Current state → Data file membership | primary-key merge-on-read; ADD/DELETE occurrences; active and inactive Data File Identities; Parquet child structure and Preview | `SELECT id, name FROM data ORDER BY id` → 3 rows |
| `partitioned_buckets` | Bound Revision → Current state → Physical layout → Partition Identity → Bucket Coordinate → Reveal data file | typed `east`/`west` partitions; fixed buckets 0/1; independent partition and bucket populations; seven active Parquet identities | `SELECT region, id, name FROM data ORDER BY region, id` → 12 rows |
| `pk_changelog` | Bound Revision → Current state → Changelog artifacts | ordinary versus changelog Manifest Lists; Avro changelog children; `+I`, `+U`, and `-D` reference-writer audit semantics | `SELECT id, name FROM data ORDER BY id` → 2 rows |
| `dynamic_pk` | Bound Revision → Current state → Physical layout and Table indexes | dynamic buckets 0–3; four HASH Index Entry Occurrences; index presence without claiming index use | `SELECT id, payload FROM data ORDER BY id` → 8 rows |
| `showcase_pk_dv` | Bound Revision → Current state → Table indexes → Deletion Vector → Reveal the declared data file | Snapshot 5; one non-empty DV declaration; exact data-identity association, offset `1`, length `22`, cardinality `1` | `SELECT id, name FROM data ORDER BY id` → `(1,a1)`, `(2,b2)`, `(3,c1)` |
| `schema_evo` | Metadata lineage → Snapshot metadata and Bound schema; Data file membership | Snapshot-to-Schema binding; additive `age` field; old files written with Schema 0 and the head written with Schema 1 | `SELECT id, name, age FROM data ORDER BY id` → 3 rows |
| `orc_append` | Data file membership → active ORC identity → Stripes → Stripe → Column → Stream | format-native ORC hierarchy, whole-file Preview, Stream Introspect, Physical entries, Stored payload, and independent target Open | `SELECT id, name FROM data ORDER BY id` → 3 rows |
| `avro_append` | Data file membership → active Avro identity → Header / Writer Schema / Data Blocks | format-native Avro OCF hierarchy, whole-file Preview, Block Introspect, Stored payload, and independent target Open | `SELECT id, name FROM data ORDER BY id` → 4 rows |

`append_only` remains the smallest baseline table.  `pk_dv` intentionally keeps
Snapshot 8 as its head and therefore demonstrates a real **empty** DV state;
use `showcase_pk_dv` for the non-empty DV detail route.

## Containment terminals

The three `adversarial_*` tables are failure fixtures, not ordinary showcase
tables.  They exercise rejected Manifest-list, Manifest-name, and data-file
paths.  They must retain safe terminal evidence and disable Query without
reading outside the selected table directory.

## Provenance and regeneration

The clean tables were written by Java Paimon 1.3.1 through Spark 3.5.3 and are
verified by the fixture matrix documented in
`docs/research/paimon-deep-inspection-fixture-matrix.md`.

The same pinned Java Paimon 1.3.1 / Spark 3.5.3 reader independently verifies
the derived Snapshot-5 logical rows as `(1,a1)`, `(2,b2)`, `(3,c1)`; the Rust
provider and the complete Workbench Query seam are required to match that
oracle.

`showcase_pk_dv` is the only derived clean table.  It is rebuilt by:

```bash
python3 tools/paimon-fixtures/build-showcase-fixtures.py
```

The script copies the reviewed `pk_dv` tree, removes only Snapshot JSON files
6–8, and selects Snapshot 5.  It rewrites no Manifest, Index Manifest, data
file, or index payload.  Regenerate the directory; never hand-edit its binary
artifacts.

The currently reviewed derived tree contains 41 files and 44,235 bytes. Its
sorted path-and-file SHA-256 digest is
`c3f0552148b6c2c25b261f40a1fcd44e5f193c54728ece5a092eda45a763b8fb`.

Reader Support is build-level capability evidence and therefore needs no table
fixture.  Physical record counts are never logical table-row counts, and index
presence is never evidence that a Query used an index.
