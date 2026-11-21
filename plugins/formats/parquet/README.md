# Parquet format plugin

Use the [Product Map](../../../docs/PRODUCT_MAP.md) for product scope and
[Local Acceptance](../../../docs/LOCAL_ACCEPTANCE.md) for native verification.
Before changing inspection or evidence, read the
[Workbench and inspection contracts](../../../docs/agents/inspection-contracts.md)
and the [Parquet admission guide](../../../crates/prisena-parquet-admission/README.md).
The [Generator guide](../../../docs/DATA_GENERATOR.md) owns writer controls and
output semantics.

## Format support summary

| Format | Recorded scope |
| --- | --- |
| Parquet (`.parquet`, `.pq`, or a local file with no extension and `PAR1` magic) | Inspection, Preview, Introspect, SQL, and test-data generation enabled by default |

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `parquet` | Open, Metadata Preview, Data Preview, Query, Generate | Default implementation |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `parquet-development.json` | Parquet product capabilities with `testControls` and `developerDetail` |
| `loopback-development.json` | Parquet, Query, Generate, test controls, the loopback File command and SIMPLE HDFS Checks, browsing and single-file Parquet reading |
| `parquet-preview-no-query-development.json` | `parquet` without Query or Generate, plus `testControls` (Query compiled out, so the controls are too) |
