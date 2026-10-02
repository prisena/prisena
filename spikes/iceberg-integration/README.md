# Iceberg integration Phase-0 spike

This directory is an independent Cargo project. The repository root excludes
`spikes/` from the application workspace, so neither lockfile changes Prisena's
current DataFusion 54.1.0 graph.

## Question and result

The spike evaluates only the official Apache crates published on crates.io. It
does not add a fork, Git dependency, catalog, or production adapter.

| Gate | Evidence | Result |
| --- | --- | --- |
| Explicit metadata revision | `read_exact_metadata` passes the caller's exact metadata URI to `TableMetadata::read_from`, requires the caller's expected current Snapshot ID, and retains the exact manifest-list URI | Pass |
| Caller-owned storage | The test supplies its own `ProbeStorageFactory` and read-only `ProbeStorage`; the factory is built once and the recorded read set contains only the explicit metadata URI | Pass |
| Prisena DataFusion compatibility | The published `iceberg-datafusion 0.10.1` implements DataFusion 53.1's `TableProvider`; Prisena owns DataFusion 54.1.0 | Fail closed; Query is not admitted |
| Iceberg v3 deletion vectors | The official crate can parse v3 and contains DV support, but the Prisena integration has not yet specified or tested the complete DV evidence/application contract | Fail closed; Phase 0 rejects all v3 metadata before publication |
| Toolchain | Both official `0.10.1` crates declare Rust 1.94 | Matches Prisena's current 1.94 toolchain; using the current upstream DF54 line would separately require Rust 1.95 |

Rejecting every v3 table is intentionally stronger than rejecting only a
manifest known to carry a deletion vector. Metadata JSON does not enumerate
data/delete-file content; safely distinguishing the two requires the complete
manifest-list and manifest walk. A later implementation may narrow this gate
only after that walk detects every v3 DV and the query reader demonstrably
applies it.

## Run the passing metadata/storage probe

```sh
cargo test --manifest-path spikes/iceberg-integration/Cargo.toml
```

Expected result: three tests pass. They cover the exact metadata/current
Snapshot binding, a mismatched Snapshot request, caller-owned storage, and the
conservative v3/DV admission gate.

The metadata-only fixtures and their exact source/checksum/reduction provenance
are owned by [`test-data/iceberg/README.md`](../../test-data/iceberg/README.md).
Only metadata is read; the `s3://` locations are inert evidence strings.

## Run the Query dependency/compile gate

First show the duplicate engine families:

```sh
cargo tree \
  --manifest-path spikes/iceberg-integration/query-gate/Cargo.toml \
  -d
```

The tree contains both `datafusion 53.1.0` (through
`iceberg-datafusion 0.10.1`) and the explicit Prisena line,
`datafusion 54.1.0`.

Then run the intentionally failing compile proof:

```sh
cargo check \
  --manifest-path spikes/iceberg-integration/query-gate/Cargo.toml
```

The expected error is `E0277`: `IcebergStaticTableProvider` does not implement
the DataFusion 54 `TableProvider`. Rust reports two distinct
`datafusion_catalog` traits, one from 53.1.0 and one from 54.1.0. This package
continues to fail because it deliberately locks the published incompatibility.
The separate `spikes/iceberg-df54-route` project now proves the selected route:
ADR-0084 pins exact official revision
`1203f2c43166fbc3c0b28114aaec8a927e2a706e`, which compiles with Rust 1.94 and
implements DataFusion 54.1.0's static-Snapshot provider trait.

The dependency-policy alternatives evaluated were:

1. wait for an official published `iceberg-datafusion` compatible with
   DataFusion 54;
2. upgrade the whole Prisena workspace together to the official DataFusion
   line required by a later official Iceberg release; or
3. pin the smallest reviewed exact official revision that already contains the
   DF54 migration while retaining Rust 1.94, then replace it at the next
   compatible official release. ADR-0084 selects this temporary route.

Hand-writing or transmuting a provider across the two trait families is not a
route. Metadata/structure work may proceed independently, but Query remains a
compile/dependency gate.

## Primary sources

- Apache Iceberg Rust `0.10.1` [`TableMetadata`](https://docs.rs/iceberg/0.10.1/iceberg/spec/struct.TableMetadata.html) documents `read_from`, `current_snapshot`, and the exact typed metadata accessors used here.
- Apache Iceberg Rust `0.10.1` [`StorageFactory`](https://docs.rs/iceberg/0.10.1/iceberg/io/trait.StorageFactory.html), [`Storage`](https://docs.rs/iceberg/0.10.1/iceberg/io/trait.Storage.html), and [`FileIOBuilder`](https://docs.rs/iceberg/0.10.1/iceberg/io/struct.FileIOBuilder.html) are the caller-owned injection interfaces compiled by the passing probe.
- The official [`iceberg 0.10.1` manifest](https://docs.rs/crate/iceberg/0.10.1/source/Cargo.toml) declares Rust 1.94 and Arrow/Parquet 58 dependencies.
- The official [`iceberg-datafusion 0.10.1` manifest](https://docs.rs/crate/iceberg-datafusion/0.10.1/source/Cargo.toml) declares DataFusion 53.1.0 and Rust 1.94.
- The Apache [Iceberg specification](https://iceberg.apache.org/spec/#deletion-vectors) defines deletion vectors as a v3 capability backed by Puffin `deletion-vector-v1` blobs.
- Prisena's local dependency constraints remain [ADR-0003](../../docs/decisions/0003-published-datafusion-release.md), [ADR-0026](../../docs/decisions-archive/0026-place-the-second-format-seam-at-the-session.md), and [ADR-0056](../../docs/decisions/0056-preserve-the-session-seam-for-remote-targets.md).

## What this does not prove

This spike does not read manifest lists or manifests, validate path
containment, capture an immutable structure arena, resolve catalogs, read data
files, apply v2 delete files, apply v3 deletion vectors, inject Prisena's
remote capability, or execute a query. Those remain implementation and
acceptance gates; passing this spike must not be presented as product support.
