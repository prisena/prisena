# Avro OCF format plugin

Before changing the adapter, read the
[local format plan](../../../docs/FORMAT_REINTRODUCTION_PLAN.md#required-reading-before-changing-orc-or-avro).
It records the admitted profiles and native acceptance. Follow the
[checked-reader source and harness gates](../../../docs/FORMAT_REINTRODUCTION_PLAN.md#required-checked-reader-source-and-harness-gates)
when changing the checked API or its leaf handoff. Before changing capture, checked rows
or the Arrow handoff, read the [Avro leaf guide](../../../crates/prisena-avro/README.md)
and the [shared OCF guide](../../../crates/prisena-ocf/README.md).

## Format support summary

| Format | Recorded scope |
| --- | --- |
| Avro OCF (`.avro`) | `avro-development.json`: bounded Header, Writer Schema and Data Block inspection, stored/decoded Block Bytes, Preview and read-only SQL; local only, no generation |

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `avro` | Open, Metadata Preview, Data Preview, Query, Block Bytes/detail | Local read-only OCF development (`avro-development.json`); no frontend module |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `avro-development.json` | `parquet` and the read-only `avro` OCF plugin, Query, Parquet Generate and `testControls` |
