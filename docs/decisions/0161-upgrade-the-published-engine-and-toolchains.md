> **Engine follow-up (2026-12-01, proposed):**
> [ADR-0301](0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
> proposes DataFusion 56 with Arrow/Parquet 60 and `object_store` 0.14 in
> place of the releases selected below. Until it is accepted, the body below
> remains the selected cohort.

> **Parser ownership follow-up (2026-10-22):**
> [ADR-0192](0192-share-bounded-parquet-protocol-primitives.md) permits the
> unchanged pinned bounded Page-header protocol in the source-neutral
> `prisena-parquet-admission` module. Parquet's inspection/field recorder stays
> private; the engine, source pin, parser limits and original body below remain
> in force.

# ADR-0161: Upgrade the published engine and toolchains

- **Status:** Accepted
- **Date:** 2026-09-30
- **Decision owner:** Repository owner, through the dependency/toolchain upgrade request
- **Supersedes in part:** ADR-0003's selected DataFusion release; its published-release and tracked-lockfile policy remains current

## Context

The application selected DataFusion 54.1.0, Arrow/Parquet 58.4.0, Bun 1.4.0
and Rust 1.94.0. The owner requested an upgrade review and implementation.
The [release research](../research/dependency-toolchain-upgrade-20260930.md)
verifies published stable versions and their immutable manifests. DataFusion
55.1.0 requires Arrow/Parquet 59, while the standalone Arrow/Parquet 60
release is incompatible with that engine's types. Parquet 59 removed the
public raw Thrift header types used by Prisena's inspection scanner.

## Decision

- Select published crates.io DataFusion 55.1.0 and the compatible
  Arrow/Parquet 59.3.0 family once in the root workspace manifest. Keep
  `object_store =0.13.2` and the exact resolved graph in root `Cargo.lock`.
- Pin the tested compiler to Rust 1.98.1, the stable patch that repairs
  1.98.0's vtable miscompilation. The engine-facing Parquet and Query crates
  declare DataFusion's Rust 1.94 minimum. Other crate floors remain as
  declared; this upgrade's acceptance is on the pinned compiler, not a new
  acceptance claim for every older floor.
- Pin Bun to 1.4.2 and its published `@types/bun` package to 1.4.2; preserve
  root `bun.lock` and verify a frozen installation with that runtime.
- Replace the removed header types with published
  `polars-parquet-format =0.1.0`, default features disabled, confined to
  `prisena-parquet`. It contributes format structures and a compact-protocol
  parser, with no Polars query engine or mandatory runtime dependencies.
- Keep the existing source-read ceiling and parser-consumed `headerBytes`
  separate. Each decoder has a cumulative allocation-accounting ceiling of
  `pageHeaderBytes × (size_of::<usize>() + size_of::<i16>()) + size_of::<i16>()`,
  computed with checked arithmetic. It is 655,362 bytes at the default
  64 KiB header limit on arm64. Unknown-field nesting is capped at 64 levels.
  A private protocol adapter skips unknown binary fields without requiring
  UTF-8, while retaining the parser's allocation and recursion checks.
- Keep real executed-plan metrics, source revision validation, cancellation,
  frozen result bounds, native permissions and the immutable SQLCipher
  adapter pin unchanged. DataFusion's new peak-memory metric is expressed
  in its engine-declared byte unit.

## Consequences

Parquet header inspection uses a small independently pinned parser rather
than a private parquet-rs implementation. Its public raw CRC, V1/V2,
dictionary and statistics fields remain available. Metadata states the
actual compression codec; writer compression levels are not inferred from
that codec. Writer calls use the 59-series Bloom-filter maximum-NDV API.
The canonical tracked fixture stays intact; verification writes a disposable
fixture and queries it. Existing recorded Browser Mock responses remain
historical real responses from their producing engine.

The upgrade requires locked workspace tests and Clippy, generated-output and
selection gates, disposable writer/query checks and a fresh native Open,
Page, Preview, Query/Plans/Arrow and Generate check. The dated research report
records actual results and omissions. The decision alone is not native,
remote or distribution acceptance.

## Alternatives

Arrow/Parquet 60 would split the engine's type family and is deferred until
a published DataFusion release adopts it. A Git or sibling-source engine
override would abandon ADR-0003's published-release policy. The older
`parquet-format-safe 0.2.4` lacks statistics exactness flags; copying Arrow's
private codec would add an unnecessary maintained fork. Frontend framework,
TypeScript and Vite major upgrades are a separate migration.

## Revisit conditions

Revisit when a published engine adopts Arrow 60, a security or correctness
fix requires another cohort, or parquet-rs offers a public bounded raw-header
interface that preserves the inspection evidence. Recheck parser bounds,
IPC interoperability, native behavior and the unchanged vault source policy
with each such change.
