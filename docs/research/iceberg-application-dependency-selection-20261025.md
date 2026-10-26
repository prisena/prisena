# Iceberg application dependency selection — 2026-10-25

Owner-accepted policy: [ADR-0212](../decisions/0212-adopt-inventoried-iceberg-core-and-provider.md).
Dependency selection in [#731](https://github.com/prisena/prisena/pull/731) is
qualified for the compiler and dependency compatibility gates below at frozen
`e44b5a730de4655ea7aa964cfc113c338d3c1af2`, rebased onto merged main `21ed0d91`.
Fresh scoped native compatibility for its newly bound app pair also passes.
Format constructor/source/P-C/W and row admission remain separate; this record grants
no rows or source authority.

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

### Fixed-source compiler and artifact qualification — 2026-10-26

All following application results bind frozen `e44b5a73` and root lock
`604bf1526dd667cf6aa54f5dca11ed0da97e8c7eef3c317c0ca023c46fa690cf`.
The evidence root is `/tmp/prisena-iceberg-731-final-native-prep-e44`; each named
`RESULTS.json` records the exact command, source, inputs, logs and stop status.
Earlier guard-stopped attempts remain incomplete and unchanged.

| Executed gate | Result and evidence below that root |
| --- | --- |
| Rust format; locked/offline workspace tests and all-target Clippy `-D warnings` | Format passes in `gates-rust-core/RESULTS.json`; `gates-rust-core-retry02/RESULTS.json` passes 1623 unit/doc cases, 0 failures, 24 ignored and strict Clippy. |
| Five-format Worker unit/strict; wire and engine-free Host graph | `gates-selected/RESULTS.json` passes both; the first two commands in `gates-interfaces/RESULTS.json` pass. Its interrupted Worker-matrix command stays incomplete. |
| All frontend selections and full Worker selection matrix | `gates-frontend-selection-only/RESULTS.json` passes 15 actual builds; `gates-worker-matrix-after-full-target-clean-01/RESULTS.json` passes `bun run default-worker:check` in 4018.479s, without a disk stop. |
| Actual confined Worker/semantic execution | `buildless-confined/RESULTS.json` passes 7 Parquet, 1 Delta checkpoint, 2 Iceberg and 1 semantic case using exact preserved five-format test executable SHA `85175406e4acfd38aee96c25e2cb278a79dd8670bd06cf529789838b8a7997ba`. |
| Current application Complete OCF source/artifact/backend | `ocf-release-source-stamped-postcleanup-02/RESULTS.json` passes the cold ordinary release-library build (2736.046s), exact source stamp, actual compiler/metadata, explicit OCF fingerprint and full native-Deflate gate over 73 artifacts. |
| Independent current Iceberg/OCF modes | `independent-ocf-current-null-01/RESULTS.json` and `independent-ocf-current-native-deflate-05-coexist/RESULTS.json` pass respectively 40/41 tests, both all-target strict modes and full source/artifact/backend gates over 54/60 actual artifacts. |
| Independent current Delta compatibility | `independent-delta-current-default-05-coexist/RESULTS.json` contains the passing 43-test/source/cohort/format round; its later disk start stop remains a non-pass. `independent-delta-current-default-06-tail/RESULTS.json` pins that unchanged round and passes remaining strict/metadata/compiler commands. `independent-delta-current-checked-data-05-coexist/RESULTS.json` independently passes 89 tests and its complete strict/source/cohort/metadata/compiler sequence. |

The earlier frontend/build/source suite remains attributed to original
`47427e07`: `/tmp/prisena-iceberg-application-dependencies-main730/frontend-source-01/RESULTS.json`
records 2398 Bun tests, build and source/generation/import/mark checks. The
frontend/test/package/lock inputs are byte-identical through `e44b5a73`; its
fresh selection builds are separately recorded above. Both fixed e44 review
axes report zero findings in `/tmp/prisena-deps731-e44-independent-review/REVIEW.json`.
They do not replace final acceptance review or format-specific C/P/W gates.

### Newly bound app pair — scoped native compatibility passed

The current ordinary debug-Host/release-Worker app is preserved at
`/tmp/prisena-iceberg-731-final-native-prep-e44/native-postcleanup-current-04-registered/preserved-new-e44/Prisena.app`.
Its Host SHA is `27877ff8f940f7f57a4a9914ddd457ab3ea6a6b864b387e2d3f2a9ca44a7e669`;
Worker SHA is `d59e25ddeec6dd16ecdd71b00ad8cc6cc338b6eb93e6593812b4009f0fce61d9`.
`native-postcleanup-current-05-tail/RESULTS.json` (SHA
`c77f6ada145dae84d3fa4db7f807f8bdd9887d9f53f4cdc9aab941f4596c19f0`)
passes all 14 recorded guards and explicitly connects the actual ordinary
Worker bin event and SHA-matched Worker→Iceberg→OCF plus SDK/Tokio chain to
that unchanged full bundle and the qualified release cohort (proof SHA
`f7ce5a016c22f3c46e211ee48e4ab3c57ad0dcb589f0b0cbbd88ca7ab4d217fd`).
The actual byte/inventory chain is in its `binding-projection.json` and
`new-worker-chain.json`; no new OCF `fresh:false` assertion is invented.

The preceding app-build `native-postcleanup-current-04-registered/RESULTS.json`
remains binding-failed; the later tail supplies a separate successful proof,
without rewriting that failure. The old Worker `931b9e14…` app and its scoped
GUI evidence under `native-current-01/` remain independent: 27 rebuilt artifact
bytes differ despite equal fingerprints. That old GUI pass cannot qualify this
new Worker.

Fresh scoped native compatibility on the new pair passes. The actual CUA
observations and read-only `ps`/`lsof` snapshots are summarized in
`native-current-02-qualified/ACCEPTANCE-FACTS.json` (SHA
`ee64cd6f25790554a3cd3ab6ec20d2281587c0c9383920992c9db2347e1a6a11`):

- Parquet Preview reads 0–49 of 6000; aggregate returns 6000 / 10000000 /
  10005999, with the actual executed plan and 257 observations on six operators.
  A held Run cancels, a subsequent count returns 6000, and `DELETE FROM data`
  fails with the observed `queryPlanningFailed (sql)` details.
- ORC returns count/SUM(id) 4/10; Avro Deflate returns count/SUM(id)/
  SUM(nested.n) 3/6/−6. Delta version 9 replays checkpoint base 8 plus one
  JSON tail, retaining two active files; its sidecar shows 2 rows, one batch,
  22 pages and the actual `50 41 52 31` captured header.
- Iceberg explicitly selects `00003.controls.metadata.json`, preserving
  Snapshot ID 9007199254740993 and all three bounded Raw windows; the middle
  window remains labelled captured hex. This is selected-JSON compatibility,
  not Complete metadata or row admission.
- System, light and dark modes, including a measured 400×270-point window,
  pass the scoped visual check. Raw content remains scrollable. Appearance is
  restored to System. A separate disposable ORC copy rejects reads from the
  stale Session both after mutation and after byte restoration; Open Latest
  creates a new revision and restores 4/10 query results.
- After File Tabs close, Run Results/Plan/Profile remain readable. Closing all
  File/Run references releases every data-file FD; the one remaining Workspace
  directory FD disappears when that root closes. The same Host and five Worker
  processes remain alive until normal Quit, then all six disappear. The original
  17 input files retain bytes, modes and mtimes.

The generic File > Open route attempted for the ORC copy returned Parquet's
`formatPluginOperationUnavailable`; Explorer's recognized ORC Open succeeded.
That observation is retained rather than attributed to this dependency change.
The scope does not repeat the prior pair's Delta Bytes navigation beyond 16384
and does not claim full Generate, distribution, remote or table-row acceptance.
Final fixed-source review/publication is separate from this executed evidence.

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

## Main synchronization after frozen acceptance

The later merge with main `aacf15be` preserves the frozen e44 compiler/artifact/
native evidence above at its original source. It also retains main's Paimon,
Hudi and DuckDB work. The combined root lock has 813 records (773 registry,
39 local, one Git), SHA `37c8d213971c0ba1ec838442b7e6cc7cf744a5336d69e26d7d471d0de2dbc5ba`.
Every identity/checksum from both parent locks is retained. Relative to frozen
Iceberg adoption, only main's three local packages `prisena-hudi`,
`prisena-plugin-hudi` and `prisena-paimon` are added; no external identity changes.
This merge adds no dependency policy exception. Original accepted ADR bodies
are unchanged. Document conflicts preserve both sets of scope/build entries and
main's current ADR numbering. The merged source still requires its own affected
checks before publication/merge; the frozen e44 results are not relabelled.
