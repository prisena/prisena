# Actual local LiveRead context and Snapshot component proof — 2026-10-24

## Source identity and scope

The first historical stage binds the merged-main base
`638aaf82f02272ad8699d262b3e25fe4d0d811c5` and the **then-uncommitted22-path
composition** below on `codex/local-context-main`. It invents no tested HEAD.
Its canonical source-map SHA-256 is
`38a5d491058d1f78bf35274f566d3fbcd23cde1d017992c8a86e2efcc5243d61`;
`source-binding.json` in that TMP evidence set records all22 hashes, which
matched historical Snapshot02. The table below remains that historical input;
fresh89f3befd/main586a724a results and new native pair are recorded separately
later in this document, without relabelling the earlier source/lock/artifacts.

The composition reuses17 actual-context sources from d811d691 on private
fa33a003, legally staged against2f33c38e, adds the6-line pure
`QueryPlanningOwner::control_bytes()` getter and4 test-only Snapshot files.
Only those4 candidates are formatted; subsequent minimal fixes affect2 of
them: the VarProvider map uses the actual DF-common HashMap type, registry
maps remain std HashMap, and an unused mut is removed. No quote, branch or
test assertion is weakened. No manifest, lock, core source, MSRV, provider or
ADR-0211 adoption occurs. Root lock SHA remains
`c0cfd276dd9de4e4e062323d6412d5c44bd2f2613361a031f99e7bd8e5b071c7`.

| Uncommitted source path | SHA-256 |
| --- | --- |
|`crates/prisena-default-worker/src/adapter.rs`|`96117591be842f52a828d6c785dec7ec161122b9f9d9c85518dfc7550e351120`|
|`crates/prisena-default-worker/src/host_query_tests.rs`|`21c244d3d561d5b22a1351d951de76f2ba0278168d49bd103ff722c57675c63e`|
|`crates/prisena-default-worker/src/host_query_tests/funded_source_fence_tests.rs`|`e3f6b62f42d31bdbb0700f1483df7fb8d96ba7bcd5078658d3149baf3a60b4b9`|
|`crates/prisena-default-worker/src/host_query_tests/generated_local_callback_tests.rs`|`6594b7f15c61d96262ac247fac7d9a416d2ab153ea16c32bd8f3f651da645cb7`|
|`crates/prisena-default-worker/src/host_query_tests/local_live_read_context_tests.rs`|`7949529e0d08a9c73bc5b5721dfbd0d17097b55460aaf6eaf16e02fef93b5968`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/allocation_trace.rs`|`5a965ba643acb54c2acd560c4896e209f9cb9d6e7adc2e7e16f895d32022b48b`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/config_census.rs`|`6b9932352e62c13d53aca0a5ce30bb96702a50e7d83346389be7c76e1c93849d`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/snapshot_clone_tests.rs`|`cbc4ab59c22a939159e141938346d779e7bf57258b0c460bb257817ffc569fdc`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/snapshot_quote.rs`|`4d1d95762f95712f5a5ad77eb048f00f53bfc6db524168d5f5d7944a60ce9bf1`|
|`crates/prisena-default-worker/src/lib.rs`|`e6e6fd57c868369fd8e4c8665821def16d39459f0760e60ba2f402403fdaf5fc`|
|`crates/prisena-default-worker/src/local_live_read.rs`|`dd6cce108fc96a0a3372438d132576f4362eb464641e17597e7d93e75afc0309`|
|`crates/prisena-default-worker/src/query_memory.rs`|`bc317dc268196a6c92ac1e7553aecf48d9959b1693472fa94fbc04812c0e54ca`|
|`crates/prisena-plugin-sdk/src/adapter.rs`|`7e92f05564a1b498757543bf4786f8bb6a3854e5959628c7c881697d80bf95c4`|
|`crates/prisena-plugin-sdk/src/query_funding.rs`|`825c572dd12f74f287cf1b8abe6442b62047948041573365cae2a2cdf4f4f7b5`|
|`plugins/formats/avro/native/src/declaration.generated.rs`|`b7a3c2e8fe198f82ca5056631d8fe568df20a336cc4449fb64fa3ca3f3450db4`|
|`plugins/formats/csv/native/src/declaration.generated.rs`|`b0306fcda3197628e56c3ba68a407713c922c5821c4a48b052cc3226cb5cd5a0`|
|`plugins/formats/csv/native/src/lib.rs`|`9b7de56b69f0d5e700a14e7138b5eb17a261fb875527982a296b523a483be36d`|
|`plugins/formats/delta/native/src/declaration.generated.rs`|`7b7c381052bf1f428da6603433e499df6ea2b9142a61fddcaaed3bd6ebf27642`|
|`plugins/formats/orc/native/src/declaration.generated.rs`|`ac2ae01d5d111f128f63590087055f7d2c1214eb35b8fb88a45d2c35e4f8c86f`|
|`plugins/formats/parquet/native/src/declaration.generated.rs`|`fff9691334b3e9037affbec950a983f45eaa992ef05f84e849dabfcf70179503`|
|`scripts/format-plugins.ts`|`2eb7abd7aeedf73e077568c3a39d1e98cdc613597299f67ad774d761c1d31669`|
|`tests/format-plugins-generator.test.ts`|`7bfcb32e332505441321125989e3e77cffa6ac59435e2a18e7ec2b0d162efff4`|

