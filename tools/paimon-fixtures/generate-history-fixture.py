#!/usr/bin/env python3
"""Generate the branch/tag fixture reserved for Paimon History acceptance.

Run with the same digest-pinned Spark 3.5.3 / Paimon 1.3.1 environment as the
other fixture generator. The output is test infrastructure only. Current
Revision does not read branch or tag metadata and this script enables no
product capability.
"""

from __future__ import annotations

import os

from pyspark.sql import SparkSession


WAREHOUSE = os.environ.get("PAIMON_FIXTURE_WAREHOUSE", "file:/warehouse")
if not WAREHOUSE.startswith("file:"):
    raise RuntimeError(f"fixture warehouse must be a file URI, got {WAREHOUSE!r}")


def sql(statement: str):
    print(f"SQL> {statement}", flush=True)
    return spark.sql(statement)


spark = (
    SparkSession.builder.appName("prisena-paimon-history-fixture")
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
sql("DROP TABLE IF EXISTS history_branch_tag")
sql(
    "CREATE TABLE history_branch_tag (id INT, payload STRING) USING paimon "
    "TBLPROPERTIES ('primary-key'='id', 'bucket'='1')"
)
sql("INSERT INTO history_branch_tag VALUES (1,'main-1'),(2,'main-2')")

baseline_snapshot = int(
    sql(
        "SELECT snapshot_id FROM `history_branch_tag$snapshots` "
        "ORDER BY snapshot_id DESC LIMIT 1"
    ).first()[0]
)
sql(
    "CALL sys.create_tag("
    "table => 'deep_fx.history_branch_tag', "
    "tag => 'baseline', "
    f"snapshot => {baseline_snapshot})"
)
sql(
    "CALL sys.create_branch("
    "table => 'deep_fx.history_branch_tag', "
    "branch => 'experiment', "
    "tag => 'baseline')"
)

sql("INSERT INTO history_branch_tag VALUES (2,'main-2-new'),(3,'main-3')")
sql(
    "INSERT INTO `history_branch_tag$branch_experiment` "
    "VALUES (2,'branch-2'),(4,'branch-4')"
)

main_rows = [
    tuple(row)
    for row in sql("SELECT * FROM history_branch_tag ORDER BY id").collect()
]
branch_rows = [
    tuple(row)
    for row in sql(
        "SELECT * FROM `history_branch_tag$branch_experiment` ORDER BY id"
    ).collect()
]
tag_rows = [
    tuple(row)
    for row in sql(
        "SELECT tag_name, snapshot_id, schema_id FROM `history_branch_tag$tags` "
        "ORDER BY tag_name"
    ).collect()
]
branch_names = [
    row[0]
    for row in sql(
        "SELECT branch_name FROM `history_branch_tag$branches` ORDER BY branch_name"
    ).collect()
]

expected_main = [(1, "main-1"), (2, "main-2-new"), (3, "main-3")]
expected_branch = [(1, "main-1"), (2, "branch-2"), (4, "branch-4")]
if main_rows != expected_main:
    raise RuntimeError(f"main rows differ: expected {expected_main!r}, got {main_rows!r}")
if branch_rows != expected_branch:
    raise RuntimeError(
        f"branch rows differ: expected {expected_branch!r}, got {branch_rows!r}"
    )
if tag_rows != [("baseline", baseline_snapshot, 0)]:
    raise RuntimeError(f"tag roots differ: {tag_rows!r}")
if "experiment" not in branch_names:
    raise RuntimeError(f"experiment branch is absent: {branch_names!r}")

print(f"HISTORY> baseline snapshot {baseline_snapshot}", flush=True)
print(f"HISTORY> main {main_rows!r}", flush=True)
print(f"HISTORY> experiment {branch_rows!r}", flush=True)
spark.stop()
print(f"WAREHOUSE> {WAREHOUSE}", flush=True)
