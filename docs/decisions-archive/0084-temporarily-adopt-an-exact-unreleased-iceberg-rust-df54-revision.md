# ADR-0084: Temporarily adopt an exact unreleased Iceberg Rust DF54 revision

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the exact unreleased Iceberg Rust revision and `prisena-iceberg` left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted 2026-08-30; local provider wiring and the format-owned
  remote leaf seam are implemented, while core remote composition, broader
  acceptance, and replacement remain required
- **Relates to:** ADR-0003, ADR-0026, ADR-0039, ADR-0050 through ADR-0056,
  ADR-0071, and ADR-0082

## Context

Prisena's workspace owns published DataFusion 54.1.0, Arrow/Parquet 58.4,
object_store 0.13.2, OpenDAL Core 0.58, and Rust 1.94. The published
`iceberg-datafusion 0.10.1` provider implements DataFusion 53.1 traits, so it
cannot enter Prisena's Query seam even though the matching published
`iceberg 0.10.1` metadata crate already serves the Open-time evidence module.
Keeping both engine generations in the lockfile would not bridge their
`TableProvider`, `ExecutionPlan`, or `RecordBatch` identities.

Apache Iceberg Rust revision
`1203f2c43166fbc3c0b28114aaec8a927e2a706e`, the official upstream change
`build: allow the whole DataFusion 54 line (#3033)`, declares Rust 1.94,
DataFusion 54, Arrow/Parquet 58.4, object_store 0.13.2, and OpenDAL 0.58. It
precedes the separate upstream Rust 1.95 MSRV change. Prisena's excluded
`spikes/iceberg-df54-route` project compiles that exact revision with Rust
1.94, resolves one DataFusion 54.1.0 trait family, and proves that
`IcebergStaticTableProvider::try_new_from_table_snapshot` implements the same
`TableProvider` trait used by Prisena. Its executable v2 fixture also constructs
the provider from retained `TableMetadata` and verifies through SQL that one
position delete and one equality delete are both applied.

The provider is only one gate. Prisena must still construct its `StaticTable`
from the exact retained metadata bytes, use caller-owned contained storage,
freeze and cross-check the complete provider read inventory, and prove that
v2 equality and position deletes are applied correctly. A catalog-backed
provider or provider refresh would violate the bound-Snapshot Session model.

## Decision

Temporarily admit both `iceberg` and `iceberg-datafusion` from exactly
`1203f2c43166fbc3c0b28114aaec8a927e2a706e`. The two crates must share that
source identity and must resolve to the workspace's single DataFusion 54.1.0,
Arrow/Parquet 58.4, object_store 0.13.2, and OpenDAL 0.58 cohort. No branch,
tag range, or floating Git reference is permitted.

`prisena-iceberg` owns the narrow adapter around upstream metadata and
`IcebergStaticTableProvider`. It builds the upstream `Table` from the already
retained and remeasured metadata value and the exact bound Snapshot ID; it
does not ask a catalog, infer a newer metadata file, or refresh provider state.
It disables the upstream metadata cache through the public `TableBuilder`
interface: the exact revision's cache key unwraps a v1 Snapshot's optional
schema ID, while the uncached reader correctly handles v1. Prisena already
retains and serves the complete immutable Manifest graph, so this cache is
unnecessary for the admitted path.
Its caller-owned storage implementation denies mutation, confines every read
to the authorized table root, and freezes the complete manifest-list,
Manifest, data-file, and delete-file inventory before Query publication.

Only the admitted v1/v2 local slice may become queryable. Selected v3 tables,
encryption, Puffin deletion vectors, unknown feature flags, unsupported member
formats, and inventory mismatches remain typed terminal outcomes until their
complete evidence and query-correctness contracts pass. The static provider's
write methods remain unavailable; Prisena exposes no write route.

## Replacement and upgrade gates

Replace the exact revision at the first published official line that satisfies
all of the following without a local compatibility patch:

1. It preserves one engine/Arrow/object-store/OpenDAL public-type graph, or a
   separately accepted whole-workspace upgrade passes every existing format
   and Query gate.
2. It accepts caller-owned storage for metadata, manifests, data, delete, and
   Puffin reads without constructing a catalog or default credential chain.
3. Exact-Snapshot v1/v2 data, schema/spec evolution, partition transforms,
   equality deletes, position deletes, filter/projection/limit pushdown, and
   malformed/adversarial fixtures match an independent official Iceberg
   reader.
4. Retained account identities and the provider's complete planned/read
   inventory agree, including shared Manifests and delete associations.
5. Local and contained S3 paths pass source-revision, cancellation,
   revocation, budget, scale, and shipping-exclusion gates under ADR-0053
   through ADR-0056 and ADR-0071.

Every candidate uses an exact published version or immutable revision,
regenerates the workspace lockfile, verifies the dependency tree, and reruns
the complete workspace gates.

## Observed implementation evidence