## Implemented optional mechanism

One combined compiled profile carries the finite runtime resource core and
typed engine options. Assembly validates it once outside runtime/account locks
and caches it in selected declaration values; the engine-free runtime sees only
the cached core. Current production adapters all remain None.

For an opted test Job, the blocking caller verifies its actual runtime-minted
Job/Worker/epoch/core identity, creates one finite pool/Session/task Arc/runtime
and lends those exact resources through the synchronous generated callback
outside block_on. Local spill is disabled and recursive CTEs remain disabled.
The private Query/Local account choice reuses the existing transaction; it
creates no second allowance or Query settings/cohort/evidence flow. The central
caller drops context owners and joins the real runtime before account retirement.
Native producer stop/drain/final Required validation and original P/W/value/error
last-alias ownership remain separate obligations. ADR-0206 remains Proposed.

## First real Snapshot component execution

Snapshot01 exits101 at compilation: E0631 exposes a std/DF-common map type
mismatch. No test runs; this is not a semantic RED or a passed experiment.
The original diagnostic/source record and the exact2-file repair are retained.
Snapshot02 runs the same selected component suite on the repaired frozen source:
**18 passed,0 failed,0 ignored**, exit0; source, lock and both prior native pairs
remain unchanged.

Exact executed command, from WT5's ordinary existing target with jobs1:

```sh
cargo +1.98.1 test -p prisena-default-worker --lib --locked --offline -j 1 \
  --no-default-features --features plugin-parquet,query \
  --message-format=json-render-diagnostics snapshot_clone_candidate \
  -- --test-threads=1 --nocapture
```

The actual central Host-created Local context is used; no replacement Session,
rule list, task or pool is introduced. Direct clone/mark/Box probes use an empty
logical-plan fixture only to isolate that component. The cold and warm **clone** each
request25,037 bytes across354 requests. Fresh mark AliasGenerator24 plus
DataFrame state Box1,840 bring the named component to exactly26,901 bytes.
One-less original P and one-less remaining actual pool refuse before cloning;
the component executor's refused region constructs no payment Arc/plan fixture.
The separate real read_table witness uses a one-field EmptyTable on that same
actual context and requests28,042 bytes; its additional TableScan/schema work
is not compared to the Snapshot-only quote or accepted as native Delta rows.

A synthetic owning-error experiment retains the original27,396-byte reservation
through two Shared aliases. On the final alias, the observed DataFrame Box and
fresh AliasGenerator deallocate before the tail observes that original payment
still held; it then refunds and the real account retires at zero. This proves
that component's tested ownership mechanism, not a native failure DTO transfer.

