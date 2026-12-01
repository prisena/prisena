# ADR-0301: Upgrade the engine to DataFusion 56 and Arrow/Parquet 60

- **Status:** Accepted on 2026-12-01 under the owner's instruction to
  upgrade the engine and merge the series step by step, with Delta paused by
  the owner's decision. The series merged once every selected plugin built and
  passed on the new cohort.
- **Date:** 2026-12-01
- **Decision owner:** Repository owner, through the engine upgrade request
- **Supersedes in part:** [ADR-0161](0161-upgrade-the-published-engine-and-toolchains.md)'s
  selected DataFusion, Arrow/Parquet and `object_store` releases, and
  [ADR-0215](0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md)'s
  Zstandard package identities and runtime version,
  [ADR-0186](0186-adopt-an-inventoried-checked-orc-reader.md)'s unchanged
  published dependency requirements, and
  [ADR-0187](0187-adopt-an-inventoried-checked-avro-reader.md)'s 59.3.0
  archive and seven-file patch, and the Iceberg core and provider revisions
  of [ADR-0208](0208-normalize-checked-iceberg-records-through-inventoried-sources.md)
  and [ADR-0212](0212-adopt-inventoried-iceberg-core-and-provider.md).
  Their other decisions, including ADR-0003's published-release and
  tracked-lockfile policy, remain.

## Context

DataFusion 56.0.0 (published 2026-11-18) is the newest published release. It
requires Arrow/Parquet 60 and `object_store` 0.14 and declares Rust 1.95.
ADR-0161 deferred Arrow/Parquet 60 until a published engine adopted it; that
revisit condition is met. Parquet 60.1 and later also fix the malformed-file
panics recorded in prisena/prisena#588.

Several pieces of the application are derived from the exact 55.1 / 59.3
sources: the Parquet footer preflight's field map, allocation quotes for Arrow
schema and IPC construction, the local-execution check of DataFusion's default
rules, and test censuses of session configuration. The third-party table
providers (Delta, Iceberg, ORC, Avro) are inventoried snapshots pinned to the
old cohort. A [research record](../research/datafusion-56-core-upgrade-20261201.md)
lists every change found and its evidence.

## Decision

1. Select published crates.io DataFusion **56.0.0**, Arrow/Parquet **60.2.0**
   and `object_store` **=0.14.2** once in the root manifest; `sqlparser` 0.63
   follows. A later published 56.x on the same Arrow/Parquet 60 cohort may
   replace 56.0.0 when the series merges, with the same gates.
