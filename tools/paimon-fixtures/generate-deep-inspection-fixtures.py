#!/usr/bin/env python3
"""Generate the decision-only Paimon Deep Inspection fixture additions.

This script is run by Spark 3.5.3 with the Java Paimon 1.3.1 Spark fat jar.
It writes a disposable filesystem warehouse; callers copy only the verified
table directories into ``test-data/paimon``.  The production application does
not invoke this script.
"""

from __future__ import annotations

import os

from pyspark.sql import SparkSession


WAREHOUSE = os.environ.get("PAIMON_FIXTURE_WAREHOUSE", "file:/warehouse")
if not WAREHOUSE.startswith("file:"):
    raise RuntimeError(f"fixture warehouse must be a file URI, got {WAREHOUSE!r}")


def sql(statement: str) -> None:
    print(f"SQL> {statement}", flush=True)
    spark.sql(statement)


spark = (
    SparkSession.builder.appName("prisena-paimon-deep-inspection-fixtures")
    .config(
        "spark.sql.extensions",
        "org.apache.paimon.spark.extensions.PaimonSparkSessionExtensions",
    )
    .config("spark.sql.catalog.paimon", "org.apache.paimon.spark.SparkCatalog")
    .config("spark.sql.catalog.paimon.warehouse", WAREHOUSE)
    .config("spark.sql.catalog.paimon.metastore", "filesystem")
    .getOrCreate()
)

sql("USE paimon")
sql("CREATE DATABASE IF NOT EXISTS deep_fx")
sql("USE deep_fx")
for table in ("partitioned_buckets", "pk_changelog", "avro_append", "dynamic_pk"):
    sql(f"DROP TABLE IF EXISTS {table}")

# A partitioned, fixed two-bucket primary-key table.  The rows are numerous
# enough to exercise both buckets for both partitions under the fixed mod
# bucket function.
sql(
    "CREATE TABLE partitioned_buckets ("
    "region STRING, id INT, name STRING"
    ") USING paimon PARTITIONED BY (region) "
    "TBLPROPERTIES ('primary-key'='region,id', 'bucket'='2', "
    "'bucket-key'='id', 'bucket-function.type'='mod')"
)
sql(
    "INSERT INTO partitioned_buckets VALUES "
    "('east',1,'e1'),('east',2,'e2'),('east',3,'e3'),"
    "('east',4,'e4'),('east',5,'e5'),('east',6,'e6'),"
    "('west',1,'w1'),('west',2,'w2'),('west',3,'w3'),"
    "('west',4,'w4'),('west',5,'w5'),('west',6,'w6')"
)
sql("INSERT INTO partitioned_buckets VALUES ('east',2,'e2-new'),('west',7,'w7')")
sql("DELETE FROM partitioned_buckets WHERE region = 'west' AND id = 1")

# Input changelog production creates a persisted changelog Manifest List and
# changelog data files.  The final logical rows remain independently queryable.
sql(
    "CREATE TABLE pk_changelog (id INT, name STRING) USING paimon "
    "TBLPROPERTIES ('primary-key'='id', 'bucket'='1', "
    "'changelog-producer'='input', 'changelog-file.format'='avro')"
)
sql("INSERT INTO pk_changelog VALUES (1,'a1'),(2,'b1'),(3,'c1')")
sql("UPDATE pk_changelog SET name = 'b2' WHERE id = 2")
sql("DELETE FROM pk_changelog WHERE id = 3")

# Paimon 1.3.1's Java reference writer emits Avro data children.  This is a
# format-shape fixture, not a claim that Prisena already has Avro drill-in.
sql(
    "CREATE TABLE avro_append (id INT, name STRING) USING paimon "
    "TBLPROPERTIES ('file.format'='avro')"
)
sql("INSERT INTO avro_append VALUES (1,'a'),(2,'b')")
sql("INSERT INTO avro_append VALUES (3,'c'),(4,'d')")

# Dynamic bucket mode owns a table-level HASH index.  With this fixed input and
# local[2], two independent reference-writer runs populated buckets 0..3 with
# the same 2/3/1/2 record counts.  UUIDs and bytes still differ by run, so the
# oracle below pins rows while the observation harness records the actual HASH
# topology and index-manifest entries.
sql(
    "CREATE TABLE dynamic_pk (id INT, payload STRING) USING paimon "
    "TBLPROPERTIES ('primary-key'='id', 'bucket'='-1', "
    "'dynamic-bucket.initial-buckets'='2', "
    "'dynamic-bucket.target-row-num'='2', "
    "'dynamic-bucket.max-buckets'='4')"
)
sql(
    "INSERT INTO dynamic_pk VALUES "
    "(0,'d0'),(1,'d1'),(2,'d2'),(3,'d3'),"
    "(4,'d4'),(5,'d5'),(6,'d6'),(7,'d7')"
)

expected_rows = {
    "partitioned_buckets": [
        ("east", 1, "e1"),
        ("east", 2, "e2-new"),
        ("east", 3, "e3"),
        ("east", 4, "e4"),
        ("east", 5, "e5"),
        ("east", 6, "e6"),
        ("west", 2, "w2"),
        ("west", 3, "w3"),
        ("west", 4, "w4"),
        ("west", 5, "w5"),
        ("west", 6, "w6"),
        ("west", 7, "w7"),
    ],
    "pk_changelog": [(1, "a1"), (2, "b2")],
    "avro_append": [(1, "a"), (2, "b"), (3, "c"), (4, "d")],
    "dynamic_pk": [
        (0, "d0"),
        (1, "d1"),
        (2, "d2"),
        (3, "d3"),
        (4, "d4"),
        (5, "d5"),
        (6, "d6"),
        (7, "d7"),
    ],
}
for table, expected in expected_rows.items():
    actual = [tuple(row) for row in spark.sql(f"SELECT * FROM {table} ORDER BY 1, 2").collect()]
    if actual != expected:
        raise RuntimeError(f"{table} rows differ: expected {expected!r}, got {actual!r}")
    print(f"ROWS> {table}: {actual!r}", flush=True)

expected_audit_rows = sorted(
    [
        ("+I", 1, "a1"),
        ("+U", 2, "b2"),
        ("-D", 3, "c1"),
    ]
)
actual_audit_rows = sorted(
    tuple(row)
    for row in spark.sql(
        "SELECT rowkind, id, name FROM `pk_changelog$audit_log`"
    ).collect()
)
if actual_audit_rows != expected_audit_rows:
    raise RuntimeError(
        "pk_changelog audit rows differ: "
        f"expected {expected_audit_rows!r}, got {actual_audit_rows!r}"
    )
print(f"AUDIT> pk_changelog: {actual_audit_rows!r}", flush=True)

spark.stop()
print(f"WAREHOUSE> {WAREHOUSE}", flush=True)