The tested central context has VarProviders=None. It does not prove the Some
branch, arbitrary hash maps/tombstone histories or full Preview budget. Separate
tests exercise selected insert-only maps, rich TableOptions and refusal/counter-
example cases; their fixtures do not authenticate arbitrary mutable contexts.
The component still carries its constructor/artifact/std/layout/map-history
requirements. Main includes only the test-only partial SnapshotComponentQuote
with4 required evidence items. No complete Preview planning/physical/working/
frame/error budget or admission is supplied or enabled; no production profile
or Delta/Iceberg row authority follows.

## Actual compiler/artifact cohort

Rust1.98.1 is commit `48a229ceaefd4985c50990b14116b6d856af0985`, native host
`aarch64-apple-darwin`, LLVM22.1.8. Snapshot02 records417 actual Cargo
compiler-artifact events and selects27 units with emitted-file hashes, target,
profile, freshness and actual features. DataFusion55.1.0/Arrow59.3.0 stay on the
legal locked graph. The actual Tokio1.53.1 unit has **no parking_lot** feature;
DF-common55.1.0 has **no backtrace** feature. Those observations do not qualify
other feature units, a std source inventory, Complete cohort or production total.

## Current focused gates and preserved selection failure

`FINAL-focused.json` records10 completed exit-zero gates on the same22-path
identity. The first SDK command incorrectly asks for its nonexistent query
feature and exits101 before compilation. That attempt is preserved; only its
argv is corrected, then the remaining9 gates resume without a source change.

| Current gate | Observed result |
| --- | --- |
| Worker plugin-parquet,query library |86 passed/16 existing ignored; includes the18 component tests|
| SDK |127 passed|
| Worker plugin-csv, no Query |35 passed/7 existing ignored|
| Actual generated callbacks, plugin-parquet,plugin-csv,query |2 passed|
| SDK and selected Worker all-targets strict |2 exit-zero gates|
| Generated registration and generator tests |check passes;13 tests pass|
| Format and diff |2 exit-zero gates|

All completed records retain source equality and both old native-pair identities.
The older b6/fa33/d811 focused and9f composed results remain historical evidence;
they are not relabelled as this new-main run. The earlier preparation outline is
also historical: its then-unexecuted status is not rewritten retroactively.

## Historical subsequent complete standard batch

After historical Snapshot02 and focused10, the original
`/tmp/prisena-local-context-main/standard-01/RESULTS.json` records **all13 gates
passing** on that638+22-path source and its two prior native pairs. Every record
has exit0/source-and-pair equality. This earlier follow-up does not supply the
fresh89f current-parent standard batch or rename/rerun Snapshot02.

| Subsequent standard cohort | Actual result |
| --- | --- |
| Workspace |1,526 passed/0 failed/24 existing ignored across61 suites;118.754s|
| Workspace all-targets strict |exit0;19.130s|
| All22 Worker selections and strict checks |exit0;505.134s|
| Host graph, registration, wire, imports, frontend selection |all5 gates exit0|
| Frontend tests/build, marks, format, diff |all5 gates exit0;frontend2,395 tests|

The default Worker selects the lifecycle-test-adapter; the workspace count does
not cover Snapshot18 or the8 actual-context cases. They require explicit
plugin-parquet,query and are covered by the focused86/16 unit; the selection
matrix also reports its own explicit units. Do not add those tests to the
workspace total. Source hashes, locked graph and the old pairs remain equal.

## Fresh current-parent89f verification

Source `89f3befdefa17cd09898cc2e8b2a583996d622c2` is on actual merged
`586a724a7bebbd12e0ac897b853d2388bc0f1411`. All4 Snapshot files and21 of22
original mechanism paths match6cfa; the Host-test parent incorporates Iceberg
and its generated wrapper adds the23rd executed source. The authoritative23
map below has canonical SHA `9f88f4440dffb2ac0a1144581738918d7c48d472a40131daeb3ebc455efcc586`; the full7475 source guard is
unchanged. Root a42 lock has693packages:660registry,1pinned Git vault source,
32locals. No core/provider/MSRV/ADR-0211 application adoption is included.

