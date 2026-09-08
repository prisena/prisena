# Paimon Deep Inspection decision fixtures

This directory regenerates the small Java-reference-written fixtures added for
the Paimon Deep Inspection decision and provides the dormant History and
physical-family admission generators. They are test inputs only; neither
Docker, Spark, these scripts, nor the Java jar is an application dependency or
release input.

## Fixed writer

- Image: `apache/spark:3.5.3`
- Image digest: `sha256:d0f5d63bfbbffdbec08debb4911554ba671a2fa7398374db8db314d80328f576`
  (`linux/arm64`, bundled Java 11.0.24 in the observed run)
- Jar: `paimon-spark-3.5-1.3.1.jar`, downloaded from Maven Central
- Jar size: `41,895,267` bytes
- Jar SHA-256: `ae563a00a0746bd42c9c1fdabdb55e402f25f03efaf0b19a47a0a8b819deae4b`
- Spark master: `local[2]`

Use the digest, not a mutable image tag, for generation:

```bash
docker pull apache/spark@sha256:d0f5d63bfbbffdbec08debb4911554ba671a2fa7398374db8db314d80328f576
curl -fL --output /tmp/paimon-spark-3.5-1.3.1.jar \
  https://repo.maven.apache.org/maven2/org/apache/paimon/paimon-spark-3.5/1.3.1/paimon-spark-3.5-1.3.1.jar
shasum -a 256 /tmp/paimon-spark-3.5-1.3.1.jar
```

Create an empty disposable directory, make it writable by the container, then
run from the repository root. Replace `/tmp/paimon-deep-warehouse` with that
exact directory:

```bash
docker run --rm \
  -e SPARK_LOCAL_IP=127.0.0.1 \
  -e PAIMON_FIXTURE_WAREHOUSE=file:/warehouse \
  -v /tmp/paimon-deep-warehouse:/warehouse \
  -v /tmp/paimon-spark-3.5-1.3.1.jar:/opt/paimon-spark-3.5-1.3.1.jar:ro \
  -v "$PWD/tools/paimon-fixtures/generate-deep-inspection-fixtures.py:/opt/generate.py:ro" \
  apache/spark@sha256:d0f5d63bfbbffdbec08debb4911554ba671a2fa7398374db8db314d80328f576 \
  /opt/spark/bin/spark-submit \
  --master 'local[2]' \
  --jars /opt/paimon-spark-3.5-1.3.1.jar \
  --conf spark.driver.bindAddress=127.0.0.1 \
  --conf spark.driver.host=127.0.0.1 \
  --conf spark.ui.enabled=false \
  /opt/generate.py
```

The loopback settings are load-bearing in Docker local mode: without both
driver settings, the local executor can fail while fetching the mounted jar
from the container hostname. The generator drops and recreates its four tables
under `deep_fx.db` and fails unless the reference reader returns the declared
logical and changelog rows.

After that row oracle passes, manually inspect the generated Snapshot/options,
partition/bucket and artifact topology before copying these directories. The
row oracle alone does not validate those structural facts:

- `partitioned_buckets`
- `pk_changelog`
- `avro_append`
- `dynamic_pk`

Then verify them through the production Paimon Open/validated-walk module and a
direct SQL oracle over its independently pinned provider:

```bash
cargo run -p prisena-paimon --locked --example observe_fixture_matrix -- \
  partitioned_buckets pk_changelog avro_append dynamic_pk
```

Set `PAIMON_OBSERVER_CHECK_ONLY=1` when only the exit status and fixture count
are needed; omit it to print the complete JSON evidence document. Check-only
asserts Arrow column count/name/type/nullability, typed JSON logical rows, and
complete Retained Value assembly/JSON decoding for every selected Manifest
Entry. Snapshot/options, topology, artifact counts, tree digests, and HASH/DV
semantics remain manual diffs against the fixture matrix.

The observer inventories every Snapshot, Schema, Manifest occurrence, complete
native Manifest Entry, Index Manifest entry, and physical artifact. Historical
Index Manifests are a decision-only extension read directly from trusted
fixture Snapshot paths; they do not exercise production containment, witnesses,
or retained Open ownership.

The SQL oracle uses the pinned provider directly. It does not traverse
`prisena-core`'s production Query/Run seam and therefore does not validate
live-source checks, process-wide Run serialization, read-only `SQLOptions`,
bounded result/Plan evidence, or Latest-Run transitions.

## Reproducibility boundary

The fixture semantics and table shapes are deterministic, but the directory
bytes are not: Java Paimon embeds commit times, commit-user UUIDs, and artifact
UUIDs. Regeneration therefore produces a reviewed replacement rather than a
byte-identical tree. Pin logical rows, Snapshot/Schema counts and relationships,
partition/bucket topology, artifact families, and index/DV semantics; never pin
writer-generated file names as cross-run identities.

## Dormant History fixture

