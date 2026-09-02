# Hudi Phase-0 integration spike

> **PROTOTYPE — NOT AN INTEGRATION OR RELEASE CLAIM**
>
> This directory is excluded from Prisena's Cargo workspace. It proves a
> narrow local route and records adoption gates; it does not add Hudi support
> to the application.

## Decision

Do not adopt either `hudi-rs` 0.4.0 or current `main` directly into Prisena's
application graph yet.

- `hudi-rs` 0.4.0 uses DataFusion 46, Arrow 54.2, and `object_store` 0.11.2.
  Prisena uses DataFusion 54.1.0, Arrow 58.4.0, and `object_store` 0.13.2.
  The combined engine manifest does not even resolve: `hudi-core` pins
  `chrono = 0.4.39`, while DataFusion 54 requires `chrono >= 0.4.44`. Even if
  that solver conflict is patched, the schema and storage trait types remain
  non-interchangeable major-version cohorts.
- Official `hudi-rs` `main` at
  `75b188ef2fbf7e3622c4424ff0d061c89be803b1` uses DataFusion 52, Arrow 57,
  and `object_store` 0.12. It is closer but still not compatible with the
  workspace cohort.
- Both routes construct storage internally through `parse_url_opts`. Their
  `TableBuilder` accepts key/value storage options, not a caller-owned
  `Arc<dyn ObjectStore>` or `Storage`. That prevents Prisena from preserving
  its contained, revision-bound, read-only remote capability. Remote Hudi is
  therefore a hard no-go, not a later polish item.

## What the executable probe proves

The probe creates temporary table-version-6, timeline-layout-1 local fixtures
and calls the published `hudi` 0.4.0 API:

1. A completed COW `commit` becomes the exact revision anchor and projects one
   Parquet-only file slice.
2. A completed MOR `deltacommit` projects one file slice containing one base
   Parquet file plus one log-file path.
3. A later inflight instant is not selected as the anchor.
4. A separate gate cross-checks every returned slice creation instant against
   the completed-instant set. This is necessary because 0.4.0's storage-listing
   path chooses a slice by timestamp but does not itself require completed-set
   membership.

The MOR fixture intentionally contains an empty log file and never reads it.
It proves **topology only**: exact completed anchor → file group → file slice →
base/log paths. It does not prove log-block decoding, rollback correctness,
record merge semantics, query execution, metadata-table use, or remote reads.

## Fail-closed Phase-0 contract

The executable contract admits only:

- local COW, table version 5 or 6, timeline layout 1, Parquet base files;
- local MOR topology at the same table/layout/base cohort, with observed log
  container version 1 and only `avro`, `parquet`, `delete`, or `rollback`
  block kinds.

It rejects unknown table types, other table versions, other timeline layouts,
ORC/HFile/Lance base formats, unknown log versions or block kinds, MOR payload
claims, and every remote/caller-owned-storage request. This is deliberately
narrower than everything upstream can parse.

## Run

```bash
cargo test --manifest-path spikes/hudi-integration/Cargo.toml
cargo run --manifest-path spikes/hudi-integration/Cargo.toml
```

To reproduce the expected DataFusion cohort resolution failure:

```bash
cargo check --manifest-path \
  spikes/hudi-integration/engine-cohort/Cargo.toml
```

The observed error says `hudi-core 0.4.0` selected `chrono 0.4.39`, while
`datafusion 54.1.0` requires `^0.4.44`. A future successful resolution is not
automatic compatibility; it triggers the trait/type identity probe described
in `engine-cohort/src/lib.rs`.

## Adoption plan from this result

1. Keep Hudi behind an isolated `prisena-hudi` module and a format-native
   timeline/file-group/file-slice evidence model.
2. Implement local COW first, with Prisena's own open-time containment,
   immutable arena, exact completed-instant membership, and Parquet leaf reuse.
3. Add MOR only after real fixtures prove log block/version admission,
   completed membership, rollback/dedup/compacted-block handling, log-only file
   groups, and bounded record merging. Topology evidence can land before query.
4. Do not start remote Hudi until upstream accepts a caller-owned storage seam
   compatible with Prisena's guarded `object_store` 0.13 capability, or a
   reviewed thin fork supplies one without changing the workspace dependency
   policy.
5. Re-run an engine integration spike only when the upstream crate shares the
   DataFusion 54 / Arrow 58 / `object_store` 0.13 cohort, or after an explicit
   application-wide engine-upgrade decision.

## Primary sources

- [hudi-rs 0.4.0 release](https://github.com/apache/hudi-rs/releases/tag/release-0.4.0)
- [hudi-core 0.4.0 dependency manifest](https://docs.rs/crate/hudi-core/0.4.0/source/Cargo.toml)
- [hudi-rs current workspace manifest](https://github.com/apache/hudi-rs/blob/75b188ef2fbf7e3622c4424ff0d061c89be803b1/Cargo.toml)
- [0.4.0 table builder](https://github.com/apache/hudi-rs/blob/release-0.4.0/crates/core/src/table/builder.rs)
- [current storage construction](https://github.com/apache/hudi-rs/blob/75b188ef2fbf7e3622c4424ff0d061c89be803b1/crates/core/src/storage/mod.rs)
- [Hudi technical specification](https://hudi.apache.org/learn/tech-specs/)
- [Hudi storage layout](https://hudi.apache.org/docs/1.0.1/storage_layouts/)
