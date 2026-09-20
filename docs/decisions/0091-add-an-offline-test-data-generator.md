# ADR-0091: Add an offline test-data Generator Activity

> [!WARNING]
> **Eight-format Generator scope partially superseded by
> [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md).**
> The Generator offers six Rust writer formats. ORC and Hudi inspection and
> Query remain; their previous C++/JVM generation route is historical.

> [!WARNING]
> **Generator execution/output ownership partially superseded by
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> The Default Format Worker now owns the Generate Job, rows/writers, staging,
> helpers, validation, publication claim and cleanup. The host retains Window,
> picker-authorized Delegated Output Authority, one current Published Generation
> Binding, Finder Reveal and ordinary Open. Product behavior and read-only
> inspection remain; the replacement is accepted but unimplemented.

This record was drafted as ADR-0087 and renumbered during integration because
`main` had already assigned ADR-0087 to the Quick Look Account decision.

- **Status:** Execution/output ownership partially superseded by ADR-0146 on
  2026-09-16. Historical status: accepted and implemented 2026-09-03; baseline
  automated/bundle gates pass, native GUI verification has a partial pass
  recorded in DATA_GENERATOR.md; ADR-0089 supersedes the fixed-profile boundary
- **Relates to:** ADR-0039, ADR-0055, ADR-0082 through ADR-0086
- **Decision map:** [Define the test-data Generator Activity and first-version scope](https://github.com/prisena/prisena/issues/220)
- **Scheduled partial supersession:** ADR-0138 preserves Generator authority,
  lifecycle and publication while replacing the all-writer module graph and
  global helper preparation at Static Composition Retirement.

## Context

The owner requested TPC-H test-data generation for all eight inspected formats,
selected from a new far-left Activity. They chose a Primary Sidebar surface,
table/format multi-selection, four scale presets, fixed basic output profiles,
reuse of existing projects, and a bundled environment that works offline on
first use. They subsequently authorized the remaining recommended decisions
and completion of the implementation.

This adds local writes to an inspection application whose Session providers,
SQL and remote leases remain read-only. Existing fixture scripts are not a
product lifecycle: some overwrite data, some depend on external test-only
infrastructure, and none owns the Window, cancellation or result authority.

## Decision

Add `prisena-generator` as an independent, shell-free module. Its implementation
owns native TPC-H rows, bounded format writers, one process-wide generation,
Window-scoped directory/result references, cancellation/drain and complete-batch
publication. `prisena-core::generator` composes published output references with
the existing format-specific Open functions. Tauri owns only invoking-Window
derivation, the dedicated output picker, bundled-resource location, Finder
reveal, and graceful native close/quit. Generation does not become an Inspection
Session, Open Attempt, Query Run, or Tool View.

Selecting the current directory means the invoking Window's exact local
Workspace Root. The alternative output picker grants independent output
authority and never binds or replaces a Root. A generation creates a new named
child directory; an existing name always fails. Writers receive an owned
hidden staging tree and the known final location. A no-replace rename publishes
only a complete batch. Cancellation and publication contend for one terminal
claim; accepted cancellation remains in progress until workers and child
processes drain and owned temporary files are cleaned. Normal Window close and
application quit drain active generation. Failed cleanup is reported rather
than deleting an object whose identity changed.

Use the exact published `tpchgen` core 2.0.2, independent of its Arrow adapter,
and retain the workspace's existing Arrow 58.4/DataFusion 54.1 and format pins.
Reuse native writers for Parquet, Avro OCF, CSV, Paimon, Iceberg and Delta. A
private bounded NDJSON adapter invokes official ORC 2.2.0 and Hudi 0.15.0 Java
writers in the bundled Temurin 17.0.20.1+1 runtime. Its process receives a clean
environment and an owned temporary/home directory, never Connection secrets,
runtime discovery, a command shell or a user-installed JVM. The helper's
Hadoop adapter uses Java NIO for local permission/status operations.

The build prepares and verifies exact toolchain and Maven dependency checksums
and retains notices. Those generated resources are the only new bundle input;
Silo, Docker, Spark fixture tooling, source fixtures and build caches remain
excluded. Downloading build inputs is separate from offline application use.
Existing signing/notarization and remote-release gates remain separate.

## Product contract

`docs/DATA_GENERATOR.md` owns the current behavior and verification status.
The first profiles have no user-editable partition, update/delete, history,
index, codec or physical-layout settings. TPC-H SF 0.001, 0.01, 0.1 and 1 are
available, defaulting to 0.01. Logical-row reproducibility is scoped to the
generator/profile and inputs; it does not promise identical physical bytes.
The tiny fractional sample preserves upstream repeated business keys. CSV's
existing all-Utf8 inspection contract remains explicit.

## Consequences

The app gains a deliberate, bounded local output capability without relaxing
read-only Session providers or SQL. Bundled Java adds material artifact size
and its own build-input/provenance maintenance. Browser Mock proves only the
sidebar interaction; actual generator output must reopen and query through
Prisena, and the debug bundle must exercise offline native generation.

Output directory creation/publication uses retained native directory handles
and exclusive operations. Upstream writer I/O still uses filesystem paths;
this is not a descriptor-confined writer sandbox. Concurrent replacement by
another local process remains a prototype limitation, with identity checks
and fail-closed cleanup. Force termination can leave an unpublished staging
directory; there is no durable job recovery or automatic orphan deletion.
