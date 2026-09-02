# Iceberg DataFusion 54 exact-revision route

This excluded-workspace spike proves one narrow dependency-policy fact: Apache
Iceberg Rust revision
`1203f2c43166fbc3c0b28114aaec8a927e2a706e` compiles with Rust 1.94 and exposes
`IcebergStaticTableProvider` in DataFusion 54.1.0's `TableProvider` trait
family. The revision is the official upstream change titled `build: allow the
whole DataFusion 54 line (#3033)` and precedes upstream's separate Rust 1.95
MSRV change.

Run the proof with the same toolchain as Prisena:

```sh
cargo +1.94.0 test --manifest-path spikes/iceberg-df54-route/Cargo.toml --locked
cargo +1.94.0 tree --manifest-path spikes/iceberg-df54-route/Cargo.toml -d
```

The compile-time test accepts `IcebergStaticTableProvider` only as
DataFusion 54.1.0's `TableProvider`, and the exported helper calls the
snapshot-specific constructor. Five deterministic integration tests use only
the public Iceberg writer and table interfaces to prove:

- v1 and v2 providers read an explicitly selected historical Snapshot even
  when `main` and `current-snapshot-id` point at a newer empty Snapshot;
- an explicitly selected empty Snapshot returns exactly zero rows;
- one v2 Snapshot applies both position and equality deletes, while field IDs
  preserve a renamed Parquet column;
- projection, filter, order, and limit produce the exact surviving row and the
  physical plan retains the expected Iceberg projection and predicate; and
- identity-to-truncate partition-spec evolution plans the two exact east data
  tasks across both specs. The two west files deliberately do not exist, so
  any failure to prune them makes execution fail. The same fixture proves the
  strict equality-delete and inclusive position-delete sequence boundaries,
  partition-scoped association, and active-but-unattached deletes.

The v1 and v2 table builders disable the upstream metadata cache through the
public `TableBuilder` interface because this exact revision otherwise unwraps
v1's absent Snapshot `schema-id` while constructing its cache key. Prisena
already retains the complete Manifest graph, so disabling that cache preserves
semantics and removes the panic path. This is stronger than merely resolving
two engine versions in one lockfile.

This spike does **not** itself approve the unreleased revision for the product.
An ADR must record the temporary pin and replacement policy. Product adoption
must additionally provide caller-owned contained storage, construct the table
from the already-retained metadata bytes, freeze the complete provider read
inventory, extend the delete matrix with independent official-writer/oracle
fixtures, and keep v3 deletion vectors disabled until their complete contract
passes.

Known boundaries remain explicit. Snapshot encryption key IDs exist only on
the upstream v3 metadata representation at this revision, so the product must
reject v3 before following its graph; v2 Manifest key metadata is a separate
fail-closed surface. The writer does not enforce every cross-field metric
invariant, so the product arena validates count, split-offset, equality-ID, and
typed lower/upper contradictions before publishing a provider. No test here
claims v3 deletion-vector, encrypted-file, Puffin-member, or non-Parquet data
execution support.
