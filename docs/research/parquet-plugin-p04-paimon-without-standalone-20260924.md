# P04 Paimon child Parquet without a standalone Parquet plugin

This acceptance checkpoint uses source `0d7ca6d` and the existing
`build-configs/paimon-inspect-only.json`: `formats: ["paimon"]`, public Query
disabled and no Generator writer. The exact development build plan has one
lazy `prisena.default-worker.v1` with `format-paimon` as its only Cargo
feature and `paimon` as its only selected format. It declares
`paimon.child.parquet.structure`, `.preview` and `.page-introspect` under that
Worker, with no complete standalone Parquet Plugin Identity or
`parquet.open` Function in the selected package. The `paimon-inspect-only`
selected frontend bundle check also excludes standalone Parquet roots.

The macOS arm64 development `.app` built and passed `prisena:verify` with
receipt `dbfc06f9ee5b64d5c461ccadc06e83c42bd2ce4da5221aa46283caf2226605a3`.
The focused Worker integration test
`public_worker_routes_parquet_orc_and_avro_children_inside_the_parent_session`
passed with no `format-parquet` feature. Its test target requires
`format-paimon,query,generate-paimon`; those two extra test features are not
in the packaged inspection-only application. This verifies the table-owned
child routing and selected package composition separately, not a native
WKWebView interaction through this exact `.app`.

P04's real File/Tool/detached-Editor WKWebView check and same-fixture
performance comparison against P02 remain open. This checkpoint does not
claim those native gates passed or extend the default product beyond Parquet.
