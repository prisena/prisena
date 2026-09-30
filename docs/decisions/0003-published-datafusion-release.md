# ADR-0003: Depend on published DataFusion releases

- **Status:** Accepted
- **Date:** 2026-07-29
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes:** The workspace path-dependency limitation recorded as a
  consequence in ADR-0001
- **Superseded in part by:** ADR-0005 for the canonical fixture path only
- **Selected engine release superseded by:** [ADR-0161](0161-upgrade-the-published-engine-and-toolchains.md); the published-release policy remains current

## Context

The first prototype depended directly on the sibling DataFusion source checkout
through a relative Cargo path. That made iteration against local DataFusion
convenient, but a standalone clone could not build or run tests. The Rust tests
also read a fixture from the sibling checkout, creating a second undeclared
repository dependency.

DataFusion `54.1.0` is a published patch release compatible with the project's
Rust 1.88 minimum. The application already tracks its Cargo lockfile and has a
reproducible Parquet fixture suitable for its native tests.

## Decision

- Declare `datafusion = "54.1.0"` from crates.io in `src-tauri/Cargo.toml`.
- Commit `src-tauri/Cargo.lock`; it fixes the exact resolved version for this
  application while the manifest accepts compatible `54.x` patch releases.
- Use `test-data/visual-inspector-demo.parquet` for native tests.
- Compile and test all Rust targets, including the fixture generator, against
  the published dependency graph.
- Do not use local path patches or Git revisions as the normal dependency path.
  A temporary upstream-development override requires an explicit task and must
  not enter the main lockfile accidentally.

## Consequences

Positive consequences:

- The repository builds and tests without a sibling DataFusion checkout.
- Clones and CI can reproduce the same dependency graph from the manifest and
  lockfile.
- Dependency upgrades become visible, reviewable changes.
- The test fixture and its generator live under the same version-control and
  review policy as the application.

Negative consequences:

- The first build requires crates.io access or a populated Cargo cache.
- The project no longer consumes unreleased local DataFusion changes
  automatically.
- DataFusion 54.1 selects Arrow/Parquet 58.4, so APIs or generated Parquet bytes
  may differ from a newer local checkout.
- Testing an upstream DataFusion change now requires an intentional temporary
  override or a published release.

## Migration notes

The move from the local DataFusion 54.0 development tree to crates.io 54.1.0
also moves Arrow/Parquet from 59.1 to 58.4. The fixture generator therefore uses
`set_bloom_filter_ndv` rather than the newer `set_bloom_filter_max_ndv` method.
Column metadata uses `compression()` rather than `compression_codec()`. Existing
tracked Parquet files remain readable, but regenerating the fixture is not
expected to preserve an identical binary hash across Parquet versions.

## Revisit conditions

Revisit the selected release line when:

- a required DataFusion fix or interface is available only in a newer official
  release;
- a security advisory requires a dependency update;
- Arrow/Parquet compatibility blocks a supported fixture or inspection feature;
- the project introduces a formal release cadence or automated dependency
  update policy.

Any change must review the DataFusion upgrade guide, lockfile diff, all-target
compilation, fixture generation, native metadata inspection, and terminal
metrics workflow.
