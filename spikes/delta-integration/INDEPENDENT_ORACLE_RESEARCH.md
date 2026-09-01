# Independent Delta JVM oracle research

> **Research snapshot: 2026-08-30 — prototype test infrastructure only**
>
> This note evaluates an excluded JVM oracle for the Delta integration spike.
> It does not authorize a JVM, Spark, Delta Kernel, Hadoop, or Scala dependency
> in Prisena's product runtime. Sources are limited to the upstream Delta Lake
> and Apache Spark projects and their Maven Central publications.

## Decision

Use **Delta Spark** as the row-result oracle. For the lane that can be executed
immediately in this workspace, pin exactly:

| Component | Exact coordinate/version | Runtime role |
| --- | --- | --- |
| Delta Spark | `io.delta:delta-spark_2.12:3.3.1` | Official independent Delta reader and CDF executor |
| Delta Storage | `io.delta:delta-storage:3.3.1` | Transitive Delta log storage API; keep the resolved version exact |
| Apache Spark SQL | `org.apache.spark:spark-sql_2.12:3.5.3` | DataFrame reader and row execution |
| Scala library | `org.scala-lang:scala-library:2.12.18` | Binary cohort declared by the official Delta POM |
| Java | **17** | Supported by the Spark 3.5 line; do not call this a Java 21 lane |

