# Iceberg application dependency selection — 2026-10-25

Current fixed-main compatibility is verified at code
`23d9eb6ceceae38e66c8d6f047940fd18044dad4` after merging mainca2114.
[The current verification](#mainca-synchronization-verification--2026-10-27)
binds all14 compiler obligations, release73-artifact/backend, saved pair,
11 confined cases and scoped native regression. The historical sections below
retain their own source identities. Complete/table row authority remains separate.

The subsequent synchronization with main `2e3697e8`, initially `ce45a741`,
now passes its own dependency compatibility gates at code source
`7c7d7f029ca9dd0dc3f2f49dac597c8d6c8691a1`, lock
`5d9093f80c7ff4a1d16cd29d69ec41b6cfbe7c952a1d566ce91bddbb30fc55db`.
It retains the exact identity/edge union of both parents:815 records including
main's already selected Paimon plugin/wire local packages, with no new external
identity. Cargo references are resolved within each parent's graph before
comparing edges; optional version qualification is not a distinct edge. The
[new7c section](#main2e-synchronization-verification--2026-10-27) records fresh
compiler, artifact, confined and scoped native evidence for the combined
shared descriptor/scratch/file-lease source. Earlier e44/8d evidence retains
its original source and is not relabelled.

Owner-accepted policy: [ADR-0212](../decisions/0212-adopt-inventoried-iceberg-core-and-provider.md).
Earlier post-synchronization dependency compatibility passes at code source `8d80a574773c062762c29448baac525a2a3a424a`
and lock `37c8d213971c0ba1ec838442b7e6cc7cf744a5336d69e26d7d471d0de2dbc5ba`.
The [post-synchronization section](#post-synchronization-verification--2026-10-26)
records its new automated/artifact/confined/native evidence. The frozen e44
paragraphs below retain their original source and are not relabelled as8d runs.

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


## Post-synchronization verification — 2026-10-26

Code source `8d80a574773c062762c29448baac525a2a3a424a` completes its own
application checks. `/tmp/prisena-731-main-merge-aacf15be` retains the original
commands, diagnostic streams, guard stops and exact successful-command
projections; a stopped round is not converted to an all-round pass.

| Gate | New8d evidence |
| --- | --- |
| Frontend/core/source checks | `light-01/RESULTS.json`: frontend build,2403 Bun tests, registrations/imports/marks and source/cohort pass. |
| Rust | `completed-command-projections/`: workspace1726 cases,0 failed,24 ignored; all-target strict Clippy; selected five-format Worker165 passed/22 ignored; selected strict, wire, Host graph and format pass. These select only actually completed commands from preserved partial rounds. |
| Complete Worker matrix | `matrix-07/RESULTS.json`: all84 original test/strict Cargo commands pass949.441s. The operational wrapper adds diagnostic JSON only and reclaims completed cache after success; no command/test/profile is omitted. |
| Frontend selection | `frontend-05/RESULTS.json`: all17 actual builds pass42.222s. |
| Closed independent harnesses | `harness-input-comparison/RESULTS.json` explicitly reuses the original e44 Null40/Deflate41 and54/60 artifact results through identical current382-package locked metadata, source/compiler inputs and445 preserved-byte bridges. Independent review passes; these are not new8d harness executions. |

New native preparation is `/tmp/prisena-731-native-8d-preparation-v3`.
`cohort-01` correctly refuses an actual reused OCF event. Its exact seven-file
package reset first preserves all bytes, without source/timestamp/profile
changes. `cohort-02` then actually rebuilds OCF (`fresh:false`) and completes
the113.510s ordinary release build, but stops before metadata at the16GiB disk
start guard. `cohort-03-tail/RESULTS.json` keeps that original failure and
projects only its successful stamp/build before actual lightweight metadata,
compiler-version and unchanged full checker execution. The new73-artifact/
fingerprint/backend proof SHA is
`93b48ff215efdc2ac6f88f70da3878c562db13c9480deea2050f8e0adc324814`.
Independent tail review reports no finding; no freshness bit is rewritten.

`app-01` completes the ordinary app build67.315s and independently preserves
the complete bundle, then stops at the pre-bin-event disk start guard.
`app-03-cached-bin-tail/RESULTS.json` (SHA
`1a939bebbb3018cfa545783f63b16c4623e9e9dae86b88bfc9684bbd6da06f76`)
binds the actual cached bin event to that same bundle and all73 unchanged
qualified artifacts. All572 actual compiler-artifact events are `fresh:true`;
the cached-only tail refuses any rebuild. Its lower2/1GiB headroom applies only
to observing the already-built binary; ordinary heavy builds retain16/8GiB.
The exact Worker→Iceberg→qualified OCF and SDK→Tokio chain SHA is
`1b28237c2292699c4d7c26bb90e7e5e8af44c71b35c285156d4cbbe8895ea660`.
The full bundle differs from e44, so a fresh GUI run was required even though
its Worker SHA is still `d59e25dd…`. New Host SHA is
`5fc7c84d542566e1f7cdfb055d4d23ac211c421ee236aace473fde55a281a0f9`.
Independent app-tail review reports no finding.

`/tmp/prisena-731-confined-newapp-8d80-01/RESULTS.json` (SHA
`01e541ffff552682ed7646b9eb2618c728a23d46c22d21f9fd980033309666c7`)
records11 actual tests against this saved application's Worker: Parquet7,
Delta checkpoint1, Iceberg2 and semantic conformance1. All four commands exit0,
using the actual selected-five-format test executable and its exact8d compiler
event; no Cargo/build is run by this check.

Fresh native facts are `native-01/ACCEPTANCE-FACTS-v2.json` (SHA
`b99ffde01ed1009a8180d03ceffd71ad7632a7a0d3b32f671689baf608e2dde3`):
ORC Preview1–4/query4/10; Avro three actual nested/Union rows/query3/6/−6;
Parquet6000/10000000/10005999, four real Plan phases and257 observations on six
operators; held Query cancellation, count recovery and actual write refusal;
DeltaV9/base8/two active files/eight checkpoint records/two members, with a
2-row/1-batch/22-page sidecar and actual Bytes offset20000 verified against65;
explicit Iceberg00003/Snapshot9007199254740993, all72 Properties across three
windows and Raw0/8192-hex/16384-UTF8. A separate disposable ORC source fails
`sourceChanged (revision)` after mutation and after byte restoration; retained
metadata stays readable and Open Latest gives a distinct revision/query4/10.
System/light/dark and measured400×270 Raw scrolling pass; System is restored.
The first front-window resize returned66×20 and did not resize the visible
main window; it is preserved as a non-pass. Its small-window type was not
identified. The exact-title main-window retry measures400×270. The v2 facts
only remove the initial unsupported tooltip identification; the first facts
file remains preserved.

After File close, Run3 still exposes its Results, executed Plan and Profile.
The five remaining source REG FDs belong to retained Run Sessions, separately
from the one Workspace DIR. Closing all Runs leaves only that DIR; closing the
Workspace reaches FD0 on the same Host93743 and five Workers. Normal Quit
ends all six. `native-02-parquet-preview/ACCEPTANCE-FACTS.json` records a separate
second startup of the same full bundle: Preview0–49 of6000, first trip ID10000000,
file-close FD0 on Host95918/Worker96517, then normal Quit ends both. The17
original inputs retain bytes/modes/inodes/mtimes across both cohorts.

These are dependency compatibility results only. They do not admit Iceberg
Complete source reads, Delta/Iceberg production rows, new source C/P/W, remote,
Generate or default-product promotion. Later row integration in#738 has separate
source, compilation, closed-Worker and native gates. Final publication review
binds this code source plus the documentation-only verification update.


## Main2e synchronization verification — 2026-10-27

All results in this section bind exact code source `7c7d7f029ca9dd0dc3f2f49dac597c8d6c8691a1`
and lock `5d9093f80c7ff4a1d16cd29d69ec41b6cfbe7c952a1d566ce91bddbb30fc55db`.
Later main `ca2114f02894a415b78155251204ad6a525d2e94` is not an ancestor
of this tested7c source and is not qualified by these results. The actual
compiler-obligation manifest is
`/tmp/prisena-731-native-7c-preparation-v1/COMPILER-RESULTS.COMPLETE.json`
(SHA `60f2c3bd731c2fed2bfef50c594a1b711112e80b733bcfdc01e18d2c3762b93e`).
Its14 obligations link only actual successful commands; original interrupted
rounds remain incomplete. In particular, Delta checked-data's89-test pass in
`delta-checked-data-01` and strict/metadata/compiler tail in
`delta-checked-data-tail-02` form a separately recorded composition; the first
round's whole result stays false.

| Gate | Exact7c executed evidence |
| --- | --- |
| Frontend, registration, imports, marks, source/cohort and Darwin metadata | `/tmp/prisena-731-main2e-7c-light01/RESULTS.json`: all12 checks pass, including frontend build and2405 Bun tests. |
| Rust workspace and selected five-format Worker | `/tmp/prisena-731-main2e-checks`: the successful workspace command in `rust-01` records1883 unit/doc passes,0 failures,28 ignored. `workspace-strict-05`, `selected-worker-tests-06` (166 passed/22 ignored), `selected-worker-strict-07`, `wire-01` and `light-tail-01` (Host graph and all frontend selections) pass. |
| Full Worker selection matrix | `matrix-01/RESULTS.json` passes the complete unchanged selection command in4361.713s, without a guard stop. |
| Four independent source/strict modes | `delta-default-01` passes43 tests and strict/metadata/compiler checks; the checked-data composition passes89 plus its remaining checks. `iceberg-null-01` and `iceberg-native-deflate-01` newly execute40/41 tests, both strict modes and full source/artifact/backend gates over54/60 actual artifacts. These are new7c executions, not reuse of e44 results. |

The new ordinary release-library source stamp/build, metadata/compiler and full
OCF checker pass in `cohort-01/RESULTS.json`: the206.495s build contains the real
OCF `fresh:false` event. The73-artifact proof SHA is
`166ad4c3dc7cea01861b2a91b62859d853a9209d73c545cb3865f8fab9307c05`.
Its actual feature signature matches8d; the proof still binds the new source,
compiler and artifact bytes. `app-01/RESULTS.json` (SHA
`e7a059a09d420f9e68f3c70b66cd97100bbeb224c665acc1ee8e56898a492c3f`)
passes the ordinary303.269s app build and subsequent cached Worker bin event.
`app-01/worker-chain.json` (SHA
`6625da422d120228694e1fb163ad05bac856a70d04b5f9ae4c6ac9b032a636d3`)
binds the preserved Worker through the actual bin fingerprint to Iceberg,
qualified OCF, SDK and Tokio; the cached bin event is not relabelled as a new
OCF rebuild. The complete new bundle is preserved at
`/private/tmp/prisena-731-native-7c-preparation-v1/app-01/preserved-new7c/Prisena.app`,
Host SHA `3db6a112406f96bee9593c9ac16984c2b93635b3e2ecdcb138893fda15e2e677`,
Worker SHA `59f47251c2d79dfbba90027b5abea82f412e4c71ca22e9745c15506cd8df8998`.

`/tmp/prisena-731-confined-new7c-preparation-v1/run-01/RESULTS.json` (SHA
`47bb18496386aa98c2b443fa6192e8c97ea82fa14174f3aaf306264920c550fb`)
passes11 tests in34.55s:10 actual confined spawned cases (Parquet7, Delta
checkpoint1, Iceberg selected-JSON2) plus one in-process semantic-conformance
companion. All22 exact list/test commands pass against the actual current
selected-five-format test artifact, SHA `7c38dba58ee803416076cbe9b757141dcc700d8d0b53beb76be7685122528266`.
The test executable and Saved Worker are independently cloned, with distinct
inodes and identical bytes, so the concurrently open GUI's Worker path is not
used. All source,1463 historical protection,28 current binding and five Saved
bundle-file guards pass before/after; no isolated Worker remains. This check
runs no Cargo and controls no GUI process.

Fresh native observations on that Saved pair are in
`/tmp/prisena-731-native-7c-preparation-v1/native-01/ACCEPTANCE-FACTS.json` (SHA
`7c28ceb25bc9d88af735a04c656babe89582f1cb28fff84c5448f8a3fa890062`):

- ORC inspection shows4 rows/two stripes and SQL count/SUM(id)4/10. Avro
  Deflate inspection shows three declared records/two blocks, and SQL
  count/SUM(id)/SUM(nested.n) returns3/6/−6. ORC’s executed Plan and both
  Profiles were opened. Avro’s Plan control reports four retained phases; its
  Plan page was not opened. Avro Sample rows were not observed in this initial round; a
  separate same-bundle supplement is recorded below.
- Parquet Preview shows0–49 of6000,13/13 columns and first trip ID10000000.
  SQL returns6000/10000000/10005999, with the executed Plan and257 Profile
  observations on six operators. `DELETE FROM data` fails read-only planning;
  a held Query cancels without kept Results and a subsequent count returns6000.
- DeltaV9/base8 retains two active files, eight checkpoint actions and two
  checkpoint members. Its real sidecar has two rows/one batch/22 pages; captured
  Bytes offset20000 is65 hex/101 decimal. Iceberg explicitly selects00003,
  preserves Snapshot9007199254740993, all72 Properties across three windows,
  and Raw0–8192 UTF-8/8192–16384 hex/16384–16988 UTF-8.
- A disposable ORC mutation fails with `sourceChanged (revision)`; after bytes
  are restored, Open Latest yields a new revision and query4/10. System/light/
  dark and an exact-title measured400×270 main window are observed, ending in
  System. The initial66×20 auxiliary-window resize is not counted as the main
  window check. Minimum-window Raw scrolling was not observed in this round.
- All seven File Tabs close while retained Run Results/Profile remain readable.
  Closing all eight Runs releases source FDs across the same Host95794 and five
  Workers. All six have source-FD zero before normal Quit, then all six original
  PIDs are absent; no relaunch is used to claim cleanup.

The initial generic ORC Open refusal is preserved; the actual per-format Open
was used for inspection. That initial round excludes its two unobserved
supplements above; the later Avro supplement below is independent. Minimum Raw
scrolling, full native Generate and remote/distribution acceptance remain
outside this new7c evidence. It verifies
#731 dependency compatibility only: exact7c remains selected-JSON/production
None for table rows. Complete format capture, constructor/source C/P/W,
Delta/Iceberg logical Preview/SQL and later#738 admission retain their separate
implementation and verification gates. No old failed/partial result is rewritten.


### Separate Avro Sample rows supplement

The same Saved7c bundle is subsequently started again for the actual First rows
Inspection Document table. `native-01/AVRO-SAMPLE-SUPPLEMENT.json` (SHA
`194ec82e76e75f63dedf8d912bcf62feb2063a8714799c4c065603e9031dbb33`)
records window0–2 of3,15 columns, IDs1/2/3, Unicode `row-1 · 测试` and choice
values `choice-1`/20/`choice-3`. This is the Document's sample table; the Preview
Tool explicitly reports no rows on that page. Hiding that empty Tool through
its visible control leaves the real sample table observed at400×270. The
same Host24656/Worker25100 reach source-FD zero after File close, then both
PIDs disappear after normal Quit. The original7c28 facts and their two pending
entries remain unchanged; this separate record closes only the Avro Sample
rows supplement, not the minimum-window Raw-scroll observation.


## Mainca synchronization verification — 2026-10-27

These new results bind exact code `23d9eb6ceceae38e66c8d6f047940fd18044dad4`,
which merges fixed mainca2114 and matches the independently reviewed tree7fe3dcd1.
Its lock SHA remains `5d9093f80c7ff4a1d16cd29d69ec41b6cfbe7c952a1d566ce91bddbb30fc55db`:
815 packages,774 external identities and3309 dependency entries. Historical
7c/8d/e44 results remain bound to their own source and artifacts.

The actual fourteen-obligation composition is
`/private/tmp/prisena-731-23d9-fourteen-compiler-composition-v1/QUALIFIED-RECORD.json`
(SHA `1f0847c6648365481fb217bba1d9f2ea6ba39dd9f41dc4bbcd18d029e4a77a5d`).
It completes frontend build/2418 Bun tests, generation/import/marks/source gates,
1904 workspace passes/28 ignored,175 selected Worker passes/22 ignored, both
strict gates, wire/Host/frontend selection and the complete122-command Worker
matrix (one metadata,25 trees,48 test and48 strict commands). The independent
locked modes pass Delta default43/checked-data89 and Iceberg Null40/native
Deflate41, with strict and applicable54/60-artifact source/backend gates.
The composition preserves the original disk stops and the light wrapper's
byte-identical generated-file mtime failure. Missing read-only tail commands
are explicit separate executions; no timestamps or old whole-result flags
are rewritten. Ending Delta-default and Iceberg-Null archives were separately
saved and verified before changing same-target feature modes.

The current release73-artifact/backend result is
`/private/tmp/prisena-731-native-23d9-preparation-v1/cohort-02/RESULTS.json`
(SHA `34e2ce1d751c6dd95b9fd47b73ecd3a7e34dcfe0759a62aaeaa2e4037937975e`).
It includes an actual OCF `fresh:false` compiler event and the qualified feature
signature. The earlier cached-OCF attempt remains a refusal; exact task-owned
OCF cache reset and a new build supply the new event. The ordinary app result
`app-01/RESULTS.json` (SHA
`43816076761314b669268e06db79496bc11f57e018ad8e179862e34e6ad4d950`)
binds the saved bundled Worker through its actual bin fingerprint to qualified
Iceberg/OCF/SDK/Tokio, with all73 artifact bytes unchanged afterwards. The cached
bin event supplies only that byte-bound chain, not a fresh OCF claim. The saved
pair is `app-01/preserved-new23d9/Prisena.app`; Worker SHA is
`097d38d80d7318c916bd8a99ff855079334109284bacc5f1744a001b785c1155`.

Fresh confinement passes11 cases through22 actual list/run commands in
`/tmp/prisena-731-confined-23d9-preparation-v1/run-01/RESULTS.json`
(SHA `9cbbf998ea973e67b4bb1ba093dcf9953dff36cb7fb3338fc18976a8ed0479c7`).
Current test executable and Worker copies have independent inodes, source/
protection guards pass, no Cargo or GUI is controlled, and no confined Worker
remains afterwards.

The new paired native observations are
`/tmp/prisena-731-native-23d9-ui-01/FACTS.json`
(SHA `972c16da9da0f8276b1bbcdd8fcde077efb1a88cf760bcc357e8ee2b7048b106`):

- ORC shows4 rows/two stripes and SQL count/SUM(id)4/10. Avro shows three
  records/two Deflate blocks, SQL3/6/−6, and the Document Sample rows window0–2
  of3 with15 columns, Unicode and nested/union/null values. Profiles show
  ORC214 and Avro223 observations; four plan phases are retained. The Avro
  Preview Tool has no rows on that page; the Document contains the actual sample.
- Parquet Preview shows0–49 of6000,13 logical columns and first trip10000000.
  SQL returns6000/10000000/10005999, four plan phases/six operators/257
  observations. `DELETE FROM data` fails `queryPlanningFailed (sql)`; its full
  specific read-only error detail was not observed. A subsequent count returns
  6000. A metrics-off development hold Run reaches Running, cancels with no
  Results, and the same Session recovers to count6000.
- DeltaV9/base8 shows two active files/eight checkpoint actions/two members;
  its sidecar has two rows/one Row Group/12 chunks/22 pages/24 physical values.
  Bytes starts50 41 52 31 (PAR1), with selected byte0x50/80/P.
- Iceberg explicitly selects00002, preserving Snapshot9007199254740993 and
 71 Properties in windows0–31/32–63/64–70. Raw windows end8192/16384/16942.
  Separately selected00003 has windows0–8192 UTF-8/8192–16384 labelled
  continuous hex/16384–16988 UTF-8, with no Next at the final window.
- A dedicated disposable Parquet copy is appended by one byte. New data and
  metadata SQL both refuse `sourceChanged (revision)`; no surviving metadata
  Query is claimed. Retained File properties remain visible. Exact byte
  restoration followed by Open Latest changes revisionc6bb56a8438f71ce to
  d80edc8b24749cbe, and the new Session returns6000 rows. All17 original inputs
  retain their bytes, modes, inodes and mtimes.
- Light/dark and System restoration are observed. The exact-title main-window
  resize measures400×270 points; the initial front-window66×20 result is not
  counted. The bottom panel can be hidden, the secondary sidebar is temporarily
  unavailable, and the actual Raw document scrolls at minimum size.
- Closing every File/Run leaves zero fixture FDs on Host64818 and five Workers
  66095/68574/75416/89687/96167. Normal Quit ends all six without relaunch.

The generic Open File ORC attempt routes to Parquet and refuses
`formatPluginOperationUnavailable`; the explicit ORC target succeeds. This
known observation is preserved and is not a generic-Open pass. These checks
qualify dependency compatibility only. Iceberg Complete source, Delta/Iceberg
production rows, constructor/source C/P/W, remote/catalog, Generate and default
product promotion retain their separate gates in#734/#736/#738. Final review
must bind this code source and the documentation-only update; no later source
is qualified by implication.


## Historical ordinary-enabled integration note from Rows fd7d3d04

Current integration note: this merge combines ordinary-enabled but UNCOMPILED_UNRUN
Delta/Iceberg sources from ae0facec with dependency/main source7c. The format
C/bootstrap/P-C/W/ABI/closed-Worker/ordinary/native gates remain separate and
pending. All completed e44/8d evidence below retains its original code/app pair;
it is not rewritten as7c or current-merge acceptance.