The local implementation now uses the exact pair in both `prisena-iceberg` and
the workspace lockfile. `cargo tree` resolves one DataFusion 54.1.0,
Arrow/Parquet 58.4, and object_store 0.13.2 cohort for Iceberg. The leaf module
constructs `IcebergStaticTableProvider` from retained `TableMetadata`, compares
the unfiltered scan-task data/delete inventory with the retained arena, serves
metadata/Manifest bytes from the frozen retained values, confines live member
reads to the authorized inventory, and denies every unadmitted read and
mutation method. It compares retained metadata and Manifest bytes with their
sources before and after a successful Query.

The same leaf module now exposes a caller-owned, catalog-free remote seam. An
explicit metadata object and bytes produce an opaque selection; the second
exact Open conditionally rereads that object, follows only the caller-supplied
positive Object Revisions and negative absence observations, and seals the
same immutable Iceberg account. Open reads metadata and Manifest artifacts but
does not read data- or delete-file payloads. The frozen `StorageFactory`
rejects every unknown path and mutation, and Query validates the complete
source closure before provider publication and again before a successful Run
may be admitted. Deterministic leaf tests cover shared and historical
Manifests, equality/position deletes, changed/late/missing objects, authority
escapes, v3/Puffin/non-queryable members, exact provider inventory, and
independent retained-closure remeasurement.

Deterministic tests prove both equality and position deletes through the exact
DF54 provider. The core contract additionally opens an all-Parquet Snapshot,
executes `SELECT id FROM data ORDER BY id`, observes equality-delete-correct
rows `1, 2, 4`, records the exact Snapshot binding on the immutable Run, and
rejects a later Query after member drift. A Snapshot with active ORC or Avro
members remains typed `icebergNonParquetQueryUnsupported` and consumes no Run
identity. The strict frontend wire admits only the recorded provider revision
and capabilities; its all-Parquet Browser fixture executes an immutable Run,
while disabled states are blocked before native invocation.

The excluded `spikes/iceberg-independent-observer` lane now supplies the
separate reader-family result oracle required by the replacement matrix. It
pins official Apache Iceberg Java `1.6.1`, creates v1 plus v2 Parquet fixtures,
then discards the mutable writer table and reloads one explicit metadata JSON
through Java `StaticTableOperations`. Java `TableScan` and `IcebergGenerics`
independently derive the exact table UUID, metadata SHA-256, Snapshot ID,
selected Schema ID, task/delete inventory, and result rows. The v2 case plans
one position and one equality delete and reduces the literal source rows
`1, 2, 3, 4` to `1, 4`; the public `prisena-iceberg` local Open and frozen
provider must reproduce the complete evidence. The lane remains local,
unpartitioned, all-Parquet evidence and does not replace the contained-remote,
native, signing, or artifact gates.

These tests complete the first local v1/v2 Parquet Query path and the
format-owned remote leaf seam. Core now also adapts one exact `AccessLease`
into that seam, owns cancellation/drain and the `icebergOpen` operation ledger,
publishes Sessions atomically, captures Parquet/ORC/Avro children, and
reacquires a fresh Generation for Query and Open Latest. The deterministic
authority/lifecycle matrix passes for v1/v2, equality and position deletes,
opaque Workspace activation, external/change/missing/negative-late/revocation/
endpoint-stop failures, cancellation drain, wrong binding, physical children,
and exact Run binding. The real all-Parquet Iceberg v2 Silo lane passes;
native WKWebView lifecycle acceptance, signing/notarization, and the
shipping-artifact audit remain pending.

## Consequences

- Prisena owns security review, upstream-diff auditing, lockfile
  reproducibility, and replacement testing for an unreleased dependency.
- The exact revision is an explicit prototype/release blocker, not an
  incidental implementation detail.
- Metadata and Query use one Iceberg source identity rather than two nominal
  versions with potentially different semantics.
- Passing the exact-revision spike, leaf matrix, and deterministic core matrix
  does not satisfy the external/native/release gates.
- Passing local Iceberg tests does not make the remote slice or Prisena
  production-ready.

## Rejected alternatives

### Keep published Iceberg metadata and a duplicate DataFusion 53 provider

Rejected because distinct Rust traits and Arrow values cannot cross the Query
seam.

### Query the retained Parquet paths with a ListingTable

Rejected because filesystem presence is not Iceberg Snapshot membership and a
plain listing scan would ignore Manifest status, schema/partition evolution,
and equality/position deletes.

### Use the current upstream main revision

Rejected because it broadens the dependency to unrelated post-gate changes
and now declares Rust 1.95. The chosen earlier revision is the smallest exact
official source that satisfies the accepted toolchain and engine cohort.

### Wait while exposing structure-only support as complete Iceberg support

Rejected because the user-visible integration requires exact-revision Query
semantics. Until the remaining gates pass, Query stays disabled with typed
evidence and the release claim stays unchanged.
