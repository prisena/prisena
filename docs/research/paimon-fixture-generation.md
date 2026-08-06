# Reproducible local Paimon fixture generation

Status: research note, non-normative, 2026-08-06. No generator, dependency, or
fixture has been added as a result of this note; it charts the route for
wayfinder ticket [#47](https://github.com/prisena/prisena/issues/47) under the
Paimon target map ([#44](https://github.com/prisena/prisena/issues/44)).

Source policy: primary sources only — Apache Paimon documentation, the
`apache/paimon` and `apache/paimon-rust` source trees, PyPI, Maven Central,
and Docker Hub publisher listings.

## Decision summary

Recommend a **two-layer arrangement**, matching both this repo's existing
convention (tracked generator `src-tauri/examples/generate_demo_parquet.rs`
plus tracked output `test-data/prisena-demo.parquet`) and the practice of
`apache/paimon-rust`, which faces the identical problem (a read-only Rust
implementation that must test against Java-written tables):

1. **Generator (tracked, Docker + Spark local mode).** A pinned
   `apache/spark:3.5.x` image with the `paimon-spark-3.5-<version>.jar`
   downloaded from Maven Central at image build, running a short provisioning
   script under `spark-submit --master local[*]` that writes a filesystem
   warehouse to a bind-mounted directory. No cluster, no Java on the host, no
   Flink. One `docker compose run` regenerates everything.
2. **Committed fixtures (tracked, small).** Commit the generated warehouse
   directories under `test-data/paimon/` (they are kilobytes at fixture row
   counts). Rust tests then need neither Docker nor a JVM; Docker is needed
   only to regenerate. Each fixture carries a provenance note — Paimon
   version, image tag, generator command — and is regenerated, never
   hand-edited, following the provenance-header convention
   `apache/paimon-rust` uses for its own Java-written binary fixtures.

Spark local mode is the only surveyed option that covers the full required
matrix — multi-snapshot updates and deletes on a primary-key table, deletion
vectors, and ORC — with a few dozen lines of declarative SQL and zero custom
Java code.

## Fixture requirements recap

From ticket #47:

- an append-only parquet-backed table;
- a primary-key parquet-backed table with updates and deletes across several
  snapshots, so merge-on-read and `_VALUE_KIND` semantics are exercisable
  (primary-key data files carry `_KEY_*`, `_SEQUENCE_NUMBER`, and
  `_VALUE_KIND` system columns per the
  [data-file specification](https://paimon.apache.org/docs/master/concepts/spec/datafile/));
- ideally a table with deletion vectors;
- one ORC-backed table for capability-gating tests.

The `paimon` Rust crate is read-only, so generation must come from the Java
ecosystem, the newer pure-Python writer, or pre-built artifacts.

## Options compared

### 1. Spark local mode with the paimon-spark jar — recommended

Paimon supports Spark 3.2–3.5 and 4.0–4.1; the
[Spark quick start](https://paimon.apache.org/docs/master/spark/quick-start/)
runs `spark-sql` with a single `paimon-spark-3.5_*.jar`, a
`SparkCatalog` bound to a `file:` warehouse, and the Paimon session
extensions. `--master local[*]` needs no cluster.
[Spark SQL writes](https://paimon.apache.org/docs/master/spark/sql-write/)
support `INSERT INTO`, `INSERT OVERWRITE`, `UPDATE`, `DELETE FROM`, and
`MERGE INTO`; each batch SQL statement commits one snapshot, so "updates and
deletes across several snapshots" is literally a sequence of statements.
Table options are plain `TBLPROPERTIES`:
`'primary-key'`, `'bucket'`, `'deletion-vectors.enabled' = 'true'`
([deletion vectors](https://paimon.apache.org/docs/0.8/primary-key-table/deletion-vectors/),
a primary-key merge-on-write mode since Paimon 0.8, also described under
[table modes](https://paimon.apache.org/docs/master/primary-key-table/table-mode/)),
and `'file.format' = 'orc'`.

- Reproducibility: high when the Spark image tag and Paimon jar version are
  pinned. Output is structurally deterministic but not byte-identical across
  runs (data-file names embed UUIDs, snapshots embed commit timestamps), so
  fixture refresh is a regenerate-and-recommit operation, not a byte diff.
- macOS dependency weight: zero host dependencies beyond Docker; without
  Docker it needs a JVM plus a ~400 MB Spark distribution.
- Control: full — snapshots, updates, deletes, deletion vectors, ORC,
  partitions, schema evolution, tags/branches (via Paimon SQL procedures).
- CI-friendliness: good; `apache/paimon-rust` runs exactly this shape in its
  integration-test provisioning (below). With committed fixtures, CI never
  runs it at all.

### 2. Flink standalone cluster — rejected

The [Flink quick start](https://paimon.apache.org/docs/master/flink/quick-start/)
needs the Flink distribution, the `paimon-flink` bundled jar, a pre-bundled
Hadoop jar, `start-cluster.sh` with task-slot configuration, and the SQL
client. Every fixture in the matrix is a batch write; Flink's advantage
(streaming, changelog producers) is not needed, and the setup is strictly
heavier than Spark local mode. Rejected for fixture generation.

### 3. Standalone paimon-java program — viable, not first choice

The [Java API](https://paimon.apache.org/docs/master/program-api/java-api/)
(`paimon-bundle` artifact) supports catalog creation via `CatalogFactory`,
schema definition via `Schema.newBuilder()`, and cluster-free batch writes via
`BatchWriteBuilder` → `BatchTableWrite` → `BatchTableCommit`. Row kinds are
explicit (`GenericRow` with a `RowKind`), which is the most precise way to
force `_VALUE_KIND` values. This is also how `apache/paimon` itself tests:
its repository commits **no** sample table directories; tables are generated
at runtime by test utilities (`TableTestBase` and friends, ~99 files).

Cost: it introduces a Maven/JVM toolchain (plus Hadoop classpath
dependencies) into a Rust + TypeScript repository, and higher-level behaviors
that SQL gives for free — deletion vectors via lookup compaction, ORC
switching, partitioned writes — become imperative code to maintain. Keep in
reserve for fixtures Spark SQL cannot express (for example, exotic row-kind
sequences); `apache/paimon-rust` used a Java test-utility generator only for
its specialized vector-index fixture.

### 4. pypaimon (pure-Python writer) — promising, not authoritative

[pypaimon](https://pypi.org/project/pypaimon/) (1.4.2, 2026-06-23) is now a
complete Python implementation living in
[`apache/paimon/paimon-python`](https://github.com/apache/paimon/tree/master/paimon-python)
(the separate `apache/paimon-python` repo is abandoned). It needs no JDK,
supports filesystem and REST catalogs, and its writer is real: a
`KeyValueDataWriter` adds the `_KEY_{pk}`, `_SEQUENCE_NUMBER`, and
`_VALUE_KIND` system columns for primary-key tables, and the data writer
emits parquet, ORC, and Avro (plus blob/lance/vortex). Deletion-vector
machinery exists, but the delete path observed is row-id based
(`TableDeleteByRowId`); whether primary-key merge-on-write deletion vectors
(lookup-compaction-produced) are generated by the Python writer is
unverified.

The deeper objection is provenance: Prisena's Paimon adapter exists to read
tables written by the dominant Java ecosystem. Fixtures should therefore come
from the reference (Java/Spark) writer, not from the youngest independent
reimplementation — otherwise a shared misreading between two non-Java
implementations could pass silently. pypaimon is attractive later as a
cross-check writer or for quick local experiments (`pip install pypaimon`).

### 5. Pre-built sample tables — none suitable upstream

- `apache/paimon` ships no committed sample tables (verified: zero committed
  `snapshot-*` files; tests generate tables at runtime).
- [`apache/paimon-rust`](https://github.com/apache/paimon-rust) commits small
  binary fixtures (`crates/paimon/testdata/pkvector/…`, a complete table
  directory with parquet data files, manifests, schemas, and two snapshots,
  plus Java-generated `*.tar.gz` tables under
  `crates/integrations/datafusion/testdata/`). They are ASF-licensed and
  could be copied, but they exercise vector-index features, not this
  ticket's matrix. What is worth copying is the **convention**: see
  [`pk_vector_java_fixture_test.rs`](https://github.com/apache/paimon-rust/blob/main/crates/paimon/tests/pk_vector_java_fixture_test.rs),
  whose header records source module, commit, generator class, exact
  regeneration command, configuration, expected content, and a fixture tree
  checksum, with an explicit "regenerate rather than hand-edit" rule.

### 6. Docker images — no official Paimon image; build-your-own is the norm

There is no official Apache Paimon image on Docker Hub (the
[ASF publisher page](https://hub.docker.com/u/apache) lists Spark, Flink,
Doris, Hive, and others, but no Paimon). The established pattern — used by
`apache/paimon-rust` and community playgrounds alike — is to extend an
official Spark or Flink image with the Paimon jar from
[Maven Central](https://repo.maven.apache.org/maven2/org/apache/paimon/paimon-spark-3.5/).

## Precedent: how apache/paimon-rust provisions test tables

`apache/paimon-rust` answers this exact question in
[`dev/docker-compose.yaml`](https://github.com/apache/paimon-rust/blob/main/dev/docker-compose.yaml),
[`dev/spark/Dockerfile`](https://github.com/apache/paimon-rust/blob/main/dev/spark/Dockerfile),
and [`dev/spark/provision.py`](https://github.com/apache/paimon-rust/blob/main/dev/spark/provision.py):
`FROM apache/spark:3.5.3`, `curl` of `paimon-spark-3.5-${PAIMON_VERSION}.jar`
(pinned, 1.3.1) from Maven Central, and a PySpark provisioning script run with
`--master local[*]` that writes `file:/tmp/paimon-warehouse` through a bind
mount. The script self-clears the warehouse so re-runs are deterministic, and
it already provisions the shapes this ticket needs: an append table, a
primary-key table, primary-key tables with `'deletion-vectors.enabled'`,
partitioned variants, multi-snapshot time-travel tables, and tables whose
`file.format` is altered across commits between parquet, ORC, and Avro.

## Recommended fixture matrix

All tables in one filesystem-catalog warehouse committed under
`test-data/paimon/`; generator tracked in-repo (location to be decided at
implementation time, e.g. `tools/paimon-fixtures/`). Row counts stay small
(≤ a few dozen) so the whole warehouse remains a few hundred kilobytes.

| Fixture table | Definition | Commits (→ snapshots) | Exercises |
| --- | --- | --- | --- |
| `append_only` | no primary key, parquet | 2 × `INSERT INTO` | append scan, snapshot/manifest/data-file chain, multi-snapshot listing |
| `pk_mor` | `'primary-key'='id'`, `'bucket'='2'`, parquet | `INSERT`; overlapping `INSERT`; `UPDATE … WHERE`; `DELETE FROM … WHERE` (4 snapshots) | merge-on-read across levels, `_KEY_*`/`_SEQUENCE_NUMBER`/`_VALUE_KIND` incl. DELETE rows, bucket layout |
| `pk_dv` | as `pk_mor` plus `'deletion-vectors.enabled'='true'` | overlapping `INSERT`s plus `DELETE FROM` (3+ snapshots) | deletion-vector index files, index manifest, MOW read path |
| `orc_append` | no primary key, `'file.format'='orc'` | 1–2 × `INSERT INTO` | capability gating for non-parquet leaf format |
| (optional later) `partitioned_append` | `PARTITIONED BY (dt)` | 2 × `INSERT` | partition-path layout |

Provenance rules for the committed output, adopted from `paimon-rust`:

- a `README` (or generator-script header) records the Paimon version, Spark
  image tag, exact regeneration command, and per-table intent;
- fixtures are opaque binaries — regenerate and recommit, never hand-edit;
- assertions in tests pin logical content (keys, values, snapshot count,
  value kinds), not physical file names, since regeneration changes UUIDs
  and timestamps.

## Deliberately unresolved

- Exact Paimon/Spark version pins at implementation time (paimon-rust
  currently pins Paimon 1.3.1 on `apache/spark:3.5.3`; Paimon 1.4 is
  current and pypaimon tracks it).
- Whether the provisioning script is SQL-in-PySpark (paimon-rust style) or
  `spark-sql -f fixtures.sql`.
- Whether a tags/branches fixture and a schema-evolution fixture join the
  matrix once the adapter reaches those features.
- Whether pypaimon becomes a second, cross-implementation writer for
  differential testing.

## Adversarial fixtures

Three further tables under `test-data/paimon/` —
`adversarial_manifest_list`, `adversarial_manifest_name`,
`adversarial_data_file` — exist to make a containment validator reject
them. Each is a full copy of `append_only` with exactly one path-safety
violation injected by `test-data/paimon/build-adversarial-fixtures.py`, a
standard-library-only Python script that deletes and rebuilds all three
directories deterministically from the clean `append_only` source on
every run. They are tracked rather than generated at test time for the
same reason the clean fixtures are tracked binaries rather than
runtime-generated ones (see "Decision summary" above): Rust and
TypeScript tests should not need a JVM, Spark, or network access, and a
reviewer should be able to read the exact injected bytes in a diff rather
than trust a mutation that happens inside a test run.

What each fixture violates:

- `adversarial_manifest_list`: `snapshot/snapshot-2`'s `baseManifestList`
  value is `../../../../../../../../etc/passwd` instead of a bare
  manifest-list filename. `baseManifestListSize` is left untouched, so
  this exercises a validator that must reject the name before it has any
  reason to read the size.
- `adversarial_manifest_name`: the delta manifest-list Avro file named by
  `deltaManifestList` in `snapshot/snapshot-2` has its one `_FILE_NAME`
  record value (normally `manifest-<uuid>-0`) replaced with a same-length
  string built from eight `../` segments, `etc/passwd`, and `_` padding,
  so a manifest-list entry points a manifest-file reference outside the
  table directory.
- `adversarial_data_file`: a `manifest/manifest-*` Avro file's one
  data-file entry has its nested `_FILE._FILE_NAME` (normally
  `data-<uuid>-0.parquet`) replaced with a same-length absolute path,
  `/etc/passwd/` plus `_` padding, so a manifest entry points a data-file
  reference outside the table's bucket directories.

### Same-length in-place patching

Avro Object Container Files carry no per-block checksum, only a 16-byte
sync marker; each data block's header declares a record count and a
post-codec byte count. Replacing a string with another of the exact same
byte length, at the exact byte offset it occupies, changes neither
declared value, so the block framing and the sync marker positions are
undisturbed — the file is a valid OCF before and after, differing only in
the bytes of the one string. This is sound whenever the touched bytes are
genuinely present, uncompressed, in the file, which the OCF format itself
does not guarantee — only the codec actually used for that block does.

Verifying that codec assumption surfaced a wrinkle: these files declare
`avro.codec = "zstandard"` in their header metadata, not `null`.
Decompressing both kinds of block showed why in-place patching still
worked for one Avro case but not the other:

- The delta manifest-list block patched by `adversarial_manifest_name`
  holds a single ~50-byte record, mostly random-looking UUID text. zstd's
  encoder found nothing worth compressing and stored the block as a
  literal "Raw_Block" (RFC 8878 §3.1.1.2.1) inside the zstd frame — the
  target string sits in the file's raw bytes exactly as the null-codec
  assumption would predict, so a direct search-and-replace applies.
- The manifest blocks used by `adversarial_data_file` hold two full
  manifest entries (partition, key, and value stats, sequence numbers,
  and so on) and compress for real: the ~424-byte decompressed record
  shrinks to 165-174 bytes, and no data-file name is present anywhere in
  the compressed bytes (confirmed by exhaustive search, not an
  unsuccessful grep taken on faith).

For that second case the script builds a *replacement* Avro record from
scratch instead of patching one — a minimal, schema-valid manifest entry
(using the schema read out of the file's own OCF header) with the
adversarial absolute path as `_FILE_NAME` and the bulky stats
byte-arrays collapsed to empty, since a path-containment check has no
reason to interpret them — and wraps it in a hand-built zstd frame that
is itself a single Raw_Block, sized so the total frame is byte-identical
to the original block's declared length. Constructing, and reading back
for the script's own self-check, a Raw_Block needs no zstd library at
all: it is nine bytes of fixed framing (magic, frame header descriptor,
window descriptor, a three-byte block header) plus the content verbatim.
The record count in that one manifest file's block header drops from 2
to 1 as a result — the second, unrelated data-file entry is dropped
rather than also being shrunk to fit — and nothing else in the fixture
changes.

### Limitation: `_EXTERNAL_PATH`

The manifest entry schema (`_FILE._EXTERNAL_PATH`, alongside the
`_FILE_NAME` used above) has a `["null", "string"]` union field meant to
carry an absolute external path directly. It cannot be produced by this
same-length-patch technique, including the record-reconstruction variant
used for `adversarial_data_file`: the field is `null` in every real
manifest entry Paimon writes, and setting a nullable union field from
null to a string changes the encoded record's byte length (a null branch
is one byte; a string branch is a length-prefixed byte string), which
cascades into the enclosing block's byte count and therefore the file's
total length — exactly the invariant every fixture above depends on
holding. Covering a genuine `_EXTERNAL_PATH` violation needs a unit test
against the validation function directly, not a byte-patched fixture.
