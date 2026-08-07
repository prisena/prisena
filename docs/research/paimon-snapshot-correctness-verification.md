# Paimon snapshot-correctness verification

- **Status:** Verification record, non-normative
- **Verified:** 2026-08-07
- **Ticket:** Wayfinder ticket "Verify snapshot-correct querying on real Paimon
  fixtures" on the map "Chart the Paimon table target route"
- **Verdict:** Pass. `paimon-datafusion` 0.3.0 returned exactly the reference
  implementation's rows on every fixture, including primary-key merge-on-read,
  `_VALUE_KIND` deletes, deletion vectors, schema evolution, and ORC-backed data
  files. Snapshot pinning through `copy_with_time_travel` genuinely controls what
  is read.

## Method

Fixtures were written by the reference implementation (Java Paimon 1.3.1 through
Spark 3.5.3) and then read back by a throwaway Rust harness built on `paimon`
0.3.0 and `paimon-datafusion` 0.3.0, against DataFusion 54.1.0. Each fixture was
designed so that a reader which skipped a semantic step would return visibly
different rows, and the expected rows were written down before running the
harness.

Environment: macOS, Rust 1.96.0, Microsoft OpenJDK 17.0.17, pyspark 3.5.3, the
`paimon-spark-3.5-1.3.1.jar` fat jar from Maven Central passed with `--jars`.

Deviation from the fixture-generation research note: that note recommended Spark
inside a pinned Docker image. Docker was unavailable on this machine, so a local
JDK 17 with pyspark was used instead, at the repository owner's direction. The
Spark and Paimon versions match what apache/paimon-rust pins for its own
integration provisioning. Resolving the Paimon Spark artifact through `--packages`
fails, because the transitive Hive dependencies pull two jars that are absent
from Maven Central; downloading the fat jar and passing `--jars` avoids
transitive resolution entirely, which is also what paimon-rust's own Dockerfile
does.

## Fixtures and results

Every fixture returned exactly its expected rows, matching Spark's own view.

| Fixture | Construction | Expected | Result |
| --- | --- | --- | --- |
| `append_only` | two appends, parquet | 5 rows, ids 1-5 | pass |
| `pk_mor` | pk `id`, bucket 1: insert 3, insert overlapping key `2`, delete id `3`, insert id `4` | exactly `1/a1`, `2/b2`, `4/d1` | pass |
| `pk_dv` | same sequence with `deletion-vectors.enabled` | exactly `1/a1`, `2/b2`, `4/d1` | pass |
| `orc_append` | `file.format = orc`, one append | 3 rows | pass |
| `schema_evo` | insert, `ADD COLUMNS (age INT)`, insert | 3 rows, `age` null for the pre-alter rows | pass |

The primary-key fixtures are the load-bearing ones. `pk_mor`'s snapshot 4 holds
six physical records across four data files, one of which carries
`delete_row_count = 1`. The harness returned three logical rows. Had key
deduplication been skipped, the superseded `2/b1` would have appeared; had
`_VALUE_KIND` delete markers been ignored, id 3 would have appeared. Neither did.
`pk_dv` reached the same result through a different mechanism, with an index
manifest present and fourteen manifest entries walked after a compaction
snapshot.

## Snapshot pinning

Pinning was checked against the same table at three points, which also confirms
that merge is correct at each snapshot rather than only at the head:

| Pinned snapshot | Rows returned |
| --- | --- |
| 4 (latest) | `1/a1`, `2/b2`, `4/d1` |
| 2 | `1/a1`, `2/b2`, `3/c1` |
| 1 | `1/a1`, `2/b1`, `3/c1` |

`has_resolved_travel_snapshot()` reported true in each case, and
`travel_snapshot()` returned the pinned identity.

## Incidental findings

- **The dependency graph resolves and builds in practice.** `paimon` 0.3.0,
  `paimon-datafusion` 0.3.0, and DataFusion 54.1.0 co-resolve with no
  intervention, confirming by compilation what had only been read off the
  manifests.
- **`copy_with_time_travel` is async; `PaimonTableProvider::try_new` is
  synchronous** and returns a `Result`. Both shape the open path.
