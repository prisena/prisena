# Paimon Deep Inspection decision fixtures

This directory regenerates the four small, Java-reference-written fixtures
added for the Paimon Deep Inspection decision map. They are test/decision
inputs only; neither Docker, Spark, this script, nor the Java jar is an
application dependency or release input.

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