The [Delta Lake 3.3.1 release](https://github.com/delta-io/delta/releases/tag/v3.3.1)
states that Delta Spark 3.3.1 is built on Spark 3.5.3 and publishes both Scala
2.12 and 2.13 artifacts. The exact
[Maven Central POM](https://repo1.maven.org/maven2/io/delta/delta-spark_2.12/3.3.1/delta-spark_2.12-3.3.1.pom)
declares Scala 2.12.18, Delta Storage 3.3.1, and Spark 3.5.3. Apache Spark's
[3.5 documentation](https://spark.apache.org/docs/3.5.6/) lists Java 8, 11, and
17; Java 21 is not in that supported set.

The upstream POM also lists Spark Hive as `provided`. The implemented oracle
does not include it: every table is addressed by an explicit Delta path, and
the exact-Version, CDF, writer, and nested-column tests pass in offline mode
with Spark SQL alone. Adding a Hive catalog dependency would broaden the test
surface without strengthening this path-owned oracle.

This combination is independent of the product's Rust `delta-rs` /
`DeltaScanNext` implementation family. The oracle runs in Surefire's forked JVM
and asserts bounded canonical rows directly against the same expected results
as the Rust tests. A future generic cross-process runner may exchange only the
bounded canonical result file described below; it is not required to make the
current fixture-specific gate independent.

### Java 21 lane

If the acceptance matrix must execute the *same* oracle on both Java 17 and
Java 21, add a second isolated Maven module pinned to:

| Component | Exact coordinate/version |
| --- | --- |
| Delta Spark | `io.delta:delta-spark_2.13:4.0.1` |
| Apache Spark SQL | `org.apache.spark:spark-sql_2.13:4.0.1` |
| Apache Spark Hive | `org.apache.spark:spark-hive_2.13:4.0.1` |
| Scala library | `org.scala-lang:scala-library:2.13.13` |
| Java | 17 and 21, as two separate invocations |

The [Delta Lake 4.0.1 release](https://github.com/delta-io/delta/releases/tag/v4.0.1)
binds that release to Spark 4.0.1, and its
[Maven Central POM](https://central.sonatype.com/artifact/io.delta/delta-spark_2.13/4.0.1)
records Spark 4.0.1 and Scala 2.13.13. Spark 4.0.1 explicitly supports
[Java 17 and Java 21](https://spark.apache.org/docs/4.0.1/#downloading). Keep
this as a separate module instead of parameterizing one POM across incompatible
Scala/Spark binary cohorts. Delta 4.0.1 also requires the Spark 4.0.1/Hadoop
3.4.x cohort; do not combine it with the Spark 3.5 dependency tree.

The Java 17 / Delta 3.3.1 module is the recommended first gate because its
complete dependency cohort is already present in the current machine's Maven
cache. The Spark 4.0.1 module is the explicit Java 21 follow-up, not a silent
replacement of the first oracle.

## Capability evidence

| Required capability | Official JVM route | What the oracle must assert |
| --- | --- | --- |
| Exact Version replay | `spark.read().format("delta").option("versionAsOf", version).load(path)` or SQL `VERSION AS OF` | Returned schema and rows come from the requested Version, even when a newer Version exists |
| Deletion vectors | Ordinary exact-Version Delta read | Logical rows exclude the physical row indexes selected by the DV |
| `name` column mapping | Ordinary exact-Version Delta read through logical names | Logical and physical names differ, while partition predicates and projected values remain correct |
| `id` and nested mapping | Ordinary exact-Version Delta read of a protocol-valid fixture carrying Parquet field IDs | Top-level and nested logical projections resolve by field ID rather than physical name |
| Schema evolution | Exact-Version reads before and after additive evolution | Each Version exposes its own schema; old rows receive the protocol-defined nulls for added fields |
| Change Data Feed | Batch DataFrame read with `readChangeFeed=true`, inclusive `startingVersion` and `endingVersion` | Canonical rows include `_change_type` and `_commit_version` with insert/update/delete semantics |

Primary-source support:

- Delta's [batch read documentation](https://docs.delta.io/delta-batch/#query-an-older-snapshot-of-a-table-time-travel)
  says that `versionAsOf` fixes a DataFrame to one specific Version.
- Delta's [deletion-vector documentation](https://docs.delta.io/delta-deletion-vectors/)
  records scan support since Delta 2.3 and states that reads apply deletions to
  the current table state.
- The [Delta protocol's column-mapping section](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#column-mapping)
  defines `name` and `id` modes, assigns physical names and IDs to every nested
  or leaf column, and requires `id` readers to resolve Parquet `field_id`s.
- Delta's [schema-evolution documentation](https://docs.delta.io/delta-batch/#automatic-schema-update)
  defines additive evolution and `mergeSchema`; exact-Version reads make the
  historical schema observable without asking the oracle to infer it.
- Delta's [CDF documentation](https://docs.delta.io/delta-change-data-feed/#read-changes-in-batch-queries)
  specifies inclusive version bounds and the `_change_type`,
  `_commit_version`, and `_commit_timestamp` columns. The protocol separately
  defines [change-data files](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#change-data-files).

Do not combine every feature into one fixture. In particular, CDF has documented
limitations around column mapping and non-additive schema changes. Use separate
fixtures so a supported exact-Version read is not confused with an intentionally
unsupported CDF range.

## Why Java Delta Kernel is supplementary, not the sole oracle

The official Java Kernel artifacts matching the first lane are:

```xml
<dependency>
  <groupId>io.delta</groupId>
  <artifactId>delta-kernel-api</artifactId>
  <version>3.3.1</version>
</dependency>
<dependency>
  <groupId>io.delta</groupId>
  <artifactId>delta-kernel-defaults</artifactId>
  <version>3.3.1</version>
</dependency>
```

The [3.3.1 release](https://github.com/delta-io/delta/releases/tag/v3.3.1#delta-kernel)
publishes both artifacts, and the
[Kernel project README](https://github.com/delta-io/delta/blob/master/kernel/README.md#project-setup-with-delta-kernel)
defines `delta-kernel-api` as required and `delta-kernel-defaults` as the
optional default Hadoop/Parquet engine.

Kernel is valuable as a second implementation of snapshot construction:

- `Table.getSnapshotAsOfVersion(engine, version)` is a public
  [exact-Version API](<https://docs.delta.io/api/latest/java/kernel/io/delta/kernel/table#getSnapshotAsOfVersion(io.delta.kernel.engine.Engine,long)>).
- `Scan.transformPhysicalData` converts physical batches back to the logical
  table schema and returns a selection vector; the
  [Java user guide](https://docs.delta.io/delta-kernel-java/#read-a-delta-table-in-a-single-process)
  explicitly shows applying that vector to remove invalid rows. This is the
  relevant independent check for deletion vectors and physical-to-logical
  column mapping.

It is not sufficient for the complete requested oracle today. The public Java
Kernel [4.3.0 class index](https://docs.delta.io/api/latest/java/kernel/allclasses-index)
contains Snapshot, Scan, and CommitRange APIs but no public `TableChanges` or
other row-level CDF execution API. The similarly named `TableChanges` API in
current documentation belongs to **Delta Kernel Rust**, not Java. Replaying raw
commit actions through Java `CommitRange` would be a new CDF implementation in
the test and would not independently validate CDF row semantics. Therefore:

1. use Delta Spark for all canonical row comparisons, including CDF;
2. optionally run Java Kernel over exact Version, DV, and mapping fixtures as a
   second corroborating reader;
3. do not claim Java Kernel CDF coverage until a documented public Java API is
   published and pinned.

Kernel APIs are marked evolving by the upstream project, so even the optional
lane must pin one exact version and compile its adapter in the excluded spike.

## Reproducible oracle contract

The implementation lives under `spikes/delta-integration/jvm-oracle/`, outside
the Cargo workspace and outside all product manifests. Its fixture-specific
JUnit gate is the admitted route. If it later grows a generic command-line
adapter, that adapter should take only:

```text
--table <absolute temp-copy path>
--mode snapshot|cdf
--version <u64>                    # snapshot mode
--start-version <u64> --end-version <u64>  # cdf mode
--output <new temporary file>
```

The output should be canonical JSON, not `DataFrame.show()` text:

```json
{
  "oracle": {
    "implementation": "delta-spark",
    "deltaVersion": "3.3.1",
    "sparkVersion": "3.5.3",
    "scalaVersion": "2.12.18",
    "javaVersion": "17"
  },
  "mode": "snapshot",
  "version": 1,
  "schemaJson": "...",
  "columns": ["value"],
  "rows": [[1], [2]]
}
```

The executable must fail before reading data if its runtime versions do not
match the pinned cohort. Set at least these deterministic local settings:

```java
SparkSession spark = SparkSession.builder()
    .master("local[1]")
    .appName("prisena-delta-independent-oracle")
    .config("spark.sql.extensions", "io.delta.sql.DeltaSparkSessionExtension")
    .config("spark.sql.catalog.spark_catalog",
            "org.apache.spark.sql.delta.catalog.DeltaCatalog")
    .config("spark.ui.enabled", "false")
    .config("spark.ui.showConsoleProgress", "false")
    .config("spark.sql.shuffle.partitions", "1")
    .config("spark.sql.session.timeZone", "UTC")
    .config("spark.sql.warehouse.dir", temporaryWarehouse.toUri().toString())
    .getOrCreate();
```

For an exact snapshot:

```java
Dataset<Row> rows = spark.read()
    .format("delta")
    .option("versionAsOf", version)
    .load(tablePath);
```

For CDF:

```java
Dataset<Row> changes = spark.read()
    .format("delta")
    .option("readChangeFeed", "true")
    .option("startingVersion", startVersion)
    .option("endingVersion", endVersion)
    .load(tablePath);
```

Canonicalization rules:

1. Preserve the Spark SQL type for every value; do not stringify all cells.
2. Preserve null separately from an absent field.
3. Sort snapshot rows by the complete projected business tuple. Sort CDF rows
   by `_commit_version`, `_change_type`, and the complete business tuple.
4. Include schema JSON and ordered column names in the comparison.
5. Omit `_commit_timestamp` from equality unless the fixture provides an
   independently fixed timestamp; filesystem mtimes are not row semantics.
6. Bound output rows and bytes in the harness. The oracle is not permission to
   materialize an unbounded table.

### Initial fixture matrix

| Fixture | Oracle request | Required canonical result |
| --- | --- | --- |
| `test-data/delta/table-with-dv-small` | snapshots V0 and V1 | V0 values `0..9`, sum 45; V1 values `1..8`, sum 36 |
| `test-data/delta/table_with_column_mapping` | snapshot V0 through logical column names | Five rows; logical partition/data names and values, never physical names |
| deterministic `id` + nested fixture created by the Rust test | snapshot V0 | `(id, profile.name)` rows `(1, Ada)`, `(2, Lin)` |
| deterministic additive-evolution fixture | snapshots V0, V1, V2 | Version-specific schemas and the exact null/value population of added fields |
| `test-data/delta/simple_table_with_cdc` | CDF V0 through V2 inclusive | `(Mario, insert, 1)`, `(Mario, update_preimage, 2)`, `(Mino, update_postimage, 2)` |

The fixtures may be copied into a temporary directory before the oracle starts,
but the snapshot/CDF oracle process must open them read-only and must not run
VACUUM, checkpoint, optimize, repair, restore, or any write operation. Fixture
generation, when needed, runs in a separate temporary copy and records every
produced Version before the read-only oracle phase.

## Commands and acceptance

Use two explicit phases so an offline rerun cannot silently resolve a newer
artifact:

```bash
mvn -f spikes/delta-integration/jvm-oracle/pom.xml \
  dependency:go-offline

JAVA_HOME="$JAVA_17_HOME" \
mvn -o -f spikes/delta-integration/jvm-oracle/pom.xml \
  test
```

For the later Spark 4 module, run the same suite twice:

```bash
JAVA_HOME="$JAVA_17_HOME" mvn -o -f <spark4-pom> test
JAVA_HOME="$JAVA_21_HOME" mvn -o -f <spark4-pom> test
```

Acceptance requires:

- the effective Maven dependency tree contains exactly the selected Delta,
  Spark, Scala, and Delta Storage versions;
- the oracle reports those same versions at runtime;
- every result comparison uses the exact requested Version/range and canonical
  schema plus rows;
- static inputs are the read-only official fixtures under `test-data/delta`;
  writer-produced inputs are temporary paths, with no network/catalog/default
  credential source;
- no Maven/JVM dependency enters the root Cargo workspace, `src-tauri`, the
  frontend, application packaging, or shipping artifacts;
- a failure to install or run Java/Maven is an unavailable external test gate,
  never a reason to weaken the Rust product assertions or substitute a plain
  Parquet reader.

This oracle strengthens correctness evidence only. It does not make Delta,
remote reading, or Prisena production-ready.
