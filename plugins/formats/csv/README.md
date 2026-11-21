# CSV format plugin

Use the [CSV walkthrough](../../../docs/PLUGIN_AUTHORING.md#follow-a-csv-open)
for the Open, Projection, Preview and Query implementation. The
[development plan](../../../docs/FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md)
records the SDK defaults, named conformance cases and native verification.

## Format support summary

| Format | Recorded scope |
| --- | --- |
| CSV (`.csv`, `.tsv`) | Development configuration only: Open under `csv-standard-v1`, Overview, Schema and sample rows pages, and SQL; no generation |

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `csv` | Open, Metadata Preview, Data Preview, Query | Development only (`csv-development.json`); no frontend module |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `csv-development.json` | `parquet` and the `csv` document plugin, Query, Parquet Generate and `testControls` |

## CSV development workflow

CSV is a
development format selected by `build-configs/csv-development.json`: the first
plugin presented through the generic Inspection Document path, with no
frontend code of its own. It opens one local `.csv` or `.tsv` file under the
`csv-standard-v1` contract with a detected delimiter and an inferred schema,
shows Overview, Schema and Sample rows pages, reads a rows window only on
request and runs read-only SQL. It offers no Generate, is not part of the
default product and has no recorded native UI acceptance.
