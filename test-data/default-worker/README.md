# Default Worker test fixtures

Small assets the default Format Worker's black-box tests need beside the
official format corpora under `test-data/<format>/`.

| Asset | Provenance | Used by |
| --- | --- | --- |
| `region-zlib-index-bloom.orc`, `nation-zlib-index.orc`, `simple-none-index.orc` | Written by the pinned native ORC helper | `tests/orc_worker.rs` |
| `hudi-cow-region/`, `hudi-cow-nation/` | TPC-H `region` (5 rows) and `nation` (25 rows) at scale factor 0.001, written by the pinned bundled JVM Hudi helper (`tools/generator-runtime`, protocol 2, COPY_ON_WRITE table version 6, one completed commit, relative member paths) through `crates/prisena-generator/tests/hudi_runtime.rs` with `PRISENA_HUDI_EXPORT_DIR` set | `tests/hudi_worker.rs`, where the fake JVM helper copies them as its output so helper ownership, cancel, failure and tamper cases stay hermetic |

The Hudi tables are stand-ins for the helper's output only; the real bundled
runtime is exercised by the ignored `bundled_jvm_helper_*` tests once
`scripts/prepare-generator-runtime.py` has prepared `src-tauri/resources/generator-runtime`.
