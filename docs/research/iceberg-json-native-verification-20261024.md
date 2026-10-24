# Selected Iceberg JSON metadata: scoped native verification — 2026-10-24

**Scoped functional and native400×270 verification complete at paired305cd0f5.** Functional checks, mutation/refusal/recovery, Parquet regression and the first cohort's cleanup remain bound to their original source/process identities. A later separate third cohort completes native400×270 Overview/raw/Snapshot presentation and normal cleanup at the same old pair. The three old minimum-named JPEG2560×1410 attempts remain unsuccessful. That old-pair minimum observation does not build/smoke a later source. Fresh37454827/main638 has its own scoped pair/native smoke recorded below; full read-only Iceberg remains incomplete.

[PR #719](https://github.com/prisena/prisena/pull/719) is the intermediate selected-JSON metadata plugin. It does not complete read-only Iceberg support. This record follows the contracts and limits in [the table migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md). The detailed local evidence is under `/tmp/prisena-iceberg-json-native/`, including `acceptance-facts.json`; saving this record performs no new acceptance.

## Source and exact native pair

Native binary source is `305cd0f5745d0f53c30ae1fd1df183d82b90d84b`, on main parent `6fa21acf7f81c166a93f7419b0fa36cc1b362e0d`. The tested source head before this documentation update is `984db9836b5f72bc884e35562bf792cad09831a8`. These are deliberately different identities. At that tested head, the guarded application inputs differ from the native pair only in test input `crates/prisena-default-worker/src/host_query_tests/spawned_worker.rs`; the recorded gate metadata states that relation, and an independent read-only hash comparison of all1808 build-guard paths finds exactly that one changed file. It is a test-only Retry observation fix, not a production rebuild or native implementation change.

The actual `bun run app:build --debug --bundles app` succeeds in216.144s with source pre/post equality. Selection is Parquet+Iceberg, Query, Parquet Generate and Query test controls; the normal release-Worker/debug-Host policy is retained. Build source/binaries are in `build-305cd0f5.json`.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host `prisena` |101436344|`89729cc7ff1e740162290b78ee9b67f2a40330cda0c74a113570502844a9efc7`|
| Worker `prisena-default-worker` |159145264|`94a7bf98b8ad5029c7930d76f0b8eb4c426de6262206d69c04c93da3da77ca52`|

The source is a disposable native fixture root whose absolute location remains in the local evidence manifest. Selected members `table/metadata/00002.paged.metadata.json` and `00003.controls.metadata.json` are16942 and16988 bytes respectively. The original1485-byte metadata and124-byte latest-looking invalid companion are present without granting discovery/latest fallback. The Parquet copy is346300 bytes. Final fixture content hashes equal the initial manifest after restoration; both binary hashes also remain unchanged. Candidate assembly independently rereads those same files and confirms equality, without rerunning native work.

## Actual native observations

| Check | Recorded result |
| --- | --- |
| Picker cancellation | Canceling the format-specific native entry leaves Start/No active tab and no File Session (`picker-cancel.ax.txt`). |
| Explicit selected JSON | Native paged Open shows the real selected member, current schema3, exact current snapshot `9007199254740993`, and a declared snapshot whose parent is7. Snapshot log retains expired history ID7 and the wide current ID. No declared locations/manifests become reads. |
| Bounded properties |71 declarations page as0–31,32–63 and64–70; the final Next button is disabled. The oversized parsed cell remains explicitly unavailable with captured-source access. |
| Captured raw navigation |The paged member's source-based windows are `[0,8192)`, `[8192,16384)` and `[16384,16942)`, with next/previous links and original UTF-8 labels. AX records navigation/counts and bounded excerpts; no GUI full-content reconstruction is claimed. |
| Literal control representation |The controls member's `[8192,16384)` page is labelled `Captured bytes (hex)`. System/Light/Dark screenshots and AX are retained. Each GUI AX exposes512 hexadecimal characters; independent comparison confirms exactly that256-byte prefix matches the original at offset8192. This is a prefix check, not a full-window GUI comparison. |
| Retained capture after mutation |After the disposable selected controls member changes, the existing Session still reads its retained byte16384 page and keeps Revision `iceberg-json-sha256:a42067556426e69cb4597e69499d5222ad0f6cd0e10ef5084da5fe59fbc7f0e7`. This is retained captured evidence, not fresh source I/O. |
| Fresh refusal and restoration |Fresh acquisition refuses `icebergInvalidMetadata (iceberg-metadata)` / `format-version`; it does not turn the old retained capture into a new successful Open. Restoring exact content permits a new File Session at Revision `iceberg-json-sha256:ad171fb32b7fffcfc9a7c0ee77e6fa0f541a90e3492ed43a552fd51ce55d09ea`. The exact mutation bytes are not asserted by this candidate. |
| Parquet regression |Preview shows0–49 of6000. `SELECT COUNT(*) AS n FROM data` returns6000, Run `job-handle-efd7ce78b4ed4e2d2f2a7dccf89e12432b29`; four plan phases and255 Profile observations on6 operators are visible. The completed Run remains readable after its File closes. |

The evidence uses native paired binaries and actual Worker replies. Earlier Browser Mock System/Light/Dark/400×270 results remain presentation-only; the separate native400×270 cohort below supplies the minimum-window observation.

## Confined tests and honest failures

The real Iceberg spawned-Worker command passes2 tests/0 failures at305cd0f5. One exercises explicit member binding/refusal/recovery; the other uses an independent16481-byte literal DEL/C1 fixture, deletes the selected source after Open, reads all retained raw windows, decodes both complete hex windows and reconstructs the exact entire byte vector. Its spans are `[0,8191)`, `[8191,16383)` and `[16383,16481)`, including an actual multibyte boundary and full Code limit. That automated byte proof is separate from the GUI fixture and its512-character AX prefix; it must not be reported as full GUI hex comparison.

The first Parquet confined command at305cd0f5 is a real RED:6 passed/1 failed, exit101, with `StaleStateRevision (entry-revision)` in `spawned_worker_loss_does_not_poison_subsequent_capture_generations` at Retry. Source analysis finds that a Failed observation may precede Retryable and its state revision may become stale; the exact scheduling interleaving was not directly observed. The test-only correction waits for both Failed and Retryable before supplying the revision. Existing lost-Session, fresh-epoch and later capture assertions remain. The unchanged application pair then passes all7 confined Parquet cases at test head984db983. The initial failure and its log remain preserved; no production fix or spontaneous-pass claim replaces them.

## Automated verification on main6fa21acf

Recorded current-main checks at984db983 pass workspace1548/0 failures/24 existing ignored (216.379s), workspace strict Clippy (46.445s), full26 Worker tests/strict selections (309.057s), wire98 schemas/two generated outputs (25.513s),12 declaration outputs (0.430s) and rustfmt check (1.562s). The Iceberg confined result is at305cd0f5; the Parquet correction/full gates are at984db983 and explicitly bind the unchanged305cd0f5 app pair.

Two preceding Worker-matrix attempts were disk-guard SIGINT interruptions, not passing runs or semantic assertions:240.231s/minimum8310644736 bytes and305.364s/minimum8113037312 bytes, both exit−2. The later original command passes with minimum30760275968 bytes. Source and active binary hashes remain equal across every recorded command. Earlier full JSON/frontend/focused checks remain bound to their original8dc8fbb6/a9ec61e9 manifests; no fresh current-head frontend or full historical GUI matrix is invented here.

## File/Run source descriptors and normal Quit

The recorded functional cohort is Host38699, Iceberg Worker45850 and later Parquet Worker48522. Descriptor counts are only for the disposable fixture root, not process-wide FD totals.

| Stage | Host | Iceberg | Parquet |
| --- | ---: | ---: | ---: |
| Two Iceberg Files retained |0|4|not started|
| Three Iceberg Files retained |0|6|not started|
| All Iceberg Files closed, same live cohort |0|0|not started|
| Parquet File closed; completed Run retained |0|0|1|
| All File and Run Tabs closed, same three processes live |0|0|0|
| After normal native Quit |absent|absent|absent|

Every stage's independent inventory reports no other fixture source holder. The UI returns to Start/No active tab when File/Run closure completes. The subsequent native Quit observation is AX−10005 with underlying `procNotFound`; the separate process inventory confirms `processes: []` and `other_processes: []`. Source FDs reach zero before process exit. No forced termination supplies this final cleanup result. A later empty visual-only Start process (Host48712) is a separate second cohort and supplies no minimum acceptance. The completed native minimum-window observations below belong to the distinct third cohort79856/80205.

## Later separate native400×270 minimum-window cohort

`hex-minimum.png`, `hex-minimum-attempt2.png` and `hex-minimum-frame.png` are actually JPEG2560×1410, as are the existing large-window theme captures. The filenames and unchanged screenshot size are not evidence of400×270 logical window geometry. Their attempts are retained as unsuccessful minimum-size evidence; System/Light/Dark large-window observations remain usable. No logical frame size is inferred from image pixels or a Browser Mock viewport.

The third cohort uses the same305cd0f5 Host/Worker pair: Host79856 and Iceberg80205. With explicit human authorization, the saved osascript selects only that exact PID's standard Prisena window and sets size400×270. macOS measurements are400,270,0,30 initially and400,270,240,30 finally (width,height,x,y); all14 saved JPEGs are800×540. Logical geometry is measured directly, not inferred from screenshots.

The selected16988-byte controls member opens at Revision `iceberg-json-sha256:ad171fb32b7fffcfc9a7c0ee77e6fa0f541a90e3492ed43a552fd51ce55d09ea`. An inherited empty Bottom Panel is explicitly hidden before Document inspection; the initial AX/image remain retained. Overview/raw pages scroll at400×270. The raw window `[8192,16384)` remains labelled `Captured bytes (hex)`; its own horizontal scrollbar is actually dragged, with thumb position and visible hex changing between `raw-hex-inner-pan-system.jpg` and `raw-hex-drag-system.jpg`. Complete AX still carries a512-character excerpt whose256-byte prefix matches the original at8192; no full-window GUI reconstruction is claimed. Declared snapshots have their own horizontal scrollbar, and complete AX retains exact9007199254740993, although the viewport displays a prefix. System/Dark/Light/restored-System raw captures are retained.

The Properties side bar is explicitly `Temporarily unavailable at this window size`; invoking Properties produces no AX change. No400×270 Properties view is claimed. Earlier large-window Properties pages remain their first-cohort observation. File close returns to Start while the same Host79856/Iceberg80205 remain alive with source FD0; normal native Quit then leaves no process or other source holder. All five inputs and both old305 binaries remain unchanged. The final Quit observation is `Error: Computer Use server error -10005: App quit`; it is separate from the first cohort's historical underlying procNotFound observation.

Exact native evidence is retained under `/tmp/prisena-iceberg-json-native/minimum-400x270/`, including `min-acceptance-facts.json`, the script/measurements, full AX, images and three process inventories. The original functional `acceptance-facts.json` and its first-cohort fields are unchanged. This closes the stated minimum gate at the old305 pair. The later main638-aligned source37454827 receives its own fresh paired build and scoped smoke below; no native result is assigned to the rebase alone.

## Fresh37454827/main638 pair and scoped native smoke

Source `37454827ab1a8ea902ad4444fdc555f4af1c5435` is based on main `638aaf82f02272ad8699d262b3e25fe4d0d811c5`. Ordinary `bun run app:build --debug --bundles app` passes in206.375s with the same Parquet+Iceberg/Query/Parquet-Generate/test-controls selection and normal release-Worker/debug-Host policy. The fresh Host is101436344 bytes/SHA `6f9b69cdf4d552817bffb1fd0b204326482664e74e39543970af1fadbeb1fe6d`; Worker is159145760 bytes/SHA `5cfc043881c04dc533419daea925c826c603ef37632109d3b2f1ba075660c4e2`. The old complete305 app is separately preserved; old/new native source and binary identities are not merged.

Two exact confined commands pass at374: `host_query_tests::spawned_worker::` has7passed/0failed/0ignored in106.376s, and `iceberg_spawned_worker` has2passed/0failed/0ignored in1.008s. Both select `plugin-parquet,plugin-iceberg,query,generate,query-test-controls` and record source plus three binary-pair guards unchanged. These are actual confined Host/Worker tests, separate from GUI. Their exact command arrays are retained in `/tmp/prisena-iceberg-json-main638/paired-01/RESULTS.json`; a resource-pressure workload is not claimed.

The new native cohort is Host85023/Iceberg85128/Parquet85287. Explicit16988-byte controls-member Open shows exact Snapshot9007199254740993 and Revision `iceberg-json-sha256:ad171fb32b7fffcfc9a7c0ee77e6fa0f541a90e3492ed43a552fd51ce55d09ea`. Raw0 is original UTF-8 JSON; raw8192 is labelled hex for `[8192,16384)`. Complete AX's512hex characters independently match the256-byte source prefix at8192; no full-window GUI reconstruction is claimed. The new JPEG800×540 records pixels only, not a fresh macOS400×270 frame measurement. The old305 measured minimum remains its separate third cohort.

Parquet Overview opens and the exposed native zoom action expands Query. COUNT returns6000 in21ms, Run `job-handle-b17d70c5a8ea9c25119d4aec785e0fa0b492`, with four Plan phases and255 Profile observations on6operators. After both File tabs close, the retained Run still shows6000 and its Plan/Profile. Source-FD counts on the same live three processes change0/2/1 → 0/0/1 → 0/0/0 before normal Cmd+Q leaves no process or other holder. Five original inputs and the new pair remain unchanged; the post-Quit AX error is `-10005: App quit`. The fresh GUI record does not assert a Preview row window or repeat the older full picker/71Properties/mutation/refusal/restoration/theme matrix.

The complete new evidence is under `/tmp/prisena-iceberg-json-main638/native/`, including `acceptance-facts-374.json`, build/source records, full AX and final process inventories. The native build's `native_status` is its historical build-time snapshot; it is not overwritten. All7466 source guard records match build before/after and current source; the paired schema spells link records `link`, while native/standard use `symlink`, and their target/hash semantics independently agree. The full13-standard run was still in progress when these TMP facts were assembled; no aggregate pass is supplied here. Final standard results and independent publication review must be recorded separately. #722's separate draft native gate is not supplied by these observations.

This record verifies only the stated intermediate selected-JSON metadata functionality and affected Parquet regression. Manifest lists/manifests/OCF interpretation, data/delete reads, active-file/delete/row totals, Iceberg Preview/Query/Generate, catalogs/remote access, distribution and later P5/P6/P7/P8 remain outside this acceptance. Saving or copying this candidate does not rerun any gate.


## Later alignment onto merged main804761b2

After the independent excluded-core PR#720 merges as804761b2, source37981f8e
aligns this draft onto that verified main. Of the58 paths changed by the earlier
reviewed16f6a629,54 remain byte-identical. The four overlapping owning documents
keep both stages: Changelog has both entries; Build/Plugins link the excluded
controls proof; the table ledger retains both P4e-2 and this P5b-1. Plugins also
adopts main's existing wording that separate context/source mechanisms supply
no native authority. The26 nonoverlapping upstream files equal main804 exactly.
The one actual conflict was the two Changelog additions; both were retained.

All1808 original native-build guard paths were compared again. Differences from
the actual305cd0f5 build are seven documentation files and the already recorded
test-only Retry observation condition. Every non-test/non-document input and
both native binary hashes remain identical. Root dependencies and patches still
do not select the excluded deltalake-core. This comparison does not rebuild the
application, rerun the full workspace or create a fresh native acceptance: the
recorded984db983 tests and305cd0f5 native observations retain their original
main6fa21acf binding. At that alignment, the minimum-window gate was still
pending; the later separate305cd0f5 cohort above closes it, not the rebase.

The exact local alignment map is
`/tmp/prisena-iceberg-json-native/alignment-main804/after.json`; the preserved
branch `codex/iceberg-json-before-720` retains16f6a629 and its historical source
objects. Later documentation edits only clarify these evidence bindings.


## Main638 publication verification at37454827

The branch was aligned without conflicts onto main638aaf82 after #721. All58
prior diff files remain byte-identical apart from owning-document combinations;
the incoming JSON policy source/proof files equal that main. The693-package
root lock and all previous registry identities remain unchanged. Minimum-window
observations above stay bound to305cd0f5; they are not relabelled as this source.

At37454827ab1a8ea902ad4444fdc555f4af1c5435 all13 standard gates pass: workspace
1,556 tests/24 existing ignored across65 suites, strict workspace, the complete
26-selection Worker gate, Host graph, registration, wire, plugin imports,
frontend selections, frontend tests/build, marks, Rust format and diff. These
are new actual-main results. An initial full matrix attempt was interrupted
by the8GiB disk guard; its passing prefixes are not counted as a completed gate.
After process/open-file checks, only unused ignored incremental/test-executable
caches were removed. Libraries, fingerprints, source, locks, native bundles,
actual Snapshot artifact witnesses and raw proofs were preserved. The complete
original matrix then passes with unchanged configuration and source.

The new ordinary debug-Host/release-Worker build succeeds in206.375s. Explicit
Parquet and Iceberg confined filters pass7 and2 tests respectively,0 ignored.
The GUI selects the root and00003.controls.metadata.json explicitly, displays
9007199254740993 unchanged, and reads UTF-8/raw-hex windows0/8192. Parquet COUNT
returns6,000 with four real plan phases and255 observations. This new GUI smoke
does not assert a Preview row window; that remains covered by historical305
native Preview and the new confined tests. Native zoom expands the Query view.

Host85023 and Workers85128/Iceberg,85287/Parquet stay in one cohort. Closing the
two File Tabs releases Iceberg's two source handles while the retained Run keeps
Parquet's source, result and Profile. After the Run closes, all three live PIDs
have zero fixture handles. Normal Cmd+Q is followed by an independent process
inventory with none of them present. All five original input hashes and both
new executable hashes remain equal. Source305's complete app bundle is preserved
separately before the primary output path is legitimately rebuilt.

The final documentation update preserves every executed non-document source.
This verifies the bounded metadata-only plugin; data Preview/SQL, official
normalizer/provider admission, physical/delete reading and full Iceberg/local
format migration remain required stages.

| New374 executable | Bytes | SHA-256 |
| --- | ---: | --- |
|Host|101436344|`6f9b69cdf4d552817bffb1fd0b204326482664e74e39543970af1fadbeb1fe6d`|
|Worker|159145760|`5cfc043881c04dc533419daea925c826c603ef37632109d3b2f1ba075660c4e2`|

The following source-bound local records are under `/tmp/prisena-iceberg-json-main638/`.

| Record | SHA-256 |
| --- | --- |
|`FINAL-standard-374.json`|`4de74a617d4caa65f649cb25674d9634d88278ef26f2087e55ea1bb007b35244`|
|`native/build.json`|`8e649c2e52b7320b963a4e8c2cd3f043a3d7673cbcdc8699bb35df8806caf1ac`|
|`paired-01/RESULTS.json`|`c51d566802ba277dab79a6568ef61a4e068f5c6e4b4d10ff8acfc1669f8d6787`|
|`native/process-all-files-runs-closed.json`|`2dc5b295fbba132e15739458525393ad1a6264eaa62c45b32b53736bd187a19e`|
|`native/process-after-normal-quit.json`|`6eced11b7ca4cdc30ab788fa7ed64d44915b887dc03e578c07fd46fe5217c042`|
