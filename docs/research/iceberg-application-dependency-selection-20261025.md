# Iceberg application dependency selection — 2026-10-25

Owner-accepted policy: [ADR-0212](../decisions/0212-adopt-inventoried-iceberg-core-and-provider.md).
Dependency selection is implemented on merged #730 main4b01f4ba. Full
application compilation/cohort/Layout/P-C/W, automated and native acceptance
remain pending; this record grants no rows or source authority.

## Selected sources and exact graph

Root selects official core0.10.1 at5b82ab99aeaf50bf4f5b3b776ac9cd6380a5f3e3 and
provider0.12.0 atb641e5ebe9e92967499ae7e440ba10d7797712df through immutable Git
workspace dependencies and matching Git-source inventory patches. The core's
original sibling property macro remains path-owned in its complete inventory.
Original manifests, locks, archives, licenses, modes and source patches remain.
No DataFusion/Arrow source override or upstream feature removal is introduced.

Original root locka509ea38 (751 records) becomes actual resolver-generated
`604bf1526dd667cf6aa54f5dca11ed0da97e8c7eef3c317c0ca023c46fa690cf`:
810 records,773 registry+36 local+1 Git. All718 previous external identities
(717 registry source/version/checksums and original SQLCipher Git) and33 old
locals survive. Added:56 registry records and inventoried core/property-macro/
provider. Allocator0.2.2/0.3.0 remain;0.2.4 is absent. Engine55.1/Arrow-Parquet59.3/
object_store0.13.2, affected Rust minimum1.95 and tested1.98.1 remain unchanged.

The original approved diff and raw resolver material are under
`/tmp/prisena-iceberg-application-dependency-proposal`. Its two independent source
archives are verified by the existing source guide commands, not reconstructed
or replaced. No source change under either official package is part of this
selection; only the mutable guides gain current application context.

## Actual staged metadata and feature review

- I1 unfiltered offline metadata first materializes lock6293050c, then exits101
  on uncached Wasmgloo-timers0.3.0. It remains a non-pass. Locked/offline Darwin
  metadata then passes0.388s with633 package/nodes.
- The unchanged application baseline passes the identical Darwin command0.308s
  with575 package/nodes (JSON SHAaa6cd407…). It changes no source/HEAD/lock.
- I2 isolated Darwin resolve passes0.426s, adding only provider0.12.0; locked/
  offline confirmation passes0.342s with634 package/nodes and final604bf152 lock.
  I1→I2 adds no registry identity, removes none, and activates core's empty
  default marker from the original provider dependency (core default=[]).

Eight existing package groups gain real features: bigdecimal/num-bigint serde;
crypto-common getrandom/rand_core; Parquet encryption; OCF Complete/native-
Deflate; reqwest0.12 JSON; Syn3 extra-traits/visit; UUIDv7. ApacheAvro0.22.0 is
new withsnappy/zstandard. JSON's aggregate preserve_order/raw_value/unbounded_depth,
both IndexMaps, Tokio parking_lot, tracing and existing patched ArrowAvro codecs
are exactly unchanged. Original normal JSON compiler units already selected
preserve_order/IndexMap, with unbounded_depth in a separate host/build unit.
No new Map storage-feature switch or compiled I1/I2 layout qualification follows.

Seven existing Darwin nodes gain edges (including original optional OCF→flate2
and reqwest→serde_json becoming active). No old host identity/edge disappears.
Host selected additions and all-target lock additions are distinct sets: Wasm
cache entries stay outside Darwin metadata; previously locked heck0.4.1 and
portable-atomic1.14.0 become host-selected. Metadata is not compiler artifacts.
The new actual source/Complete/JSON/IndexMap/backend layouts and original P-C/W
need their own exact qualification; previous excluded40/41/54/60 results are not
relabeled as application passes.

## Current application verification

The dedicated Iceberg worktree passes seven actual low-cost checks: exact dual
source/archive/patch verification0.131s, independent cohort0.073s, locked/offline
Darwin metadata0.444s, registration0.411s, imports0.862s, marks0.047s and diff0.111s.
Metadata selects634 nodes, all exact inventory paths, and feature lists equal to
the approved final TMP graph. Original718 external identities survive, with
source/lock pre/post equal. These results are recorded in
`/tmp/prisena-iceberg-application-dependencies-main730/low-cost-01`; updating this
paragraph is a documentation-only projection of that executed source.

Full compiler/workspace/strict/Worker-selection/frontend/generated/checked-
reader/Complete cohort gates, independent fixed-source review and fresh paired
confined/native compatibility are pending. No prior partial/different-source
result replaces those gates; PR review/publication owns its exact source binding.

## Native scope and next implementation

All six production local profiles stay None. Iceberg still reads only the exact
user-selected JSON metadata, with unchanged limits, original source/revision
and covered Session. No manifest/list/active-file/delete interpretation, data
Preview, Query, remote/catalog, table Generate or default-product promotion is
added by linking dependencies. The next implementation must route bounded
Complete OCF through official normalization with original prepayment, exact
writer/parent occurrence, finite held-member closure, typed alias/error owners,
actual task/source stop/join and final Required fence. Existing checks' finite
fixture96MiB scopes and caches are not production constructor allowances.
