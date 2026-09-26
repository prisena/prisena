# Default Worker test fixtures

Small assets for default Format Worker checks beside the official format
corpora under `test-data/<format>/`. The Worker's black-box integration tests
that used them were removed on 2026-09-26.

| Asset | Provenance | Used by |
| --- | --- | --- |
| `region-zlib-index-bloom.orc`, `nation-zlib-index.orc`, `simple-none-index.orc` | Written by the former pinned native ORC helper | `region-zlib-index-bloom.orc`: a `prisena-core` host unit test; all three: manual ORC Open/Query checks |
| `hudi-cow-region/`, `hudi-cow-nation/` | Historical TPC-H `region` and `nation` output of the retired JVM Hudi helper | Retained fixture provenance only; no current generator test uses these paths |

ADR-0147 removes the ORC/Hudi Generate Functions and their helper toolchains.
The historical bytes remain test assets, not evidence of current generation
support.