- **`ManifestEntry::kind()` and `bucket()` are `pub(crate)`.** The ADD/DELETE
  kind and the bucket number are exactly what structure evidence wants to show.
  The type derives serde, so its own serialized model exposes `_KIND` and
  `_BUCKET`, and the harness read them that way. This is a real gap in the typed
  API rather than a defect in the evidence-source decision, and making those two
  getters public is a natural addition to the upstream report.
- **`TableSchema` and `Snapshot` keep private fields but expose complete
  accessors**, so structure evidence needs no workaround there.
- **Binding a bare table directory works as expected**, and a directory with no
  `schema/schema-N` fails cleanly, which is the intended "not a Paimon table"
  probe.
- **Reading ORC-backed data files works**, so limiting the first slice to
  Parquet-backed tables is confirmed to be a product cut rather than a technical
  limit.

## Fixture provisioning script

Run with a JDK 17 `JAVA_HOME`, `SPARK_HOME` pointing at the pyspark package, and
`PYSPARK_SUBMIT_ARGS="--master local[2] --jars <paimon-spark-3.5-1.3.1.jar> pyspark-shell"`.

```python
from pyspark.sql import SparkSession

WAREHOUSE = "file:/tmp/paimon-fixtures/warehouse"

spark = (
    SparkSession.builder.appName("paimon-fixtures")
    .config("spark.sql.extensions",
            "org.apache.paimon.spark.extensions.PaimonSparkSessionExtensions")
    .config("spark.sql.catalog.paimon", "org.apache.paimon.spark.SparkCatalog")
    .config("spark.sql.catalog.paimon.warehouse", WAREHOUSE)
    .config("spark.sql.catalog.paimon.metastore", "filesystem")
    .getOrCreate()
)
spark.sql("USE paimon")
spark.sql("CREATE DATABASE IF NOT EXISTS fx")
spark.sql("USE fx")

spark.sql("CREATE TABLE append_only (id INT, name STRING) USING paimon")
spark.sql("INSERT INTO append_only VALUES (1,'a'), (2,'b'), (3,'c')")
spark.sql("INSERT INTO append_only VALUES (4,'d'), (5,'e')")

spark.sql("CREATE TABLE pk_mor (id INT, name STRING) USING paimon "
          "TBLPROPERTIES ('primary-key'='id', 'bucket'='1')")
spark.sql("INSERT INTO pk_mor VALUES (1,'a1'), (2,'b1'), (3,'c1')")
spark.sql("INSERT INTO pk_mor VALUES (2,'b2')")
spark.sql("DELETE FROM pk_mor WHERE id = 3")
spark.sql("INSERT INTO pk_mor VALUES (4,'d1')")

spark.sql("CREATE TABLE pk_dv (id INT, name STRING) USING paimon "
          "TBLPROPERTIES ('primary-key'='id', 'bucket'='1', "
          "'deletion-vectors.enabled'='true')")
spark.sql("INSERT INTO pk_dv VALUES (1,'a1'), (2,'b1'), (3,'c1')")
spark.sql("INSERT INTO pk_dv VALUES (2,'b2')")
spark.sql("DELETE FROM pk_dv WHERE id = 3")
spark.sql("INSERT INTO pk_dv VALUES (4,'d1')")

spark.sql("CREATE TABLE orc_append (id INT, name STRING) USING paimon "
          "TBLPROPERTIES ('file.format'='orc')")
spark.sql("INSERT INTO orc_append VALUES (1,'a'), (2,'b'), (3,'c')")

spark.sql("CREATE TABLE schema_evo (id INT, name STRING) USING paimon")
spark.sql("INSERT INTO schema_evo VALUES (1,'a'), (2,'b')")
spark.sql("ALTER TABLE schema_evo ADD COLUMNS (age INT)")
spark.sql("INSERT INTO schema_evo VALUES (3,'c',30)")

spark.stop()
```

## What this does not establish

- Nothing about hostile tables. The harness's containment walk reported clean on
  every fixture because every fixture is well formed; the rejection paths of the
  containment decision were not exercised against a crafted manifest.
- Nothing about scale. Every fixture is a handful of rows in a single bucket.
- Nothing about partitioned tables, dynamic or postpone buckets, merge engines
  other than the default, changelog producers, or the Avro data-file format.
- Nothing about concurrent writers mutating a table while it is open.
