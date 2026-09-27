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
| `mock/*.bin` | Framed Query and Preview payloads (JSON header + Arrow IPC) recorded from the real Worker against `prisena-demo.parquet` by the ignored test `record_browser_mock_payloads`; the Browser Mock replays them and never hand-writes Arrow bytes |
| `mock/documents/<plugin-id>/` | A document plugin's recorded Worker responses, named by `index.json`: the Open result (`open.json`), each deferred page (`page-<id>.json`) and the first window of each `rows` block (`rows-<page>-<block>.bin`). The same ignored test records them from a copy under `/tmp/prisena-browser-mock/`, so no checkout path enters a fixture; `csv/` is recorded from `csv-standard-v1.csv` |