Fresh Snapshot01 passes18/0/0 in50.529s, with419 actual compiler-artifact events,
27units/53files. Tokio lacks parking_lot and DF-common lacks backtrace in that
specific unit. Clone25,037+mark24+StateBox1,840=26,901; full read_table28,042
remains a separate partial observation. All53 historical Snapshot02 artifacts
were preserved before legitimate rebuilding. Fresh focused10 and exact paired
Parquet7/Delta1/Iceberg2 plus separate operation conformance1 pass.

Current89f standard13 then passes: workspace1556/0failed/24existingignored/
65suites227.735s, strict68.227s, full26Worker matrix629.383s, Hostgraph,
registration12,wire98+2,imports,15frontend selections,Bun2398/0 across208files,
build,marks114,format/diff. All13 records have exit0 and equal source/pair
guards. Matrix minimum free is11721265152bytes; it was never interrupted or
disk-stopped. The final RESULTS SHA is
`1b768841c10ec9b3fca6d7cc4c93e0c2df3ad6d3b3d94f30f410eecb49970f6b`;
`sequential-batch.json` independently has all4stages complete/pass. The retained
historical638/22-path standard table above is not assigned this new identity.

The fresh227.370s ordinary five-format pair and its actual native compatibility,
retained Runs/source-FD/normal-Quit observations are in the
[separate native proof](local-live-read-context-native-compatibility-20261024.md).
All production profiles remain None; Some-profile/complete-budget/native-row
admission and independent final publication review remain separate. Evidence
is under `/tmp/prisena-local-context-main719/`, including
`source-binding-89f.json`, `snapshot-01`, `focused-01`, `paired-01`,
`standard-01` and `native/acceptance-facts-89f.json`.

