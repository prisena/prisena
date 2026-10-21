# Avro reintroduction dependency probe

Isolated research evidence, 2026-10-21. This is not a product plugin or a native
acceptance. The root manifest and application lockfile are unchanged.

## Reproduce

From the repository root:

```sh
cargo test --manifest-path spikes/avro-reintroduction/Cargo.toml --locked
cargo fmt --manifest-path spikes/avro-reintroduction/Cargo.toml -- --check
cargo clippy --manifest-path spikes/avro-reintroduction/Cargo.toml --all-targets --locked -- -D warnings
```

On 2026-10-21, all eight unit tests, formatting and strict Clippy passed with
Rust 1.98.1. The macOS debug test link emitted an `__eh_frame` compact-unwind
size warning; the tests completed successfully. No native workflow was run.

The independent lock started from the application lock and retains **every
DataFusion component at 55.1.0 and every Arrow component at 59.3.0**. A fresh
unconstrained resolution of `datafusion = "=55.1.0"` alone can select 55.2.0
component crates, so the independent lock is part of this evidence.
The probe uses published `arrow-avro = "=59.3.0"`, with explicit `deflate`,
`snappy`, `zstd`, `bzip2`, and `xz` features. Its async and object-store features
are disabled. The crate archive's Cargo checksum is
`9145b685d586482102e4fe3d40349fe00086c0b219d51cae9daaead4698849ea`.

## What the probe establishes

The source builds a tiny OCF directly from the Avro specification: fixed schema,
fixed 16-byte sync marker, and three long values `(1, 2, 3)`. No binary fixture
or external data service is required. Tests cover:

- Published reader output crossing directly into Arrow 59.3.0 types.
- `SELECT SUM(value)` returning `6` through DataFusion 55.1.0 after
  `SessionContext::register_batch`. This is an in-memory batch/SQL handoff,
  not a source-backed provider, cancellation, revision, or authority test.
- Reader/writer roundtrips for uncompressed, Deflate, Snappy, Zstandard, Bzip2
  and XZ blocks. These small writer-generated roundtrips are not an
  independent codec compatibility matrix.
- Nullable unions in either branch order mapping to nullable `Int64`, and
  a two-non-null-branch union mapping to an Arrow dense union. They do not
  establish that every union type works in the grid or all SQL operators.
- Rejection of an `i64::MAX` `array<null>` item count. This tests the upstream
  count guard, not a practical small CPU or allocation budget.

Three deliberately named `published_baseline_*` tests document unsafe baseline
behavior and **pass when that behavior is reproduced**:

- All 15 interior Header sync splits corrupt the returned Header marker.
- A corrupted repeated Block marker is accepted and still returns three rows.
- A Snappy payload shorter than its four-byte checksum panics; the test catches
  that panic so it cannot escape the harness.

Those passing observations are reasons to reject the unmodified reader for
production. They are not passing security checks.

## Exact-source findings and dependency decision

The [published 59.3.0 source](https://docs.rs/crate/arrow-avro/59.3.0/source/)
uses the correct shared Arrow 59.3.0 cohort, but does not preserve the historical
checked reader's safety contract:

| Concern | Published 59.3.0 source | Required before production |
| --- | --- | --- |
| Stored block allocation | `reader/block.rs` reserves only input-backed bytes; its later accumulation has no caller ceiling | Reject the advertised stored length against a frozen caller bound before any reservation or payload accumulation |
| Decompression | `compression.rs` uses unbounded `read_to_end` or `decompress_vec` | Bounded output for all enabled codecs; check Snappy's advertised decoded size before allocation; apply the decoded limit to uncompressed blocks too |
| Short Snappy checksum | Slices `block[block.len() - 4..]` | Return an error before slicing when fewer than four bytes are present |
| Fragmented sync | Header and Block still use `16 - to_decode` | Use `16 - bytes_remaining` before consuming each fragment; test all 15 splits for both markers |
| Repeated sync validation | `Reader::read` never compares `block.sync` to Header sync | Compare the entire marker before decoding/decompression, including fragmented invalid markers |
| Failure termination | `Iterator::next` delegates to `read` after an error | Forward the first error once and terminate the reader/producer without polling it again |
| Array/map counts | `reader/record.rs` rejects cumulative count above `i32::MAX` | Preserve this upstream fix; it is not a configurable low work budget |

The array/map and input-backed reservation fixes are present in 59.3.0 after
the upstream [OCF size/item-count hardening PR](https://github.com/apache/arrow-rs/pull/10237).
The checks from archived [ADR-0068](../../docs/decisions-archive/0068-add-standalone-avro-ocf-through-a-checked-format-leaf.md)
and [ADR-0090](../../docs/decisions-archive/0090-fix-fragmented-avro-sync-markers.md)
are a separate contract and must not be inferred from that PR.

Recommendation: use a reviewed local source snapshot of published Arrow Avro
59.3.0, with a new dependency decision, immutable upstream archive identity,
license/notice, a narrow patch and reproducible source inventory. Rebase the
historical hardening onto the current source instead of restoring the old
58.4.0 reader or changing the application's engine cohort. Preserve upstream
59.3.0's additional integer/count fixes. There is no reason to change the root
DataFusion/Arrow dependency policy for this reader.

The minimal source patch touches `src/reader/block.rs`,
`src/reader/header.rs`, `src/reader/mod.rs`, and `src/compression.rs`.
`ReaderBuilder::with_block_limits(stored, decoded)` can restore the caller
contract; the adapter still owns Header/schema/Block-count/source budgets.
Async and object-store APIs remain outside the selected path and its claims.

## Smallest production slices

1. Admit the checked 59.3.0 source and prove exact/one-smaller stored and decoded
   bounds for every codec, both fragmented markers, corruption, short Snappy,
   and termination after one failure. Include the dependency decision and source
   verifier in that review.
2. Add a shell-free OCF leaf with bounded Header metadata, writer-schema nodes,
   and Data Block framing. Open scans/retains framing and skips payloads; Block
   count, byte/length arithmetic, repeated markers, cancellation and retained
   bytes remain explicit. Adapt useful historical algorithms/tests, not the old
   Worker or frontend architecture.
3. Add `plugins/formats/avro/plugin.json` and its native SDK adapter for local
   files. Publish generic Overview, Header, Writer Schema and Data Blocks pages,
   properties and bounded Bytes routes. Follow the current `LocalSource`
   descriptor/witness path; no path reopen and no old per-format shell state.
4. Add bounded Preview and a fresh checked reader per Query scan, retaining
   source validation and closing its producer on error or consumer release.
   Exercise a real source-backed provider before claiming Query integration.
5. Add declaration/build selection gates, operation conformance and native
   Open/Preview/Query smoke. Remote reads, Generate, deep record-position
   parsing and a custom Quick Look block remain separate work.

The initial supported data-type matrix still needs fixtures for nested records,
arrays/maps, enums/fixed, binary, logical temporal/decimal types, named references
and invalid/unsupported schemas. The two union tests here are intentionally
small; dense unions also need grid/IPC and SQL semantics checks.
