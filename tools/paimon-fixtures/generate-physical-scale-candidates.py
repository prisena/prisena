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


def formats() -> list[str]:
    values = [value.strip() for value in os.environ.get(
        "PAIMON_SCALE_FORMATS", "orc,avro"
    ).split(",")]
    if not values or any(value not in {"orc", "avro"} for value in values):
        raise RuntimeError(f"invalid format list: {values!r}")
    return values


TARGET_FILE_SIZE = os.environ.get("PAIMON_SCALE_TARGET_FILE_SIZE", "256 kb")
RANGE_PARTITIONS = int(os.environ.get("PAIMON_SCALE_RANGE_PARTITIONS", "2"))
if RANGE_PARTITIONS <= 0:
    raise RuntimeError("PAIMON_SCALE_RANGE_PARTITIONS must be positive")
ORC_ROW_INDEX_STRIDE = os.environ.get("PAIMON_ORC_ROW_INDEX_STRIDE")
ORC_STRIPE_ROW_COUNT = os.environ.get("PAIMON_ORC_STRIPE_ROW_COUNT")
FILE_BLOCK_SIZE = os.environ.get("PAIMON_SCALE_FILE_BLOCK_SIZE", "64 kb")
ORC_EXTRA_FIELDS = int(os.environ.get("PAIMON_SCALE_ORC_EXTRA_FIELDS", "0"))
WRITE_BATCH_SIZE = os.environ.get("PAIMON_SCALE_WRITE_BATCH_SIZE")
if ORC_EXTRA_FIELDS < 0:
    raise RuntimeError("PAIMON_SCALE_ORC_EXTRA_FIELDS must be non-negative")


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

for file_format in formats():
    for population in populations():
        table = f"{file_format}_scale_{population}"
        sql(f"DROP TABLE IF EXISTS {table}")
        format_options = (
            f", 'orc.row.index.stride'='{ORC_ROW_INDEX_STRIDE}'"
            if file_format == "orc" and ORC_ROW_INDEX_STRIDE
            else ""
        )
        if file_format == "orc" and ORC_STRIPE_ROW_COUNT:
            format_options += (
                f", 'orc.stripe.row.count'='{ORC_STRIPE_ROW_COUNT}'"
            )
        if WRITE_BATCH_SIZE:
            format_options += f", 'write.batch-size'='{WRITE_BATCH_SIZE}'"
        extra_fields = "".join(
            f", extra_{index} BIGINT" for index in range(ORC_EXTRA_FIELDS)
        ) if file_format == "orc" else ""
        extra_values = "".join(
            f", id * {index + 2} AS extra_{index}"
            for index in range(ORC_EXTRA_FIELDS)
        ) if file_format == "orc" else ""
        sql(
            f"CREATE TABLE {table} (id BIGINT, group_id INT, payload STRING{extra_fields}) "
            "USING paimon TBLPROPERTIES ("
            f"'file.format'='{file_format}', "
            "'file.compression'='zstd', "
            f"'file.block-size'='{FILE_BLOCK_SIZE}', "
            f"'target-file-size'='{TARGET_FILE_SIZE}'{format_options})"
        )
        sql(
            f"INSERT INTO {table} SELECT id, CAST(id % 97 AS INT), "
            f"concat('value-', lpad(CAST(id AS STRING), 12, '0')){extra_values} "
            f"FROM range(0, {population}, 1, {RANGE_PARTITIONS})"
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