2. Parquet 60 needs `zstd-sys` 2.2.0+zstd.1.6.0, and `zstd-sys` links one native
   library, so Paimon's static metadata decoder moves with it: `zstd-safe
   =7.4.2`, `zstd =0.13.6`, runtime version 10600. Its bindings, frame header
   layout, error codes, static-context functions and macOS trace policy are
   unchanged; the 1.6.0 context estimate is 95,984 bytes, inside the 128 KiB
   workspace. The core Worker graph builds the bundled C source with only
   `std` and `experimental`; no `pkg-config` feature or environment selection
   is admitted.
3. Re-derive every 59.3/55.1-derived ledger against the new sources instead of
   relabelling it: the footer field map follows the 60.2 reader (empty
   `ColumnOrder` 2 and 3, `Statistics.nan_count`, the `FILE` logical type,
   which the strict physical profile still refuses); quotes price Arrow 60's
   ordered `Metadata` (no capacity, a copied B-tree node and its `Arc` for a
   field ID, no sort scratch) and IPC's per-field dictionary slots; the local
   origin check expects DataFusion 56's 26 default logical rules.
4. Keep the read-only SQL surface unchanged. DataFusion 56 answers `SHOW`
   statements from its virtual information schema even while that schema is
   off; the Query planner keeps refusing them, as 55.1 did. `DESCRIBE`, which
   both releases plan, stays accepted.
5. Keep Worker JSON objects in insertion order. DataFusion 55.1 enabled
   `serde_json/preserve_order` for every Worker build through
   `datafusion-physical-plan`; 56 does not. The plugin SDK and Query crates now
   declare it. The engine-free Host graph never had it and is unchanged.
6. Land the upgrade as one series of reviewable steps that merges together:
   the core cohort; then ORC, Avro and Iceberg, each on an inventoried source
   that supports the new cohort; then Delta. No step merges alone, because
   every selected plugin shares the SDK's engine types. ORC keeps its
   published 0.9.0 snapshot: no orc-rust release requires Arrow 60 yet, so its
   maintained manifests raise `arrow` from 59.0 to 60.0 (dev-only `arrow-ipc` /
   `arrow-json` from 58.0), as the open upstream upgrade does, and its sources
   compile unchanged. Avro re-bases on the published `arrow-avro` 60.2.0,
   which already assembles fragmented sync markers and validates repeated
   ones, so its recorded patch drops `src/reader/header.rs` and covers six
   files. Iceberg re-bases both complete inventories on official revisions
   that build on the new cohort (core `90e454aa…`, provider `ef8b51f9…`) and
   re-applies their checked patches. That core reads through the published
   `arrow-avro` 60.2.0, which the root patch already replaces with the
   checked reader, and the P1 probe is re-run at the new revisions so the
   harness's cohort proof keeps an official baseline.
7. Pause the Delta plugin until `deltalake-core` publishes a DataFusion 56
   release. No published release supports DataFusion 56 (1.1.x requires 55;
   2.0.0 is unreleased), and on 2026-12-01 the owner chose to wait for it
   over pinning an unreleased revision. The plugin is parked under
   `plugins/paused/delta`, outside `plugins/formats`, so generated
   registration, Worker selections, the failure-code inventory and tests
   omit it; its code, fixtures and recorded Documents are unchanged. The
   root manifest no longer selects or patches `deltalake-core`, and the
   Worker declares `plugin-delta` only as an expected `cfg` value, so its
   Delta-gated tests compile out. Restoring Delta re-bases its inventoried
   snapshot on that release; the plugin's README lists the steps.

## Consequences

With Delta paused, the lockfile carries one cohort: the DataFusion 55 /
Arrow-Parquet 59.3 crates are gone. No build can open Delta tables until the
plugin returns. The new Iceberg core requires `url` 2.5.9, so the parked
Delta plugin's exact `url` pin, which only keeps one `Url` type across the
graph, moves from 2.5.8 to 2.5.9.

DataFusion 56 also changes query results the application exposes: an omitted
Parquet null count is unknown rather than zero; session time zones apply to
mixed timestamp comparisons; `map_extract`, `date_bin`, `log`, `floor` and
`ceil` change; ASOF joins plan; new metrics appear (`output_rows_skew`,
`bytes_processed`). Recorded Browser Mock Query responses remain historical
responses from 55.1.

## Alternatives

Staying on DataFusion 55.3 with Arrow/Parquet 59.3.3 keeps today's cohort and
picks up some patch fixes, but not the 60.x reader fixes, and leaves every
derived ledger to age further. A Git or path override of the engine was
rejected by ADR-0003. Patching the inventoried Delta snapshot onto DataFusion 56
ourselves would abandon ADR-0209's exact inventory. Pinning `deltalake-core`'s
unreleased 2.0.0 revision would keep Delta available, but needs a source
exception to ADR-0003 and a port of the recorded patch onto unreleased code;
the owner chose to wait for the release. Holding the whole series until then
would keep every other plugin on the old cohort. Accepting sorted JSON
maps would change Worker output order for an engine-internal reason.

## Revisit conditions

Revisit when DataFusion 56.1 or a later cohort is published, when
`deltalake-core` publishes a DataFusion 56 release (restore Delta), when the ORC, Avro or
Iceberg upstreams publish releases for Arrow 60, or when a reader change
alters a derived ledger again.
