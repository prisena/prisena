# Real DuckDB Worker recordings, 2026-10-27

This record preserves the executed recorder run and its consumer failure/correction. The evidence qualifies the bounded recorder and its frontend consumers; it does not qualify a signed native App, Seatbelt/SCM process execution, the full workspace/feature matrix, Intel execution, release builds, native heap/RSS or physical-read bounds.

The producer source was clean commit `957601033dbec0fabfe5371eaca02f512d03fd29`, with freeze manifest SHA256 `62fcf137bd4ce25b09fda9eeca33b02269bf23411d008352e0a9302f864f28da`. The ignored only-DuckDB selection declared `plugins=[duckdb]`, Query on, Generate empty and test controls off. The actual selected Worker test features were `plugin-duckdb,query`; build/test dependency compilation of other plugin crates is not a claim that their Worker recorder branches were selected.

The exact ignored recorder was listed, then executed through the existing `host_query_tests::record_browser_mock_payloads` path:

```sh
cargo test -p prisena-default-worker --lib --locked --offline -j 1 --no-default-features --features plugin-duckdb,query --message-format=json-render-diagnostics host_query_tests::record_browser_mock_payloads -- --ignored --exact --nocapture --test-threads=1
```

The actual test executable was `prisena_default_worker-07f0cff3bd907cd7`, SHA256 `da72c00cd58c5c13ed035de9e73309bc2153af9d6e2f23599b614e29132df007`. The toolchain was Rust 1.98.1, `aarch64-apple-darwin`, debug with debuginfo/incremental disabled, offline/jobs1, explicit `MACOSX_DEPLOYMENT_TARGET=26.0`, `/usr/bin/clang++`, and `-stdlib=libc++`. The selected published `libduckdb-sys 1.20000.0` features were exactly `bundled,capi-v1,cc`; `cc 1.4.0` carried `parallel`. The recorded Cargo build-script event selected the existing ARM debug sys OUT_DIR `libduckdb-sys-813c6c500db82cf0/out`, archive SHA256 `ab801aeea65ce431f60c883cfa6cf4cf7a77befdfea37c3814ac337c05bd9eae`, with MAC26 flags. Its native version-source definitions remain `v2.0.0-dev88614` / `d54cbbe3df`; this run does not rename that artifact label to a stable release label.

The recorder passed **1 test**, emitting **18 retained projections**, **3 Rows windows**, and the same real three-table JOIN with runtime metrics collected and off. It used the existing in-process Hosted/Workbench recorder path and real plugin replies, rather than handwritten metadata or rows. The neutral disposable copy was 1,847,296 bytes, SHA256 `fa436acea69ca0a03b0e7ad535c2b08d7310da719ec9086d511a8b7a03209980`, at the recorder's fixed mtime. The output was **29 files / 561,158 bytes** under `test-data/mock/documents/duckdb`; the index retains the actual operation routes, fixture source, SQL and collect/off file references.

The first consumer run was **3 passed / 1 failed**, at the new assertion equating the envelope's safe wire Revision ID with the original source Revision. Preserve `p6-95760103-record1.json` and `.consume.log`: the original guard status remains failed/refused and must not be relabelled as a wholly passing batch. Source inspection established that the SDK intentionally publishes a bounded `revision_id` in `queryRun.target.revision`, while the Results header, Evidence head and Open Overview retain `source_revision`. Both recorded Query modes retain raw `rev·66f5b3b8a93712e4`; the envelope retains `revision-fb848a3672a2d5d9144c0c85`. `CoveredSession` owns the original payload/admission and does not rewrite revisions.

The only correction was in `tests/duckdb-recorded-document.test.ts`. It now uses the existing generated-header-backed `decodeQueryRunPayload` with the envelope's Worker Job ID, recorded SQL and Open raw source Revision, checks three actual rows, and checks target kind plus stable collect/off envelope targets. It retains the original real Results/value/evidence and mock Run binding assertions. It introduces no frontend digest normalizer, producer change or recording edit. The separate actual Bun rerun passed **4 tests / 0 failed / 50 assertions**, 173 ms. This is a consumer-only correction; the recorder was not rerun.

The return audit reports all frozen producer inputs unchanged, all 29 recorded output hashes unchanged after consumers, and the neutral copy unchanged. All three original owned process groups (`83250`, `83857`, `83937`) were empty; the neutral idle census found no holders or recorders. The correction audit reports exactly one changed frozen input (the consumer test), unchanged recordings and neutral copy.

Primary local evidence under `.scratch/p6-duckdb-recording/`:

- `freeze-957601033dbec0fabfe5371eaca02f512d03fd29.json` and `p6-95760103-record1.{json,list.log,record.log,consume.log}`.
- `p6-95760103-record1.json` SHA256 `b3e48e07bcf51642209cd51e0608beafcba49031e265123f95cc5a7598dd7a3c`.
- `p6-95760103-record1-return-audit.json` SHA256 `ee64e5f75e74aa789ea11596983fa875c1bf6f9647bb0c52c652ee062695d1f2`.
- `p6-consume-correction-audit.json` SHA256 `d860bad0d898b96c12214ac8c2aa017ef1e099b8703151d0571b8ab834f789e7`.
- `p6-95760103-consume-correction.log` SHA256 `f216108d5d4c8c624be80f3febc5fb8bf2476cb1e9e6b4dfdc7712b965d93ff7`; corrected test SHA256 `8982c04325affce8a1071f6b282f751f1dd51d893452f55ded8b0517eb898c82`.

The recorded files are retained under [`test-data/mock/documents/duckdb/`](../../test-data/mock/documents/duckdb/index.json). Broader and paired native row acceptance remains separate in the [execution plan](../DUCKDB_PLUGIN_PLAN.md).
