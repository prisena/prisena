# ADR-0083: Temporarily adopt an exact unreleased delta-rs DF54 revision

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the exact unreleased delta-rs revision and `prisena-delta` left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted 2026-08-30; prototype dependency, replacement required
- **Relates to:** ADR-0003, ADR-0039, ADR-0050 through ADR-0056, ADR-0071,
  and ADR-0082

## Context

Prisena's workspace owns published DataFusion 54.1.0, Arrow 58.4, and
object_store 0.13.2. The published `deltalake 0.32.4` crate exposes the required
caller-owned ObjectStore and snapshot-aware `DeltaScanNext` provider, but that
provider implements DataFusion 53.1 traits and cannot enter Prisena's Query
seam. Replacing it with a Parquet ListingTable would silently discard Delta log
reconciliation, deletion vectors, column mapping, protocol admission, and
catalog-managed authority.

The official delta-rs repository revision
`20bdf3c2c62416923fe327bd0e41976627f143ec`, produced by upstream PR #4525,
migrates that provider line to DataFusion 54. Prisena's isolated Phase-0 and
Phase-1 spikes compile it against DataFusion 54.1 and pass exact-version
Remove/Add replay, a real external deletion-vector query, name column mapping,
partition/statistics pruning, caller-owned read-only storage, unsupported
reader-feature rejection, catalog-managed path-open rejection, and foreign-DV
containment. However, the revision was never a published Rust release and its
manifest selected `buoyant/main` rather than an immutable Delta Kernel source.

## Decision

Temporarily admit exactly
`20bdf3c2c62416923fe327bd0e41976627f143ec` for the `prisena-delta` leaf module
only. Freeze its formerly floating kernel source to published
`buoyant_kernel = 0.22.2`, the cohort used by published delta-rs 0.32.4 and the
one against which PR #4525 described itself as a pure DataFusion migration.
Keep DataFusion at published workspace version 54.1.0 and require one resolved
DataFusion major in `cargo tree`.

This is an exact, unreleased official-repository revision, not adoption of an
official published delta-rs release line. The patch is part of the dependency
identity and may not be removed, broadened, rebased, or changed independently
of the delta-rs revision. `prisena-delta` owns a narrow adapter around public
snapshot/evidence interfaces and the upstream `DeltaScanNext`; it never copies
the provider and never supplies a ListingTable fallback.

The admitted slice is ordinary filesystem-managed, non-catalog-managed Delta
only. Local Open roots a mutation-denying ObjectStore at the authorized table
directory. Contained S3-compatible Open receives only core's caller-owned,
lease-bound ObjectStore for one committed Mounted Root; the leaf receives no
credential, bucket, endpoint, catalog, default chain, or arbitrary object-key
authority. Both paths bind one exact Log Version, reject selection drift before
publication, retain bounded format-native evidence, freeze a complete provider
read inventory, and expose only the exact bound `DeltaScanNext` provider.
Catalog-managed tables remain a separate Reference Provider product because
the catalog must ratify the readable version.

Core owns the remote lifecycle: bounded `_delta_log` recognition through opaque
Workspace identities, one `deltaOpen` operation budget, positive Object
Revisions and required negative absences, atomic Session publication, retained
Parquet data/CDF children, fresh-Generation Open Latest and Query, and guarded
Preview/Introspect/independent-Target reads. Query rebuilds the exact Version's
provider over the newly reacquired exact Connection Revision/Mount binding and
validates both the leaf inventory and native closure after the complete drain.

## Replacement and upgrade gates

Replace this dependency at the first published upstream release that satisfies
all of the following without a local compatibility patch:

1. DataFusion 54.1/Arrow 58/object_store 0.13 trait identity remains singular,
   or a separately accepted workspace engine upgrade passes every existing
   format/query gate.
2. Caller-owned ObjectStore injection covers log, checkpoint, data, CDF, and
   deletion-vector reads without activating a default credential/storage chain.
3. The complete deterministic Delta matrix passes: JSON and V1/V2 checkpoint
   replay, Add/Remove/DV identity, name/id and nested column mapping, schema
   evolution, partition/statistics predicates, CDF, malformed and external
   references, unsupported features, exact version drift, and provider
   inventory closure.
4. Local and contained S3 paths pass source-revision, cancellation, revocation,
   budget, and shipping-exclusion gates under ADR-0053 through ADR-0056 and
   ADR-0071.
5. The `prisena-delta` interface and retained evidence remain source-compatible
   or an explicit migration decision records the evidence change.

No semver or branch-range upgrade is permitted. Every candidate uses an exact
published version or immutable revision, regenerates the workspace lockfile,
proves a single DataFusion cohort, and reruns the full workspace gates.

## Consequences

- Prisena accepts ongoing maintenance cost for an unreleased dependency line:
  security review, upstream diff auditing, compatibility work, lockfile
  reproducibility, and replacement testing are owned locally until migration.
- The `buoyant_kernel` patch can block unrelated dependency updates and is a
  visible prototype/release blocker, not incidental Cargo configuration.
- Passing the leaf, deterministic injected-HTTP/core, and compatible real-Silo
  matrices does not make Delta, remote reading, or Prisena production-ready.
  Native WKWebView lifecycle, signing/notarization, shipping-artifact
  exclusion, and distribution acceptance remain separate open gates.
- If the exact revision cannot satisfy a required correctness or containment
  gate through its public interfaces, Query remains unavailable with typed
  evidence; the module may add a narrow evidence decoder but may not fork or
  reimplement `DeltaScanNext` silently.

## Rejected alternatives

### Keep published delta-rs 0.32.4 beside workspace DataFusion 54

Rejected because duplicate provider traits and RecordBatch identities cannot
cross the Query seam.

### Upgrade the whole workspace merely to follow delta-rs main

Rejected because it broadens one format's adoption into an engine-policy
change and invalidates already accepted query/format gates.

### Read active Parquet paths with ListingTable

Rejected because filesystem presence is not Delta state and the result would
be incorrect for Remove actions, deletion vectors, column mapping, and protocol
features.
