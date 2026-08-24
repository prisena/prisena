#!/usr/bin/env python3
"""Generate deterministic ORC/Avro candidates for the fixed admission matrix.

The requested populations are input-row populations, not a claim about final
ORC normalized records or Avro OCF blocks. A future production decoder must
measure the generated physical inventory and select/rewrite candidates until
the exact 1,000/10,000/100,000 format-native populations are proven. Merely
running this generator never enables a Prisena capability.
"""

from __future__ import annotations

import os

from pyspark.sql import SparkSession


WAREHOUSE = os.environ.get("PAIMON_FIXTURE_WAREHOUSE", "file:/warehouse")
if not WAREHOUSE.startswith("file:"):
    raise RuntimeError(f"fixture warehouse must be a file URI, got {WAREHOUSE!r}")


def populations() -> list[int]:
    raw = os.environ.get("PAIMON_SCALE_POPULATIONS", "1000,10000,100000")
    values = [int(value) for value in raw.split(",")]
    if not values or any(value <= 0 for value in values):
        raise RuntimeError(f"invalid positive population list: {raw!r}")
    return values


def sql(statement: str):
    print(f"SQL> {statement}", flush=True)
    return spark.sql(statement)


spark = (
    SparkSession.builder.appName("prisena-paimon-physical-scale-candidates")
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
sql("CREATE DATABASE IF NOT EXISTS deep_scale_fx")
sql("USE deep_scale_fx")

for file_format in ("orc", "avro"):
    for population in populations():
        table = f"{file_format}_scale_{population}"
        sql(f"DROP TABLE IF EXISTS {table}")
        sql(
            f"CREATE TABLE {table} (id BIGINT, group_id INT, payload STRING) "
            "USING paimon TBLPROPERTIES ("
            f"'file.format'='{file_format}', "
            "'file.compression'='zstd', "
            "'file.block-size'='64 kb', "
            "'target-file-size'='256 kb')"
        )
        sql(
            f"INSERT INTO {table} SELECT id, CAST(id % 97 AS INT), "
            "concat('value-', lpad(CAST(id AS STRING), 12, '0')) "
            f"FROM range({population})"
        )
        row = sql(
            f"SELECT count(*) AS rows, sum(id) AS checksum FROM {table}"
        ).first()
        expected_checksum = population * (population - 1) // 2
        if int(row[0]) != population or int(row[1]) != expected_checksum:
            raise RuntimeError(
                f"{table} oracle differs: rows={row[0]!r}, checksum={row[1]!r}"
            )
        print(
            f"CANDIDATE> {table}: inputRows={population}, checksum={expected_checksum}",
            flush=True,
        )

spark.stop()
print(f"WAREHOUSE> {WAREHOUSE}", flush=True)