| Executed current source path | SHA-256 |
| --- | --- |
|`crates/prisena-default-worker/src/adapter.rs`|`96117591be842f52a828d6c785dec7ec161122b9f9d9c85518dfc7550e351120`|
|`crates/prisena-default-worker/src/host_query_tests.rs`|`2e24701e1dc914757f79abaf8d22cd72e7358406554548564d17d182069c859b`|
|`crates/prisena-default-worker/src/host_query_tests/funded_source_fence_tests.rs`|`e3f6b62f42d31bdbb0700f1483df7fb8d96ba7bcd5078658d3149baf3a60b4b9`|
|`crates/prisena-default-worker/src/host_query_tests/generated_local_callback_tests.rs`|`6594b7f15c61d96262ac247fac7d9a416d2ab153ea16c32bd8f3f651da645cb7`|
|`crates/prisena-default-worker/src/host_query_tests/local_live_read_context_tests.rs`|`7949529e0d08a9c73bc5b5721dfbd0d17097b55460aaf6eaf16e02fef93b5968`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/allocation_trace.rs`|`5a965ba643acb54c2acd560c4896e209f9cb9d6e7adc2e7e16f895d32022b48b`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/config_census.rs`|`6b9932352e62c13d53aca0a5ce30bb96702a50e7d83346389be7c76e1c93849d`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/snapshot_clone_tests.rs`|`cbc4ab59c22a939159e141938346d779e7bf57258b0c460bb257817ffc569fdc`|
|`crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/snapshot_quote.rs`|`4d1d95762f95712f5a5ad77eb048f00f53bfc6db524168d5f5d7944a60ce9bf1`|
|`crates/prisena-default-worker/src/lib.rs`|`e6e6fd57c868369fd8e4c8665821def16d39459f0760e60ba2f402403fdaf5fc`|
|`crates/prisena-default-worker/src/local_live_read.rs`|`dd6cce108fc96a0a3372438d132576f4362eb464641e17597e7d93e75afc0309`|
|`crates/prisena-default-worker/src/query_memory.rs`|`bc317dc268196a6c92ac1e7553aecf48d9959b1693472fa94fbc04812c0e54ca`|
|`crates/prisena-plugin-sdk/src/adapter.rs`|`7e92f05564a1b498757543bf4786f8bb6a3854e5959628c7c881697d80bf95c4`|
|`crates/prisena-plugin-sdk/src/query_funding.rs`|`825c572dd12f74f287cf1b8abe6442b62047948041573365cae2a2cdf4f4f7b5`|
|`plugins/formats/avro/native/src/declaration.generated.rs`|`b7a3c2e8fe198f82ca5056631d8fe568df20a336cc4449fb64fa3ca3f3450db4`|
|`plugins/formats/csv/native/src/declaration.generated.rs`|`b0306fcda3197628e56c3ba68a407713c922c5821c4a48b052cc3226cb5cd5a0`|
|`plugins/formats/csv/native/src/lib.rs`|`9b7de56b69f0d5e700a14e7138b5eb17a261fb875527982a296b523a483be36d`|
|`plugins/formats/delta/native/src/declaration.generated.rs`|`7b7c381052bf1f428da6603433e499df6ea2b9142a61fddcaaed3bd6ebf27642`|
|`plugins/formats/iceberg/native/src/declaration.generated.rs`|`ed8aca87106f875474b04f49c8f25cda98894bc685d43a542b3aa951b90df011`|
|`plugins/formats/orc/native/src/declaration.generated.rs`|`ac2ae01d5d111f128f63590087055f7d2c1214eb35b8fb88a45d2c35e4f8c86f`|
|`plugins/formats/parquet/native/src/declaration.generated.rs`|`fff9691334b3e9037affbec950a983f45eaa992ef05f84e849dabfcf70179503`|
|`scripts/format-plugins.ts`|`2eb7abd7aeedf73e077568c3a39d1e98cdc613597299f67ad774d761c1d31669`|
|`tests/format-plugins-generator.test.ts`|`7bfcb32e332505441321125989e3e77cffa6ac59435e2a18e7ec2b0d162efff4`|

## Remaining production admission gates and historical evidence identities

Fresh89f local-context pair, confined filters and five-format existing-caller
native regression/retained-Run/source-FD/normal-Quit observations are recorded
above. Current-parent13 standards pass; independent final review/merge remain separate.
All production adapters remain None and ADR-0206 stays Proposed. Partial
Snapshot tests supply no complete Preview budget/admission or Some production
profile; Delta/Iceberg rows remain unadmitted. Later ADR-0211 approval does not
retroactively adopt a graph into either the recorded c0 or a42 test units.

The historical evidence table below belongs to `/tmp/prisena-local-context-main/`;
its hashes retain their original records and are not fresh89f gate identities:

| Record | SHA-256 |
| --- | --- |
|`docs-candidate/source-binding.json`|`577eb1d6d48b836a3ad4ae95ca27736455436aca425d5a45a7760c274f9f47bb`|
|`application.json`|`eac1c741455960715edc014988dae3384b5128833200b4f5874abf35c8fbae7b`|
|`snapshot-01/RESULTS.json`|`195087ee4cbad670c55b951990918f756f48989c4453d80618fa201f757c29f8`|
|`snapshot-type-repair-01/changes.json`|`4e65add8ef85a38607638b78eef85743bf80a5aa65111baaab1b0f559a0fbc0e`|
|`snapshot-02/RESULTS.json`|`b795a862abb91228d31150279ea3cf6f231d698605e4a33c012788e09853c733`|
|`snapshot-02/source-before.json` and `source-after.json`|`ac4b5033b4b30d2c664dad63b4ec92c4b0329571934a002193349f841f38dbfb`|
|`snapshot-02/selected-artifact-identities.json`|`a75c37af838fcf9e734fc2e8eb4436dd15c73599ae941d25ffb3d6490bba6a98`|
|`FINAL-focused.json`|`23d0eccc15b4916d8037afd8b7ee9868c637231e39b6961f578c27ac8b275fc1`|
|`focused-01/RESULTS.json`|`be799585258d630fd75e2c55e594f2cbbdcb4386137026868b4d10ab4545902e`|
|`focused-02-resume/RESULTS.json`|`ed163a169c3fa0338ec298750fd82bf3015c105be7c95dd829cd5d4ef2683342`|
|`standard-01/RESULTS.json`|`bee96867ae9966fbff9509e24c40b449e5b96d8b2174978c2630201c6aa81a0c`|
|`docs-candidate/standard-follow-up.json`|`bb29439f7558a7d8e30b705db8b21c40b59973fc6588862f6500a9b8a77d3f23`|
