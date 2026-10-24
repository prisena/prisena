# Selected Iceberg JSON metadata: scoped native verification — 2026-10-24

**Functional verification only; native minimum-window acceptance remains pending.** Functional native checks, System/Light/Dark, source-mutation retention/refusal/recovery, Parquet regression and the recorded functional cohort's File/Run/FD/normal-Quit lifecycle are complete. The three screenshots named `hex-minimum*` are JPEG images at2560×1410 and do not establish the required400×270 logical native window. A separate visual-only empty Start process is awaiting the owner's window adjustment. Do not mark P5b-1/native presentation complete from this candidate.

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

The evidence uses native paired binaries and actual Worker replies. Earlier Browser Mock System/Light/Dark/400×270 results remain presentation-only and cannot close the native minimum-window gap.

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

Every stage's independent inventory reports no other fixture source holder. The UI returns to Start/No active tab when File/Run closure completes. The subsequent native Quit observation is AX−10005 with underlying `procNotFound`; the separate process inventory confirms `processes: []` and `other_processes: []`. Source FDs reach zero before process exit. No forced termination supplies this final cleanup result. A later separately restarted visual-only Start process is not part of this completed functional cohort and has not supplied another minimum-window or Quit acceptance.

## Remaining native minimum-window gate

`hex-minimum.png`, `hex-minimum-attempt2.png` and `hex-minimum-frame.png` are actually JPEG2560×1410, as are the existing large-window theme captures. The filenames and unchanged screenshot size are not evidence of400×270 logical window geometry. Their attempts are retained as unsuccessful minimum-size evidence; System/Light/Dark large-window observations remain usable. No logical frame size is inferred from image pixels or a Browser Mock viewport.

The pending gate must observe the actual400×270 native frame and the controls hex page, its navigation/scroll/focus behavior and appearance. Until that independent observation is recorded, overall native presentation acceptance stays pending. The current visual-only Start process awaiting manual adjustment creates no result by itself.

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
main6fa21acf binding. The native minimum-window gate remains pending.

The exact local alignment map is
`/tmp/prisena-iceberg-json-native/alignment-main804/after.json`; the preserved
branch `codex/iceberg-json-before-720` retains16f6a629 and its historical source
objects. Later documentation edits only clarify these evidence bindings.
