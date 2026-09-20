# Default Worker test fixtures

Small assets the default Format Worker's black-box tests need beside the
official format corpora under `test-data/<format>/`.

| Asset | Provenance | Used by |
| --- | --- | --- |
| `region-zlib-index-bloom.orc`, `nation-zlib-index.orc`, `simple-none-index.orc` | Written by the former pinned native ORC helper | `tests/orc_worker.rs` read-only Open/Query checks |
| `hudi-cow-region/`, `hudi-cow-nation/` | Historical TPC-H `region` and `nation` output of the retired JVM Hudi helper | Retained fixture provenance only; no current generator test uses these paths |

ADR-0147 removes the ORC/Hudi Generate Functions and their helper toolchains.
The historical bytes remain test assets, not evidence of current generation
support.
