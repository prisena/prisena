# Delta dependency and SDK adoption verification

## Scope and current status

This intermediate slice implements the owner-approved ADR-0209/0211 dependency,
Rust-floor and SDK policies on merged main `bdb306d2` (#723). It selects the exact
inventoried deltalake-core 1.1.2, defaults disabled, datafusion/rustls, through the
root patch. The current metadata adapter does not invoke that provider. Delta
remains Open+MetadataPreview; all six production local profiles remain None.
Local table Preview/SQL and the wider migration are still required work.

The tested toolchain stays 1.98.1; ten affected engine-dependent manifests now
declare 1.95. Original core manifests/licenses/inventory/patch and the public
multipart regression retain their bytes. Both accepted ADR files retain their
approved bytes. Historical native acceptance remains at its original sources.

## Controlled resolution and independent audit

The actual controlled Cargo resolution starts with the 693-package root lock
`a42be15b35ed40cf1578a81906c35c58f9a55a38daaca8ba5e6425d06a04f6b0`.
The new lock is
`2773662fe18c27a290b39abe7ff818d8778d4ba5333048079c39e6cb7ce7c3e1`:
751 packages, 717 registry, 33 local and one Git. Only the approved
alloc-stdlib 0.2.4→0.2.2 replaces an old registry identity; the other 659,
all 32 old local identities and the vault Git identity survive exactly.
There are 58 added registry identities (including that replacement), plus local
core. The independent audit resolves exact identities before comparing all
293 added/three removed edges; 15 other parents only change dependency-string
disambiguation. New registry checksums match cached official index records.
TLS/platform/cloud build edges grant no source or network authority.

## Initial actual checks

Four sequential locked/offline 1.98.1 commands pass at the frozen formatted
17-path manifest/SDK candidate plus the two approved ADRs and new lock:

| Command scope | Result | Seconds |
| --- | --- | ---: |
| Native Delta check | pass; 466 compiler-artifact events | 224.584 |
| Worker Delta+Query check | pass; 468 events | 1.022 |
| Existing SDK backend tests | 128 passed, zero failed/ignored; 356 events | 202.453 |
| SDK+Delta backend tests | SDK 128 and Delta 30 passed, zero failed/ignored; 454 events | 457.337 |

The actual SDK units select Tokio without parking_lot and with parking_lot,
respectively. Table-read controls request/peak 424/424 bytes in the former and
280/280 in the latter; their native-lock contributions are 192 and 64 bytes.
Both retain exact/one-less refusal, zero-allocation quote and last-owner tests.
This is a selected-source control-layout witness, not a whole-provider or RSS
budget. Unknown layouts still refuse before constructors.

Both actual serde_json units select default/indexmap/preserve_order/std, with
raw_value, unbounded_depth and arbitrary_precision off. Both DF-common units
have backtrace off. Compiler messages, executed test-artifact paths and copied
artifact hashes are preserved separately for each round. Broader workspace,
Complete and native units require their own checks.

Eight warnings in untouched upstream core, the proc-macro-error2 future-
incompatibility note and SDK test linker __eh_frame warnings are retained.
Passing these commands is not a claim that all dependencies are warning-free
or that the separate strict gates have run.

The unchanged source inventory verifier passes. The old P1 cohort verifier
actually refuses because it requires the three protobuf helpers to be absent
from the application lock. The narrow adaptation requires all three helpers
in the proof and preserves exact versions/sources/checksums whether shared or
proof-only. Its six stdlib unit tests and canonical core/source/cohort checks
pass. Offline full metadata first refuses missing jni 0.22.4; a normal locked
cache fetch completes, then the same offline command passes. No lock/source
change is assigned to that cache operation.

Initial compile input bytes are retained in a hash inventory. For first
publication ad5754d, subsequent changes affect only ten owning documents and
the Python cohort verifier; its compiled Rust, manifest, lock and ADR bytes
remain equal to compile-01. Each initial command preserves all tracked/untracked
source bytes and six
historical native-pair locations. No flags, profile or target-directory
workaround is used.

## Independent review correction and fresh SDK checks

The fixed ad5754d preflight reports one Spec P2: the public prior quote mapped
its refusal into an allocated DataFusion error String before original P. The
Standards review also reports one nonblocking P3 duplicated-layout heuristic.
A genuine compiler regression at unchanged production requires the public
function pointer to return `Result<usize, FundingError>` and fails E0308,
exit 101 in 9.513s. No original allocator or budget assertion is removed.

The in-flight standard-01 workspace command is explicitly interrupted for
this source repair: SIGINT to the exact owned Cargo group, exit -2 after
319.205s, 405 compiler-artifact events, no test summary. It is not a pass.
Source and all six native-pair guards stay equal; the disk guard did not stop it.

The two-file repair returns the static FundingError from the public getter and
shares one private pure component calculation with actual reservations. Its
existing exact-boundary test now checks the public result type and measures
zero quote allocation before planning admission, with pool.reserved()==0.
Unknown native layouts remain allocation-free refusals in the selector.

Fresh locked/offline compile-02 passes standalone SDK 128 tests in 8.090s
(356 compiler-artifact events) and SDK+Delta 128+30 tests in 12.101s (454
events), zero failed or ignored. The actual test durations are 0.67s and
0.69s/0.10s respectively; command wall times include compilation. All
execution-time source and six pair guards pass. New artifacts and the final
source binding remain separate from the original compile-01 witnesses.
Those repairs required fresh standard verification; the b454be9d results
below and the later source-bound completion record retain that sequence.

## Full workspace and matrix attempts

Frozen b454be9d passes the complete workspace: 1,569 passed, zero failed,
24 existing ignored across 65 summaries in 479.413s (730 compiler-artifact
events). Its all-target warnings-denied workspace Clippy passes in 251.853s
(802 events). These actual results are retained independently of later matrix
attempts; they are not rerun or relabelled after a cache cleanup.

Matrix attempts standard-02/03/04 are incomplete disk-guard interruptions,
exit -2 after 772.417/417.927/187.377s. All source/six-pair guards pass; none is
a full matrix success. A new verbose read-only debug-map investigation added
2.73 GB and contributed to the second interruption; its original data was
subsequently losslessly compressed with decompressed hashes checked.
Idle generated-cache cleanup preserves source, native pairs and named artifact
proofs; flags, profiles, target directories and cache keys never change.
The later exact 16 GiB primary object cleanup additionally excludes complete
flat N_OSO references, protected artifacts and historical object names, with
independent review and full hash/stat/age/type/ignore/lsof gates. All 569 image
aliases, 176 protected files and both source checkouts rehash unchanged.
Cache management supplies no application acceptance.

With enough disk, standard-05 reaches a genuine single failure after 634.313s,
exit 101, minimum free 13.38 GB and no disk interruption. The failing all-plugin
Query+Generate unit has 141 passed/one failed/22 existing ignored. All actual
source and six-pair guards pass; the full matrix remains incomplete.

## Generated callback test delivery synchronization

The original b454be9d failure is `snapshot.progress.phase == None` at test
line 386, expected `generated-callback-contract`. It is not a failure-subject
loss: that separate original error assertion remains unchanged. The old exact
test passes ten isolated runs; the original full parallel executable actually
fails again in 5.414s. A smaller Host-test subset fails on iteration three in
5.538s (115 passed/one failed/21 ignored, 27 filtered) after three green rounds.
The old executable is preserved before its legitimate rebuild.

Independent source review confirms the documented asynchronous boundary:
report_progress updates the Worker record and notifies its channel task;
a separate channel sender and Host reader publish the Host's cached snapshot.
The producer's entered Release/Acquire flag is not a delivery barrier for that
Host cache. Probe round one actually observes entered=true, Host Running,
progress=None and failure=None, followed by receipt of the precise phase.
Five instrumented full parallel rounds pass 142 tests each; they are diagnostic
runs, separately identified from the final no-probe source.

Only the test now waits for the Host-observed exact phase before Cancel. It
retains the entered Acquire loop and the same original ten-second deadline,
fails on unexpected early termination, and preserves every original phase,
identity, pointer, result/error, original-cancel, account and last-owner check.
No timeout is increased, test serialization imposed or production behavior
changed. Temporary tagged logs are removed. Independent source review reports
zero findings for this narrow synchronization correction.

The final no-probe full parallel all-plugin unit passes 142/0 failed/22 existing
ignored in 12.109s command wall time (5.39s tests, 504 artifacts). The matching
all-target strict command passes in 145.068s (521 artifacts). Five more direct
full parallel rounds each pass 142 tests with unchanged source/binary hashes.
These results do not turn the interrupted/failed full matrix into a pass.

Between b454be9d and46d4f28a, production Rust, manifests, locks and toolchain
inputs remain equal; that commit changes only this test and its verification
record. The earlier workspace
Worker units actually select default/lifecycle-test-adapter, excluding this
plugin-csv-gated test file. The preserved workspace/strict results remain at
b454be9d; the changed all-plugin test and strict unit are freshly verified.
The fresh complete 26-selection run is recorded next; these preceding
interrupted/failed attempts remain separate evidence.

## Completed standard suite with explicit source bindings

All thirteen standard obligations now have completed results. They were not all
rerun at one head: workspace tests and strict Clippy remain bound to b454be9d
(1,569 passed/24 existing ignored across65 summaries; 479.413s/251.853s).
The other eleven gates run at46d4f28a, including the full26-selection Worker
matrix in351.464s, Host graph, registration, wire, imports, frontend selection,
Bun2398/0 failed, build, marks, format and diff.

Only generated_local_callback_tests.rs and this verification record differ
between those commits. The actual older workspace Worker units select
`default,lifecycle-test-adapter`, excluding the changed plugin-csv test.
The changed all-plugin unit and strict checks have their own fresh results,
followed by the full matrix at46d4. Combined results preserve this source split;
none of the prior failed/interrupted matrix attempts is relabelled a pass.
All execution-time source and six native-pair guards remain equal.

## Current Snapshot, OCF and reader checks

At46d4, the five-format/core-unified Snapshot filter passes18 tests, zero failed
or ignored, in31.263s (502 compiler-artifact events). Its actual Worker test is
`prisena_default_worker-6d3fa4c115d0312a`, SHA-256
`411f64e4903e1212ce3a691f158353ebb5000747fa8e2a13265e8e1455f8ea6c`.
The current collection preserves53 files/27 units/977,986,848bytes from actual
compiler-event filenames; earlier106 Snapshot and58 SDK copies retain their
original hashes and source identities.

The exact Snapshot component quote is26,901bytes:25,037 clone +24 mark +1,840
SessionState Box in each cold/warm round. One-less logical-P and actual-pool
cases clone nothing; the owning error retains27,396bytes through watched
last-alias deallocations before zero. The wider actual read_table trace is
28,042bytes and is not purchased by this partial quote. The four explicit
RequiredEvidence conditions remain; no arbitrary Session/history, complete
provider P/W, production Some profile or row admission follows.

The deduplicated OCF matrix passes all20 test/strict commands at46d4: seven
legacy feature modes pass9 tests each, all-features41, Complete null38 and
native-deflate41, with zero failures/ignored. Reader9 also passes: ORC/Avro
inventories, synthetic Complete refusal controls, independent ArrowAvro26 and
its library/harness strict/format gates, and Avro compatibility20 plus strict.
Source and all six historical native-pair guards pass for each command.

## Seven actual supported Complete cohorts

At46d4, seven ordinary source-stamped accepting rounds complete under the
unchanged cohort checker. Each actual OCF unit is freshly rebuilt after its
byte-preserving pre-stamp mtime trigger. Same-round compiler events, explicit
fingerprints, metadata and actual artifact hashes bind the accepted closure;
reused dependencies remain labelled as reused.

| Actual round | Actual JSON features | Fresh behavior |
| --- | --- | --- |
| root-null | default,std |38 tests +strict |
| root-native | default,std |41 tests +strict |
| root-all | default,std |41 tests +strict |
| consumer-null | default,std |5 tests +strict +requested-Layout |
| consumer-native | default,std |6 tests +strict +requested-Layout |
| delta-unified-null | default,indexmap,preserve_order,std |build/cohort |
| delta-unified-native | default,indexmap,preserve_order,std |build/cohort |

All seven legally accept their exact cohorts. In particular, preserve_order in
the two Delta-unified units is accepted evidence, not a negative/refusal test.
Those two rounds supply no fresh whole-Delta semantic/Layout or native-app
execution. Across the accepted units,711 compiled dependency edges and182
unique artifact paths are bound; raw_value/arbitrary_precision/unbounded_depth
are absent and ArrowBuffer has no pool feature. Native-deflate rounds bind the
same prepass/final-reader flate2 artifact to zlib-rs0.6.6 rust-allocator/std;
linked miniz is not relabelled selected. This codec policy name is not native
application GUI acceptance.

Both consumers actually rerun all six required behavior commands across the
two policies. Requested-Layout probes retain zero violations,4096-byte detector
controls,64-byte first-lock witnesses and the six reserved-key error outputs;
original owning-error/source, paid alias-container and last-permit Drop checks
remain. Old behavior is not presented as newly executed. These are finite
Complete/source-artifact/backend results; they confer no official Iceberg
normalization/source authority, total Query P/W, native Some profile or rows.

## Fresh independent core checks

At source46d4f28a, all six independent core commands complete with source and
six native-pair guards equal at each execution. The commands explicitly use
+1.98.1; harness artifacts report ordinary debug-info2 in their separate
checks/target. The declared minimum1.95 is not an actual tested toolchain in
this record.

| Actual command | Result | Seconds | Compiler-artifact events |
| --- | --- | ---: | ---: |
| default tests |43 passed/0 failed/0 ignored |583.381 |411 |
| default all-target strict |pass |238.697 |417 |
| checked-data tests |82 passed/0 failed/0 ignored |391.802 |460 |
| checked-data all-target strict |pass |126.640 |474 |
| harness format |pass |1.011 |0 |
| inventory-derived source format |pass |1.008 |0 |

All7,480 source-map entries retain their bytes/symlink identities. The root
lock remains2773662f; the independent checks lock remains
`599e994732d1c5aa37c83711a64c23ccf42c6cbaab3c7bed251cf88199541a66`.
Original vendor manifests/lock, source inventory/patch and tested-toolchain
inputs are unchanged. Canonical source/cohort results remain separately bound
to prerequisite-02, with their relevant verifier/inventory/manifest/lock inputs
still equal. No source rewrite, dependency re-resolution or profile workaround
is assigned to these fresh runs.

Untouched upstream unused/deprecated warnings, the proc-macro-error2 future-
compatibility notice and test-linker diagnostics remain in raw stderr. Passing
the strict harness commands is not a claim that every dependency is warning-
free. The actual checked-data trace still reports public Layout gate=false and
kernel Scalar alignment16; the earlier global <=8 formulas remain unsupported.
These finite independent-source tests provide no total native constructor/P/W
budget, production Some profile, official Iceberg authority or table rows.

## New paired app and actual release units

At46d4f28a, ordinary `bun run app:build --debug --bundles app` completes in
2451.825s with a debug Host and release Worker, pinned1.98.1 and unchanged
profiles/targets/flags. Selection is Parquet/ORC/Avro/Delta/Iceberg, Query,
existing Parquet Generate and development controls. It remains a development
selection, not default-product promotion.

| Bundled binary | Bytes | SHA-256 |
| --- | ---: | --- |
| prisena |101,525,608 |`3098c1458210b8d7900f828b2d82a1f3c6ee2cb0e4ff65bbef2650ff4dd7fa61` |
| prisena-default-worker |169,812,768 |`ee86368cb618784a87df3213f6e567968ec511df14e6568ab8f7ab403bb0e251` |

The Worker is bound by full size/SHA to its actual release executable and
unique fingerprint, not by a hard-link assumption. Nine root/SDK/Delta→core
runtime paths bind eight actual units and46 hashed evidence files. Tokio1.53.1
has parking_lot/process/signal; serde_json1.0.151 has default/indexmap/
preserve_order/std, with raw_value/unbounded_depth/arbitrary_precision absent;
DF-common55.1 has backtrace absent. The actual release SDK unit is `[remote]`.
Historical standalone SDK allocator tests have `[]` and Delta-unified SDK tests
have `[test-support]`; their measurements are not relabelled as native `[remote]`
allocator/Layout acceptance. The native unit audit establishes feature identity
for these paths, while actual allocation and Complete/provider authority remain
separate, scoped obligations. Current production profiles stay None.

The exact new bundled Worker passes real confined Parquet7, Delta checkpoint1
and Iceberg2 tests, zero failed/ignored, plus one separately labelled in-process
operation-conformance test. Both new binaries, build record, selection/input
hashes and five historical pairs stay equal during those commands. The build
record's original build-time-only GUI status stays historical; the separate
final GUI record supplies the observations below.

## Scoped native existing-caller and table-metadata acceptance

The independent final GUI extraction reports0 actionable findings and binds
this exact source/pair and all17 actual restored fixture hashes. Earlier
`gui-facts-in-progress` files remain unchanged. The observations are scoped:

| Workflow | Actual observation |
| --- | --- |
| Avro |both schema representation-key inputs refuse; valid Preview3×15; Run1 and recovered Run4 return3/6/−6, four Plan phases and Profile223 observations/seven operators |
| ORC |dedicated entry Preview IDs1–4; Run5 aggregate4/10, Plan4/Profile214/6; mutation causes sourceChanged(revision), then restored bytes and OpenLatest/new revision recover Run7=4/10 |
| Parquet |Preview0–49/6000; Run8 COUNT6000, Plan4/Profile255/6; no claim for a50–99 window |
| Delta metadata |selectedVersion9/checkpoint8/actions8/members2; sidecar bytes at0 and16384 each compare16 actual bytes with source; no whole-hex or table-row claim |
| Iceberg metadata |both explicit raw/number key inputs refuse with KeyRejected{offset1208}; recovery explicitly selects00003.controls, not99999, and preserves Snapshot9007199254740993 |

Avro's DELETE attempt only displays generic `queryPlanningFailed(sql)`, so this
UI record does not identify the exact guard cause. The held test-control Run3
actually reaches Running, then Canceled, followed by successful recovery. The
mistaken ORC open through the default Parquet entry (`orc-open.ax`) correctly
refuses and remains in the raw records; it is an operation error, not a new
ORC regression. The correct ORC entry succeeds separately.

ORC mutation appends one NUL to the disposable114-byte file. After the actual
sourceChanged query failure, restoration returns its original bytes/hash and
all17 input hashes match again; restoration intentionally retains a new mtime.
OpenLatest acquires revision `c298d4a3ac5a59bb` and succeeds with4/10. This is not
an attempt to force the old revision back into use.

Iceberg Raw0 is labelled UTF-8 and Raw8192 is labelled captured hex. Only the
visible512 UTF-8 characters and512 hex characters (256 source bytes), each
matching its source prefix, plus those window labels are independently checked.
They do not establish full8KiB Raw windows, whole16KiB hex views, complete hex
reconstruction or manifest/data/delete interpretation.

The same process cohort is Host6938, Avro7227, ORC7464, Parquet7550, Delta7578
and Iceberg7717. Sampled fixture source descriptors follow this order:

| Stage | Source FD counts |
| --- | --- |
| before closing Files |[0,1,2,1,4,2] |
| six Files closed, eight Runs retained |[0,1,2,1,0,0] |
| eight Runs closed, same six processes still alive |[0,0,0,0,0,0] |

After File closure, the actual retained views checked are old Avro Run1
(3/6/−6, Plan4/Profile223/7), old ORC Run5 (4/10, Plan4/Profile214/6) and Parquet
Run8 (6000, Plan4/Profile255/6). Their Plan/Profile toggles are observed on;
this does not extrapolate contents of the other retained Runs.

Normal Cmd-Q is recorded after all tabs close. The immediate app inventory
still reports isRunning=true, retained as a real transition. A process snapshot
8.800237s after that inventory has none of the six old PIDs and no other matching
process; the later settled app inventory is empty with noneRunning=true.
No force-kill or relaunch is substituted. Source-FD zero, process reaping and
settled app inventory have separate evidence; none proves total OS FDs, Query
account-zero, P/W budgets or RSS.

The final inventory hashes119 raw/build/process records:61 AX,34 lsof TXT,
20 JSON, one BIN, one LOG and two PNG. These are119 records, not119 independent
GUI actions. Exact AX line anchors, raw hashes, source/pair/input checks and
preserved partial records are in `native/gui-facts-final.json`.


## Preservation and completed scoped evidence

The new build legitimately overwrites WT5's original #723 app output location.
Its complete preserved-2cd backup plus four other historical pairs are the five
protected historical pairs; all ten old binaries and five manifests match.
Earlier automated six-pair guards remain bound to their command times and are
not rewritten into a six-original-locations-unchanged claim after this build.
The final preservation audit also checks218 unique named backup copies,
5,736,368,391bytes:29 initial SDK +29 repaired SDK +53 current Snapshot +53+53
historical Snapshot +one preserved callback test executable. Only named copies
must retain historical bytes; legitimately rebuilt/evicted original target cache
paths are not relabelled as old artifacts or required to stay unchanged.

POST-GUI guards bind the source7480 map, current46d4, all17 restored input hashes,
five historical pairs, new binaries and the build-record hash. These records cover the required automated/core and scoped native
compatibility observations for this intermediate slice; final steps below remain.
It does not complete the Delta/Iceberg local read-only migration or grant
native Some profiles, total P/W, official Iceberg source/normalization, rows,
remote/catalog authority, default promotion or distribution acceptance. No new
theme/minimum-window or whole-process RSS acceptance is claimed.

## Publication and source binding

Native acceptance remains bound to46d4f28a. The initial e9384424 closeout changes
nine Markdown documents. Final review additionally renames one existing
`cfg(test)` function and its declaration whitespace; its entire test body,
assertions and all other code retain their bytes. Production Rust, locks,
manifests, toolchain, declarations and both approved ADR files stay unchanged.
The actual release SDK dep-info excludes that test file, as its module is
explicitly `cfg(test)`. The final source-projection record binds this precise
exception without relabelling any earlier execution. Exact-head independent
Standards and Spec review and publication completed with
[#724](https://github.com/prisena/prisena/pull/724), squash merged as
`b761d52ab4ca3cbb3630a7b16838f4b04c4e01f4`. That publication does not relabel
the earlier command/native/review source identities above. Native table-row admission and
the broader migration remain unfinished; component quotas, legal Complete
cohorts and current-capability native acceptance grant none of those row
capabilities.

## Final review corrections

The fixed e9384424 review reports no hard Standards violation and one optional
P3 test-name finding; Spec identifies one P2 documentation type attribution.
The actual source/trace is `delta_kernel::expressions::Scalar` alignment16,
not DataFusion `ScalarValue`. The three owning-document statements now name
kernel Scalar. The original raw trace, source gate and earlier audit reports
are preserved; no global Layout gate is relaxed.

The existing channel test is renamed to
`unpublished_channel_pays_selected_native_locks_and_relocking_allocates_zero`,
so both locked backends are described accurately. Its body and assertions are
byte-identical after normalizing only the function declaration. The first
format check requests a brace-indent adjustment for an intermediate overlong
name; the final shorter name passes the same SDK format check.

Two targeted locked/offline +1.98.1 commands execute this existing test with
unchanged source/pair guards: std passes1/0 failed/0 ignored/127 filtered in
15.126s with356 compiler-artifact events; Delta-unified passes the SDK1/0/0/127
and a separately filtered Delta0/0/0/30 in11.089s with454 events. Actual Tokio
features prove parking_lot off and on respectively. This reruns the renamed
test, not the earlier complete SDK/workspace suites or native GUI. The native
`[remote]` SDK dep-info remains byte-identical and excludes this test source.


Raw records remain under `/tmp/prisena-delta-provider-adoption-main723/`.
The following hashes bind completed automated evidence; these machine-local
diagnostics are not shipped assets.

| Record | SHA-256 |
| --- | --- |
|`standard-COMBINED-RESULTS.json`|`fbe7cc3e9bb336c0bdd99431b31c76968533d8c3d66a8116ae099d61edfbd101`|
|`standard-02/RESULTS.json`|`56ef9fc200c2c763258c68cff551dcc481b779615f711321c4d4d9f1717d553a`|
|`standard-06/RESULTS.json`|`4c1569b7a8acc513b93facceb5ee14509e3a399fc149e916c3ae6bb6b8602e63`|
|`snapshot-01/RESULTS.json`|`7fce323217d153672442b4f7bd9ee7a235cde2350fac950dbc4741562e679eca`|
|`snapshot-current-cohort.json`|`acc57fa2c3a1a835bbac5bad5541be69b3920032d8f74897c6112d06b2986762`|
|`snapshot-current-preserved-artifacts.json`|`c64bc628c49f3cb91ccfbc11e81b3dd36a2a2a480373eaa892ad89ec0273cf96`|
|`ocf-01/RESULTS.json`|`f4251483ea79fa79ac8a9693905b41b261580906f93f1d8fd37c2e3bd7b64819`|
|`reader-01/RESULTS.json`|`151631cd5b934c0a3d8d3ef0381eca6ffc1c36344ecedf2fb3189b8f684737bd`|
|`complete-actual/all-RESULTS.json`|`e69658ce0ee8ca39169efc4b7e5402b5c1bc8f961082750560b1c4079b66c8c7`|
|`complete-current-audit.json`|`42e9056c170a20cd26f2e9949da345e3010046ae8afb2789e7cd09251e8e8107`|
|`core-01/RESULTS.json`|`b094e8d4560363167899ce1abfd6cbafc53bc3318e7b558021db303bd89938e5`|
|`core-01/source-before.json`|`85c3990d94707cf20a8dc26a062ea847211f1ef1ca4911341c5e4a5ae48d9869`|
|`native/build.json`|`b6b737bb51eb9a7060826fad49b6938b8d4c271d9502ef39c8a041a17d4a7f19`|
|`native/native-actual-units.json`|`3664c4826850de0ea98eb1461275639607de422b914e90205d4800adec51d231`|
|`native-actual-units-review.json`|`1bd1eade3f314c1977ae147616585ca88126fbc2e3fcc5cee8ee653783951774`|
|`paired-01/RESULTS.json`|`e480cfcdd8778098b9b7a784a5d84c35c32f703b8c15bdcb09149044a9c88787`|
|`native/gui-facts-final.json`|`9235b5fe0361eaab0b6b2eae14fb97fbf946d280239ec514c64eb067fdc8c7f7`|
|`native/gui-facts-final.md`|`4f1b42a369c83a4374d9b989cf0103b15e936bae0199286b65d574aa2de70258`|
|`native/POST-GUI-GUARDS.json`|`4ebc64c6e8913bc3b15f1943056a13d1fabe3ed512b3f9a53d360479d3582bea`|
|`native/process-normal-quit-reaped.json`|`5699055599bd33c4566ea8104aeb92c762af9e6031e2bb4624158a9bf41502a7`|
|`native/normal-quit-app-inventory.json`|`e2822aa8c414e2b1f99ec825c4c9eb32adb942c1ad5ad7d96cad9576cf1850aa`|
|`native/normal-quit-app-inventory-settled.json`|`656dc4f53a0bb7337840b4940bf538975c53ea89857b758721a8ba8274958726`|
|`artifacts-final-preservation.json`|`31b9602aef6f83659ef864a80731132fa86bd675753bc74df90690102236e27e`|
|`core-current-audit.json`|`8cb1df0f9ea913216a7409c54eea41655cf59c4625b011a26f79654985ab9b57`|
|`final-findings-repair-final-inputs.json`|`8a781a2afb069f5426c865b0f55e5d7e39da8c21755924cf0eff9f5f0831a277`|
|`final-review-repair-tests-01/RESULTS.json`|`6cc2c4744f12891179e74c686257fba9b0fc233ddb5b97754a89328364c49204`|
|`final-standards-e938.json`|`1935f2ce56971b150af4abfc81747ae6a68d7db91953301629be7b88d11ae280`|
|`final-spec-e938.json`|`857c482774f0e4446a7857ade2554f03883ef386b38562d1636099f43ad8e274`|