`generate-history-fixture.py` creates one table with a retained `baseline` tag,
an `experiment` branch created from that tag, and divergent main/branch rows.
It follows Paimon 1.3's Spark procedures and `$branch_...` table syntax. This is
fixture infrastructure for Phase 2A; Phase 0/1 product code must not enumerate
or select it.

Run it by replacing the mounted generator path in the digest-pinned command
above, then inspect the generated `deep_fx.db/history_branch_tag` table. The
script fails unless main, branch, and tag roots match its independent literal
oracle.

## Dormant ORC/Avro admission candidates

`generate-physical-scale-candidates.py` creates ORC and Avro candidate tables
for input populations 1,000, 10,000, and 100,000. Override the comma-separated
list with `PAIMON_SCALE_POPULATIONS`. Input rows are deliberately not described
as ORC normalized records or Avro OCF blocks: a production family decoder must
measure the exact physical population and the fixed admission harness must
select or regenerate a candidate before it can count toward ADR-0066.

The generator also accepts the following explicit calibration inputs; every
non-default value is part of the fixture identity and must be recorded with the
result rather than treated as an ambient tuning knob:

- `PAIMON_SCALE_FORMATS=orc` or `avro`;
- `PAIMON_SCALE_TARGET_FILE_SIZE`, `PAIMON_SCALE_FILE_BLOCK_SIZE`, and
  `PAIMON_SCALE_RANGE_PARTITIONS`;
- `PAIMON_SCALE_WRITE_BATCH_SIZE`; and
- ORC-only `PAIMON_SCALE_ORC_EXTRA_FIELDS`, `PAIMON_ORC_STRIPE_ROW_COUNT`,
  and `PAIMON_ORC_ROW_INDEX_STRIDE`.

`cargo run -p prisena-core --example measure_physical_scale -- TABLE_DIR...`
measures candidates through the production leaf parsers. The observed exact
Avro three-point layout, exact ORC 1,000-record layout, tree digests, retained
bytes, and remaining ORC gate boundary are recorded in
[`orc-avro-physical-scale-measurement.md`](../../docs/research/orc-avro-physical-scale-measurement.md).

`generate-physical-adversaries.py` derives deterministic standalone malformed
parser inputs from one reviewed ORC or Avro child:

```bash
python3 tools/paimon-fixtures/generate-physical-adversaries.py \
  orc /absolute/path/to/seed.orc /tmp/prisena-orc-adversaries
```

The output manifest pins every mutated byte string and requires rejection
without panic or partial evidence. These inputs do not pass through a Paimon
table and do not enable any physical capability. Exact declared-count, extent,
nesting, decompression, and local/contained-remote matrices remain obligations
of the future production decoder and fixed scale gate.

For an audit of one tracked tree, run this inside the table directory:

```bash
find . -type f -print0 | sort -z | xargs -0 shasum -a 256 | shasum -a 256
```

The resulting digest includes each relative path and file SHA-256. It pins the
currently reviewed tree only; it is not the regeneration oracle.

The older `append_only`, `pk_mor`, `pk_dv`, `orc_append`, and `schema_evo`
fixtures were generated with the same Java Paimon 1.3.1 / Spark 3.5.3 writer
pair before this containerized generator was added. Their exact original
procedure and logical-row verification are recorded in
`docs/research/paimon-snapshot-correctness-verification.md`. Do not claim this
new script reproduced their current bytes.

## UI showcase suite

To export the ten clean tables into one portable demonstration workspace, run
`python3 tools/paimon-fixtures/export-demo.py`. It creates
`test-data/paimon-demo` with a Chinese walkthrough, per-table query files, and
a SHA-256 inventory; no Java writer or network access is needed. Source tables
are copied byte-for-byte. Existing destinations are rejected. Use `--output`
for a different destination and `--verify` to check its inventory. Generated
copies are ignored by Git; the reviewed source corpus remains authoritative.

Open `test-data/paimon` as the native Workspace Root and follow
[`test-data/paimon/SHOWCASE.md`](../../test-data/paimon/SHOWCASE.md) for the
smallest set of tables that covers every currently implemented Paimon page.
The suite reuses the reviewed corpus rather than copying equivalent tables.

`showcase_pk_dv` is the one derived clean fixture. The product currently opens
only latest, while the real `pk_dv` head intentionally has an empty DV range;
the non-empty declaration is retained at Snapshot 5. Regenerate the derived
table with:

```bash
python3 tools/paimon-fixtures/build-showcase-fixtures.py
```

The script removes only later Snapshot JSON files and changes the ordinary
LATEST hint. It never rewrites a Manifest, Index Manifest, data file, or index
payload. Its focused Current Revision Account test fixes Snapshot ID, offset,
length, cardinality, and exact data-identity association. The pinned Java
Paimon 1.3.1 / Spark 3.5.3 reference reader independently fixes the Snapshot-5
logical rows as `(1,a1)`, `(2,b2)`, `(3,c1)`; the Workbench Query contract
asserts the same result.
