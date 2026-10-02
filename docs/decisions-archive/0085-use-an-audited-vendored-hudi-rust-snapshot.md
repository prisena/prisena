# ADR-0085: Use an audited vendored Hudi Rust snapshot temporarily

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the audited vendored Hudi Rust snapshot under `third_party/hudi-rs` left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted 2026-08-30; dependency source prepared, product wiring not started
- **Relates to:** ADR-0003, ADR-0039, ADR-0050 through ADR-0056, ADR-0071,
  ADR-0082, ADR-0083, and ADR-0084

## Context

ADR-0082 requires Hudi's engine graph, caller-owned storage, table-version
matrix, and bounded COW/MOR semantics to pass before a `prisena-hudi` leaf
module can enter the application. Published Hudi Rust 0.4 uses DataFusion 46,
Arrow 54, and object_store 0.11 and cannot cross Prisena's Query seam. Official
draft PR #698 moves upstream to DataFusion 55, Arrow 59, and object_store 0.13,
but it is neither published nor on Prisena's DataFusion 54.1 / Arrow 58.4
cohort.

The excluded Hudi spikes backport official PR #698 head
`c3e4009136443057be564b717c41c99420ae821c` to the workspace cohort and add a
caller-owned ObjectStore seam. The exact patch passes COW, Parquet and Avro MOR
updates, delete blocks, rollback commands, log-only slices, compacted-block
deduplication, V8/V9 basic Open, the upstream core suite, warnings-denied
Clippy, and an independently packaged offline consumer. Packaging also proves
that the two unreleased crates must move together: Cargo normalizes
`hudi-datafusion`'s sibling path into a registry dependency on unpublished
`hudi-core 0.5.0-dev`.

The preferred temporary source would be an immutable controlled Git fork, but
no external fork was authorized for this worktree. Waiting for an upstream
release would preserve the cleanest supply chain but would also leave no
auditable source from which the next local module can be built. The generated
`.crate` files are not sufficient distribution artifacts because neither
contains the upstream root LICENSE or NOTICE, and core carries an unnecessary
test-fixture payload.

## Decision

Keep one temporary **Audited Vendored Snapshot** under
`third_party/hudi-rs/`. It contains the complete `src/**` trees of the two
production crates `hudi-core` and `hudi-datafusion` (including their colocated
`#[cfg(test)]` modules), the two delete-record schemas required by core, a
reduced two-member workspace manifest and lockfile, the exact upstream
toolchain declaration, and the upstream root README, LICENSE, and NOTICE. The
separate upstream test crate, external tests/fixtures, bindings, and benchmarks
are not included.

The snapshot identity is indivisible:

- official upstream base
  `c3e4009136443057be564b717c41c99420ae821c`;
- exact compatibility/caller-owned-storage patch recorded by path and SHA-256;
- complete allowlisted-file SHA-256 manifest;
- DataFusion 54.1.0, Arrow/Parquet 58.4.0, and object_store 0.13.2;
- `hudi-core` and `hudi-datafusion` updated and reviewed atomically.

No vendored production Rust file is an independent local implementation. Any
source change replaces the recorded snapshot identity, requires a full
upstream diff review, regenerates every checksum, and reruns the dependency
and semantic gates. Direct opportunistic edits are prohibited.

Every future Prisena dependency on this snapshot must set
`default-features = false`. The RocksDB spill tier and Lance remain disabled;
enabling either is a separate native-dependency, license, resource, and
shipping decision. The vendored directory remains outside the root Cargo
workspace until separate authorization creates `prisena-hudi` and records its
workspace dependency wiring.

This decision prepares a dependency source only. It does not add Hudi Sessions,
Open, Query, commands, frontend routes, remote reading, or a supported product
claim, and it does not make Prisena release-ready or an official Apache
project.

## Verification and obligations

`third_party/hudi-rs/verify.sh` must pass before the snapshot or any consumer
change is accepted. It verifies the source and patch hashes, then performs
locked/offline rustfmt, core/DataFusion library checks, and warnings-denied
Clippy with default features disabled. An isolated consumer outside the
repository also resolves the vendored pair and passes caller-owned COW and real
Avro-log MOR queries with `cargo test --locked --offline`.

Prisena owns the temporary dependency's obligations:

1. monitor upstream security fixes, RustSec/advisory changes, and PR #698's
   replacement or supersession;
2. review every upstream diff affecting storage, timeline selection, file
   listing, log/block decoding, merge semantics, schema evolution, metadata
   tables, and DataFusion planning;
3. preserve the exact upstream LICENSE and NOTICE in source and include their
   required attribution in every distributed artifact;
4. keep the two crate revisions, lockfile, patch, checksums, and semantic
   matrix atomic;
5. rerun local/remote containment, budget, cancellation, revocation, native,
   and shipping-exclusion gates before making any support claim;
6. treat a checksum mismatch, unexplained source file, dependency-cohort split,
   or notice omission as a fail-closed dependency error.

## Exit conditions

Remove the vendored snapshot when either of these separately accepted sources
passes the same gates without weakening the admitted behavior:

1. an authorized immutable controlled fork commit that preserves exact source
   history and notice files; or
2. a published official Hudi Rust release whose core and DataFusion crates
   share Prisena's accepted engine/object-store cohort and caller-owned storage
   seam.

Migration must compare the complete semantic matrix and retained evidence, not
just compile the provider trait. The vendor is temporary even if it remains the
only working source for several releases.

## Consequences

- The repository grows by the reviewed production source needed for two
  upstream crates, but not their broad test/archive, binding, or benchmark
  trees.
- Dependency provenance and review are local and reproducible without network
  or temporary Git state.
- Prisena assumes ongoing security, update, checksum, and attribution work
  until exit.
- A later `prisena-hudi` can depend on an auditable local source without
  inventing a provider or changing the workspace engine cohort, but that module
  is not authorized by this decision alone.

## Rejected alternatives

### Create or reference an unapproved external fork

Rejected for this worktree because no external repository mutation or ongoing
fork authority was granted. An immutable controlled fork remains the preferred
exit once explicitly authorized.

### Wait without retaining an auditable source

Rejected for dependency preparation because it prevents the next local module
from starting and loses the already reviewed patch/package identity. Waiting
remains valid if product integration is deferred entirely.

### Check in the generated `.crate` archives

Rejected because the archives omit LICENSE/NOTICE, obscure ordinary source
review, and core includes unnecessary test fixtures. The reduced source tree is
smaller to audit semantically even though it is larger than the compressed
tarball.

### Copy Hudi provider behavior into `prisena-hudi`

Rejected because Prisena would silently own a new Hudi implementation and
diverge from upstream timeline, log, merge, delete, and schema semantics. The
leaf module must remain a narrow adapter over the audited source.
