# Local test data

All reusable local reproduction inputs live beneath this directory. Tests may
copy or mutate them only in an isolated temporary directory; product code never
rewrites these sources.

The default application supports only Parquet; CSV is a development format
presented through the generic Inspection Document path. The fixtures of the
former development formats (ORC, Avro, Paimon, Iceberg, Delta Lake and Hudi)
and their generators were removed by ADR-0155; their history remains on the
Git branch `archive/v1-formats-20260926`.

| Fixture | Purpose |
| --- | --- |
| `prisena-demo.parquet` | Canonical Parquet fixture, regenerated only through `cargo run -p prisena-parquet --locked --example generate_demo_parquet` when a task explicitly changes it |
| `csv-standard-v1.csv` | Sample of the `csv-standard-v1` contract (47 bytes: a Header, two records, an empty field and a quoted line break); the CSV plugin's end-to-end tests and its Browser Mock recording read it |
| `mock/documents/<plugin-id>/` | A document plugin's recorded Worker responses, named by `index.json`: the Open result (`open.json`), each deferred page (`page-<id>.json`) and the first window of each `rows` block (`rows-<page>-<block>.bin`), and, with Query, two Runs of one statement, metrics collected and off, each its Results frame (`query-run.bin`, `query-off-run.bin`), its framed-result envelope (`query-envelope.json`, `query-off-envelope.json`) and its Run Evidence segment (`query-evidence.bin`, `query-off-evidence.bin`). `parquet/` also records a Run of each of two statements of their own, named with their statements in `index.json`: one that fails part way through its execution (`query.partial`: its terminal `failed` event `query-partial-event.json`, its evidence-only envelope `query-partial-envelope.json` and its partial segment `query-partial-evidence.bin`; Capture Outcome `partial`), and one whose metrics exceed the smallest per-Run metrics budget, 16 MiB, at 64 target partitions (`query.notKept`: `query-not-kept-run.bin`, `query-not-kept-envelope.json` and a two-chunk segment `query-not-kept-evidence.bin` of its plan phases alone; Capture Outcome `notKept`, `exceedsBudget`). The Browser Mock replays them through the production decoders and never hand-writes a payload. The ignored `record_browser_mock_payloads` test records them from a copy under `/tmp/prisena-browser-mock/`, so no checkout path enters a fixture; `csv/` is recorded from `csv-standard-v1.csv` and holds only the two Runs of its statement |
