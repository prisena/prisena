# Paimon metadata native acceptance — 2026-10-26

The finite local **P3 metadata** slice is implemented and scoped native acceptance is complete at `aa5f78ce9d9b87c34caedfa34b88728d5769bb93`. The [Paimon plan](../PAIMON_PLUGIN_PLAN.md) remains incomplete overall: P4 append Preview/Query, P5 PK/delete/DV/schema-evolution rows and P6 combined/final acceptance are still required. This record grants no Paimon logical rows, whole Query P/W, remote/catalog or release acceptance. At record preparation, [#749](https://github.com/prisena/prisena/pull/749) was Draft pending final review/publication actions; GitHub records its subsequent publication state.

A later [main-integration acceptance](paimon-metadata-main-integration-acceptance-20261026.md) records the fresh `2af3261e` source/pair, full refreshed gates and actual native workflow after main’s Host ownership changes. The three historical cohorts below remain distinct:

| Cohort | Bound source/artifact | Evidence scope |
| --- | --- | --- |
| A: original Eb native pair | `eb872936bcfbd3afe2e74d7549e6a62939746457` | Complete ordinary picker/Explorer, append/MOR/DV metadata, source refusal/recovery, empty/link cases, three appearances/minimum window, Parquet cancel/recovery, source FD and Quit workflow |
| B: final aa5 source and formal gates | `aa5f78ce9d9b87c34caedfa34b88728d5769bb93` | Eight automated stages, source/fingerprint/C certificate/bundle binding and actual production rebuild; no GUI result is inferred from these alone |
| C: new aa5 paired processes | Same complete executable bytes as A, freshly rebuilt and source-bound by B | New ordinary Open/Latest, stale hint/unreferenced Schema, raw/wide values, actual minimum Raw in three modes, Parquet COUNT/refusal, retained Run/FD/Quit observations |

The combined evidence closes this finite metadata slice. Cohort C does not claim to repeat every scenario in A, and A is not relabelled as a new aa5 execution.

## Scope and distinct source cohorts

P3 implements a local metadata-only Paimon Open and retained Inspection Document. It captures the selected Snapshot, exact schemas, complete bounded manifest metadata, active-file identities and index declarations. Paimon data/DV bodies, Preview, SQL, logical PK merge/delete/DV application and schema-evolution rows remain later required stages. Metadata counts and declarations are not measured logical row totals.

Cohort A below binds to the original **Eb pair**. The separate final aa5 rebuild and new-process observations are recorded later:

| Identity | Actual value |
| --- | --- |
| GUI source commit | `eb872936bcfbd3afe2e74d7549e6a62939746457` |
| Host SHA256 | `d09f1ec19d11ae9fd8b327cf1984f92f0c9d4e1ff2a67c09074ce4a091c5e67a` |
| Worker SHA256 | `4b78c4364867b89ecb8d52b77478bb2c2d5a29253f22eab4e1df0f8786a356b7` |
| Isolated bundle ID | `app.prisena.paimon-probe-20261026` |
| App | `/Users/xunixhuang/.codex/worktrees/paimon-readonly/prisena/target/paimon-native/debug/bundle/macos/Prisena Paimon Probe.app` |
| Observed Host / Paimon / Parquet Worker PIDs | `22695` / `24443` / `45954`; all later exited after normal Quit |
| Disposable fixture root | `/private/tmp/prisena-paimon-native-20261026-zyeqce3o` |
| Pair manifest / SHA256 | `/private/tmp/prisena-paimon-native-pair.json` / `9e9cd9a97d3afce938719368a449797fc1b4df2f406bc13c6bbc40e3e1fc5a5a` |

The bundle uses production frontend assets and the actual native Host/Worker; accessibility evidence reports `tauri://localhost`. These observations do not come from Browser Mock. The task-local product name/bundle identifier isolates this app from other native acceptance sessions. Its Worker advertises Paimon Open/page/recognition and Parquet; no Paimon Query operation is present.

The final automated suite separately names source `aa5f78ce9d9b87c34caedfa34b88728d5769bb93`, after integrating squash-merged P0/P1/P2. The user subsequently authorized completed, verified PRs to be squash-merged in dependency order. P0 #740 is `d2a13ec2630c5f60a8ecbadef68a92fd12c37393`, initial P1 probes #743 are `500cb9ec6a638911050179fe623303b946dbcdd3`, and P2 #746 is `f4bd827812b23c9b26004265d5970f7a7ad2767c`. #749 was still Draft at record preparation. Publishing a commit alone did not requalify the Eb app. Cohorts B/C below separately record the actual aa5 rebuild/binding and new-process GUI run.

## Executed ordinary native workflow on the Eb pair

- Cancelled the ordinary Paimon directory picker; no Session appeared.
- Used the ordinary picker to Open the disposable append table: Snapshot **2**, exact Schema **0**, **7** captured metadata members and **2** active file identities. The declared `commitIdentifier` value `9223372036854775807` remained exact; it was not rounded or mistaken for the Snapshot ID.
- Inspected Schema0: field ID0 `id` has `INT NOT NULL`; field ID1 `value` has `STRING`. The options remained accessible as complete declarations.
- Navigated Base/Delta Manifest Lists, the complete 15-field list declarations and 21-field data-file declarations. Original append Snapshot JSON was **632 bytes** and labelled `source artifact`; decoded facts retain their decoder account rather than claiming original-source-byte provenance.
- Bound the task-local temporary root in Explorer and opened ordinary recognized table entries. `pk_mor` selected Snapshot **4**, **4** active file identities and **9** captured members. `pk_dv` selected Snapshot **8**, **3** active identities, **14** members and observed **7 ADD / 4 DELETE** manifest records.
- Inspected DV/index declarations: declared index file size **33 bytes**, **one range slot (ordinal 0)**, data-file name beginning `data-a664…`, offset **1**, length **24**, cardinality **2**. This is declaration/metadata observation only. The declared external index/DV payload body was not read or applied, and no row authority follows.

Existing screenshot/AX evidence includes `prisena-paimon-native-dv-overview.ax.txt` and the large-window Snapshot/Raw images listed below. The DV overview explicitly states that logical table rows are not measured because data and deletion-vector bodies were not read.

## Selected-source failure, retained evidence and recovery

Only the disposable `pk_dv/snapshot/snapshot-8` was changed to the invalid one-byte JSON `{`. Its existing retained Snapshot page continued to show Snapshot 8. **Open Latest** created a failed acquisition with `paimonInvalidMetadata (json)` and no fallback to an older Snapshot. The original **710-byte** Snapshot 8 was restored; **Retry** then produced a successful new Session.

The old Revision was `rev·paimon-metadata-v1·72bf425ca5d831e0d4a44b1c687876df06899b11eac640a362bc61762d28c2e9`; the recovered Session was `rev·paimon-metadata-v1·d9176fd70b3bd4f9d0fa49f64ea6d053e3d075da11788f0371ea33f4720fb3c6`. Restoring original content did not restore the actual filesystem witness, so the newly acquired Revision differed. This is not a clock-generated synthetic Revision. Failure and recovery were observed on real native tabs, independently of component mutation tests.

Evidence: `prisena-paimon-native-invalid-latest.ax.txt`, `prisena-paimon-native-invalid-latest.png` (JPEG content), and the recovered minimum Raw AX snapshot.

## Additional completed native empty/source and Parquet checks on Eb

A new task-local `empty` table contained the standard schema directory and Schema0 only. Ordinary native Open showed **no Snapshot present at capture**, exact Schema **0**, **1** captured member, **404 original bytes** and **0** active file declarations. The logical-table count remained **not measured**; this metadata recipe did not invent Snapshot 0 or a measured zero-row result. `prisena-paimon-native-empty.ax.txt` and `…-empty-system.jpg` preserve the actual native reading.

A separate disposable `linked` copy had its selected `schema/schema-0` replaced by a symlink. Ordinary Open refused with `sourceChanged (source)` and published no successful Session. The error tab/AX is preserved as `prisena-paimon-native-linked-refusal.ax.txt` and `.jpg`; this refusal is not a partial metadata success.

The canonical Parquet fixture's disposable `regression.parquet` copy is **346,300 bytes**, with **6,000 rows**, **12 Row Groups** and **15 leaf columns**. Its bytes independently match `test-data/prisena-demo.parquet`, SHA256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`. Native Preview displayed rows **0–49**, then **50–99**. The actual Parquet Worker was PID **45954**, a child of the same Host **22695**; its executable belongs to the same Eb app pair.

| Native Parquet Run | Actual observation |
| --- | --- |
| Run1 `SELECT COUNT(*) AS rows FROM data` | Succeeded; Results **6,000**, displayed **49 ms**, **4** Plan phases, **255** actual Profile observations across **6** operators |
| Run2 held COUNT using the development hold control | Canceled after displayed **8.97 s**; no Results retained |
| Run3 `DELETE FROM data` | Failed natively; the operator recorded `queryPlanningFailed (sql)`; no more specific reason is inferred |
| Run4 COUNT recovery | Succeeded; Results **6,000**, displayed **28 ms**, Profile **255** observations |

These are observations of actual Results/Plan/Profile and cancellation/recovery, not invented metrics or Paimon Query support. The AX files `…-parquet-count`, `…-parquet-profile`, `…-parquet-canceled`, `…-parquet-readonly-refusal` and `…-parquet-recovery` preserve them. The saved DELETE AX confirms `Failed` (16ms) and a generic planning-failure message with Failure details collapsed; it does not itself contain the typed error code reported by the operator. This record claims native refusal, without attributing a more specific unobserved guard branch or reason string.

## Native retained Runs, source descriptors and normal Quit on Eb

All six successful File tabs were closed. Run4 Results and Profile remained accessible, recorded in `prisena-paimon-native-files-closed-runs-retained.ax.txt` and `.jpg`. The same original Host/Paimon/Parquet PIDs remained alive through the measured close phases. These observations count only REG/DIR descriptors whose names are under the exact disposable fixture root; they do not claim zero whole-process descriptors, allocator/RSS, or actual Job ledger balances. Per-PID before-close values are independently derived from its descriptor records; that first JSON also records aggregate REG46/DIR6.

| Phase | Host 22695 REG/DIR | Paimon 24443 REG/DIR | Parquet 45954 REG/DIR | Process observation |
| --- | ---: | ---: | ---: | --- |
| Before close | 0 / 1 | 45 / 5 | 1 / 0 | Same three PIDs alive; aggregate 46 REG / 6 DIR |
| Six Files closed; Runs retained | 0 / 1 | 0 / 0 | 1 / 0 | Run4 Results/Profile still visible; same three PIDs alive |
| All four Runs also closed | 0 / 1 | 0 / 0 | 0 / 0 | All tabs closed; same three PIDs alive |
| Workspace root closed | 0 / 0 | 0 / 0 | 0 / 0 | Same three PIDs alive; no fixture-root source descriptors |
| Normal Cmd+Q | 0 / 0 | 0 / 0 | 0 / 0 | App reported quit; `processes: []`, `sourceDescriptors: []` |

The phase JSON files are `prisena-paimon-native-fds-{beforeclose,files-closed-runs-retained,all-tabs-closed,workspace-closed,after-quit}.json`. The final file actually contains an empty process list, not merely zero source FD counters. The scoped native Session/Run/Workspace close and normal Quit observations therefore complete for this Eb pair. Before Quit, appearance was restored to **System** and the actual window to **1440×920 at x240/y30**. The later aa5 paired workflow has its own process and source evidence below.

## Appearance and actual minimum-window evidence

| Native coverage | Observed result |
| --- | --- |
| Large window, System / Light / Dark | Observed native Paimon presentation in all three modes |
| Actual 400×270, Light Selected Snapshot | Observed |
| Actual 400×270, Raw in Light / Dark / System | Observed; Raw retained vertical and horizontal scrolling |
| Sidebars at actual minimum | Controls state `Temporarily unavailable at this window size` |
| Properties at actual minimum | Not claimed; no minimum Properties acceptance is recorded |

The final geometry was set under the user’s explicit AppleScript authorization. The successful setter targeted literal System Events unique ID **17920278**, confirmed against Host PID **22695** and the isolated bundle ID, then read back **size 400×270**, **position x240/y30**. The five final minimum-window screenshots are **800×540 physical pixels**. Their pixel dimensions corroborate the confirmed native point geometry; a screenshot alone was not used to infer native size.

The initial CUA drag attempts, the earlier 1225×706 attempt and the first AppleScript call that ambiguously addressed another identically named app/process are **excluded from minimum-window pass evidence**. That mistaken call affected process 65445 and was corrected before the final literal-ID operation. Other app windows belong to separate acceptance work and were not used as this pair’s evidence. `prisena-paimon-native-resize-attempt.png` and `prisena-paimon-native-edge-width.jpg` preserve unsuccessful/pre-final attempts, not a 400×270 pass.

All existing `.png` images in this evidence set actually contain JPEG bytes. They remain unchanged under their original names; image format is determined from content, not extension.

## Cohort B: final aa5 automated suite

The serial runner manifest is `/private/tmp/prisena-paimon-final-verification-tjhyobqb/manifest.json` (SHA256 `ef062c89a9c2e6c876eb3f4dc5f0a3eff2c05e92a97c4157c5e028a3219e7e5a`), naming `aa5f78ce9d9b87c34caedfa34b88728d5769bb93`. Runner SHA256 is `1b2834fefb469e9440c4c2b09aca94e2d4ca15f8ba69969ea95099405acb535e`. It uses the task-local native target, two Cargo jobs, `CARGO_INCREMENTAL=0` and offline Cargo. The declared spawned Worker hash is the same `4b78c436…356b7` artifact above; these tests do not themselves create a freshly paired aa5 GUI app.

| Step | Completed result on aa5f78ce | Result JSON SHA256 |
| --- | --- | --- |
| `01-fmt` | Formatting: return 0 | `0d9ec4267719d1b7b9912a0279444a195264ca4d533d0d07caed6c314de26610` |
| `02-workspace-test` | Workspace tests: 1,710 passed; 0 failed; 24 ignored | `78139c638d450cf55becedf7b12c5f1a4d6256b211c28467a18ffab2735bd639` |
| `03-workspace-clippy` | Strict workspace Clippy: return 0 | `351620912bddfdfee3e55186a84cb4bc7c2edb86dfbd2d600cc09a968e342f8a` |
| `04-paimon-confined` | Explicit ignored confined Paimon process probe: 1 passed; 0 failed | `1e3dc1c6d30be4c150803d3a3861e8c826c253e8911974683d22d196aa5346a0` |
| `05-parquet-spawned-seven` | Explicit ignored spawned Parquet regressions: 7 passed; 0 failed | `37c37208e1aec4568c213d987272450d82caa50e2b656e7bf81c89461a16c53b` |
| `06-default-worker-full-matrix` | Full Worker matrix: 1,916 per-command passes; 0 failures; 285 repeated ignored counts; 30 feature selections | `d07866af0358a62510e72d2b0673d5b7c3dfc9b9077d6fc4317462e4f8d5e220` |
| `07-wire-check` | 100 schemas current; 2 generated outputs match | `afc6d4664469a37b2a2fe60c242de7251a4d0108f60fb47e057737c9d5a0927f` |
| `08-format-host-check` | Host/schema-export normal+build graphs engine-free on arm64 and x86_64 macOS; no x86 compilation | `d6bef370b55bdf5a717e55f4ac66672401724854902c0020cabf2896d7e6a4e9` |

All eight stages returned 0. The complete source-fenced index is `/private/tmp/prisena-paimon-final-verification-tjhyobqb/verification-summary.json`, SHA256 `0345edd55136d51fdce5e31cc218e47cd086d055ce24e9d28f1f48d15756fdf3`. Its 123 logged Cargo invocations all returned 0; the queue was released before the fresh production rebuild. The six-stage pass report and the separate wire/Host follow-up retain their own command and stdout/stderr identities. The matrix's 1,916 passes and 285 ignored counts are sums across commands/selections, not additional distinct workspace tests; none of the 24 ignored workspace tests is counted as executed by that workspace run. The explicit 1+7 confined probes were actually executed separately. Host x86_64 evidence is a dependency-graph check, not an x86 build.

Earlier component/Bun/selection results retain their original revisions. P4 branch protocol tests are outside this P3 checkout and are not counted here.

## Final frontend checks on aa5f78ce

The final operator-recorded aa5 frontend checks completed separately from the Eb native app:

- Bun: **2,399 passed**, **0 failed**, **208 files**, **37,559 expect calls**, **50.82 s**.
- TypeScript and production Vite bundle: completed, **3.59 s** bundle time; the distribution check reports **9 files, no Browser Mock recording**. The existing large-chunk size warning is preserved in the build log.
- Selected frontend inclusion/exclusion gate: **16 selections** passed, including `paimon-development`; unselected plugin roots, Browser Mock recordings and development diagnostics are absent.

| Final frontend evidence | SHA256 |
| --- | --- |
| `/private/tmp/prisena-paimon-final-bun-tests-aa5f78ce.log` | `e12cef132a24a2b45947a099a2a7d90e7da6b34637c9f3ddbb728449e0e8b4cc` |
| `/private/tmp/prisena-paimon-final-frontend-build-aa5f78ce.log` | `6800f825247927168594f7d1756a344ca5024c3386709797fbbc649c82a12538` |
| `/private/tmp/prisena-paimon-final-frontend-selection-aa5f78ce.log` | `86625c17f93cff5a77fcdec221398aab5ddaa41d06f6d6bc9ea85970f64b1ebc` |

These automated frontend observations do not replace native backend/source tests. Wire/engine-free Host follow-up and the complete Worker matrix completed in the separate eight-stage formal index above.

## Cohort B: actual final production artifact binding

The binding report is `/private/tmp/prisena-paimon-aa5-artifact-binding-1wn2m7n4/report.json`, SHA256 `fa896da861ac39f312cb05bf8ae659e8ed8f9c3ff1d862bbd2daa4e37649d709`, status `passed-final-AA5-source-C-artifact-and-bundle-pair-binding`. It verifies **124 Worker** and **82 Host** workspace source Git blobs against aa5, records generated inputs separately and confirms all **718 external lock records** equal the Eb cohort. The accepting source and build inputs were frozen around the formal checks.

The actual production invocation rebuilt the Paimon plugin, Worker library and Worker binary in **3.67s**; their compiler JSON marks `fresh:false`. The Paimon leaf, `zstd-safe` and `zstd-sys` were **reused** (`fresh:true`), not falsely described as recompiled. The actual Host build completed in **19.56s**. Host selection uses a unique complete-byte SHA match between the compiled Host and its fingerprinted dependency executable; Tauri retained the build log, not Host compiler JSON. That limitation is explicit. The complete compiled/bundled Host and Worker SHA256 values are identical to the pair table above, not merely similar filenames or signature-normalized prefixes.

The actual Worker dependency hash chain binds native-minimal sys rlib `856b21ef80c93a3c`, build-run `dbf03b45fb1d0f3e`, C archive SHA256 `8f492166cd8e23475512270c4ee760ae1e6197931de4bbc63e1bfc58fcdd152e`, and unchanged certificate SHA256 `078c124f7c3af621b96a0490d3d03ba02883146932ea762010f9c9663ba4ecdd`. Its five static context/header/decompression API symbols are present; no dynamic libzstd is selected. Source/inventory/mode and exact feature/flag checks pass. The [codec record](paimon-zstd-native-qualification-20261026.md) keeps the separate fixture-legacy certificate and the explicit platform stack assumption.

The Worker build log preserves the linker warning that `__eh_frame` exceeds 16 MiB for compact unwind offsets. This is a native linker diagnostic, not a source Clippy warning or a hidden failed strict check. The full source/bundle binding and actual build logs establish this supported debug macOS/arm64 cohort; they grant no other compiler, feature set, release or platform acceptance.

## Cohort C: new aa5 paired native processes

The same isolated production-assets app was launched as a new Host **1159**, Paimon Worker **1404** and Parquet Worker **29889**, after the actual aa5 rebuild and binding. The executable hashes remain the full identical values in the pair table; this new execution has separate GUI/FD/geometry evidence rather than reusing A's process observations.

- Ordinary append Open selected Snapshot **2**, exact Schema **0**, **2** active identities and **7** members.
- The disposable hint was changed to 1 and an unreferenced Schema 9 added. **Open Latest** acquired a second File tab, still Snapshot 2/Schema 0 with the same required-input Revision `rev·paimon-metadata-v1·4bd3f211b65475dcb8efdea6fbe935f88989ef3b3cdb394c0e6781f0ca0ffea3`. The hint and unrelated Schema were restored/removed afterward. This verifies that Latest is a hint and unreferenced Schema does not advance the bound recipe; it does not select an older Snapshot or newer unrelated Schema.
- The declared `commitIdentifier` **9223372036854775807** stayed exact. Original Snapshot Raw showed **632 bytes**, labelled **source artifact**.
- Actual minimum **400×270 at x240/y30** was set and read back using `/private/tmp/prisena-paimon-aa5-resize.py`. Its setter cross-checks PID 1159, System Events literal unique ID 18235747, isolated bundle and executable before addressing the window. The native frame JSON records `1159, 400, 270, 240, 30`. Separate Dark/Light/System Raw AX and JPEGs each show 800×540 pixels. Final restoration records **System, 1440×920 at x240/y30**. This repeats minimum Raw coverage; it does not add a minimum Properties claim.
- Native Parquet COUNT returned **6,000**, succeeded in displayed **51 ms**, and exposed **4** Plan phases and **255** Profile observations. Run2 `DELETE FROM data` failed in displayed **12 ms**. Its **expanded** Failure details AX actually contains `queryPlanningFailed (sql)`; no more specific guard reason is invented. This is stronger saved diagnostic evidence than A's collapsed failure details, while each run remains bound to its own cohort.
- After all **three Files** closed, retained Run1 still displayed Results 6,000 and its Plan; the Profile 255 route remained available. Closing all remaining tabs then released the last Parquet source FD.

| New-process phase | Host 1159 REG/DIR | Paimon 1404 REG/DIR | Parquet 29889 REG/DIR | Processes |
| --- | ---: | ---: | ---: | --- |
| Before close | 0/0 | 14/2 | 1/0 | Same three PIDs alive |
| Files closed, Run retained | 0/0 | 0/0 | 1/0 | Results/Plan retained; same three PIDs alive |
| All tabs closed | 0/0 | 0/0 | 0/0 | Same three PIDs alive |
| Normal Cmd+Q | 0/0 | 0/0 | 0/0 | `processes:[]`, `sourceDescriptors:[]` |

These counts are fixture-root REG/DIR source descriptors from the four `prisena-paimon-aa5-fds-*.json` files. The Host had no retained Explorer root in this workflow and remained at 0. They do not measure whole-process FDs, allocator/RSS or a Query account. Normal Quit retires the actual three PIDs; it is not a forced kill or an inference from empty tabs.

## Completed P3 boundary and remaining read-only stages

The finite metadata Open recipe's original capture/construction payment, source/member/decoded/work limits, retained capacity audit, Covered Session publication, final Required fence and release have completed their implementation, exact-cohort automated and scoped native gates. This closes the P2 metadata prerequisite's capture-wide funding/accepting-artifact follow-up for P3. It is not a general heap/RSS proof, whole Query planning/execution P/W qualification, data source/reader admission or permission to expose Paimon Rows.

P4 append Preview/Query, P5 PK/sequence/delete/DV/schema-evolution rows and P6 combined/final acceptance remain required. The two independent P4 branches and their unit tests are not part of aa5 or this P3 record. At record preparation #749 was Draft; final review/Ready/merge actions are recorded by GitHub rather than predeclared here.

## Build/cache history and qualification boundaries

The prior verification record separately records owner-authorized removal of about 2 GiB of idle incremental cache and 4.71 GiB of duplicate object intermediates already held in rlibs. It does not describe another task’s target as disposable. Later, the former `/private/tmp/prisena-paimon-ocf-target` was removed; a qualification retry against its absent input failed with `NoDirectory` and was not counted as a pass. The legacy profile was then rebuilt in a new exclusive offline/locked harness with the copied root lock, and its actual `target/paimon-codec-legacy` artifacts were requalified. The native-minimal certificate uses its own actual `target/paimon-native` rlib/build-run/archive. Historical, rebuilt legacy and native-minimal evidence retain distinct inputs and report hashes.

The exact debug Worker codec binding is recorded separately in `docs/research/paimon-zstd-native-qualification-20261026.md`: native-minimal and fixture-legacy are required explicit profiles with different real contexts/objects/stack sums. Their source/object/runtime-assumption certificate grants neither original Open P/W/container/alias payment nor GUI/source-lifetime/row acceptance. This GUI record does not substitute for the native module’s bounded construction and retained-ownership contracts.

## Preserved cohort A GUI evidence inventory

Paths below are under `/private/tmp/`. The original evidence was read without changing it; it is retained at its actual source/cohort identities.

| Evidence file | Bytes | SHA256 |
| --- | ---: | --- |
| `prisena-paimon-native-dv-overview.ax.txt` | 8,951 | `4ddf54b4ced73f4e26f7a5f5f4d9319c654f9aa718b5d25da1637bbdd3abd8b8` |
| `prisena-paimon-native-invalid-latest.ax.txt` | 6,067 | `730973fac21c2608624eceb06b9a4dc01f825566e86f9a5ddfc48ae13abce0b6` |
| `prisena-paimon-native-invalid-latest.png` | 253,230 | `9f1d35bc9a264756506795eda1ba3919393263ecd2aa9e848b7174efd6c06b18` |
| `prisena-paimon-native-snapshot-light.jpg` | 682,916 | `131e19ae6a7ca982e04d493e1e291e18ecaffabdc38536269f8c043a43f70531` |
| `prisena-paimon-native-snapshot-dark.png` | 456,270 | `3af13e79a62bddd034a5772da99a0a273a7bb758146f52990093aa62e769d17d` |
| `prisena-paimon-native-raw-light.png` | 478,613 | `30867959420be6456ef6b7c3979876bf7e1333a8a58ebf20c7a01457e91e73f3` |
| `prisena-paimon-native-min-snapshot-light.jpg` | 77,659 | `0351ff637e83c3ee65437e2341c82e5b150f858a7d6319556e0454cb96cb7de7` |
| `prisena-paimon-native-min-raw-light.jpg` | 103,176 | `d25cf5e0bbbaa234b57928cabefa7592b319b49a69e800efbd0b719d61ced689` |
| `prisena-paimon-native-min-raw-light-horizontal.jpg` | 103,109 | `09140efa91e44cd3f2c2786abe2270fd0240a1a03aaff3566e040d0812c3a410` |
| `prisena-paimon-native-min-raw-dark.jpg` | 99,237 | `f6e1bdf6ef1186c6bc60634ccc82b1c5fe4a47cf091120ba40942b86f6202e29` |
| `prisena-paimon-native-min-raw-system.jpg` | 103,888 | `961549c925c3975278196b6438addb24a875fc84bd7b8e5820257d1f3d152f6e` |
| `prisena-paimon-native-min-raw-system.ax.txt` | 4,803 | `006e65ddb6db5d953b93f7f6da8c1f285ab7619422870e4f8510ac40225317af` |
| `prisena-paimon-native-empty.ax.txt` | 9,238 | `f508a6c2d850e356739b76b8a89d22ae326832f8aea1091f66daf757eda21e1b` |
| `prisena-paimon-native-empty-system.jpg` | 342,321 | `ebb96430a4de33705b56db7d5cd67a85ddb96c186a5e562318315eb30dd54124` |
| `prisena-paimon-native-linked-refusal.ax.txt` | 6,495 | `48019a55ef80ededdd5eaf9146f1b65f746fe8e8190562a6c313b6e14169f3de` |
| `prisena-paimon-native-linked-refusal.jpg` | 237,142 | `d8d020649b885e7ba81eac0e0ed9710e9694dae7796724cb763f775432622bf0` |
| `prisena-paimon-native-parquet-preview.ax.txt` | 18,899 | `99dcda9f4ac54ec2f7aeeec09b96e10486164e7d79f3469d3474ba353aa144fa` |
| `prisena-paimon-native-parquet-count.ax.txt` | 15,557 | `d48365d8b3ad1eaba645525afaa084033cc272ee364f2f27ba2868344b3bd556` |
| `prisena-paimon-native-parquet-profile.ax.txt` | 4,461 | `6c68f5a0d7cfcf6efd5d98462c1a7a70d1b905795ced0ae15295bfa858c42201` |
| `prisena-paimon-native-parquet-profile.jpg` | 552,452 | `93243df4f904126b6e8e44e8ed3ba53b284f616706453e7629c1467714974299` |
| `prisena-paimon-native-parquet-canceled.ax.txt` | 9,685 | `0a4002539bd3b9b96bf1401d3df0ba9a42834bcfe764a36645431c547235bdc3` |
| `prisena-paimon-native-parquet-readonly-refusal.ax.txt` | 9,998 | `d37e1d525743bbea96e0e90989fd8c0cb53e4da3653dc0bc5b31359e9b82a695` |
| `prisena-paimon-native-parquet-recovery.ax.txt` | 13,511 | `560260edf2ee203f9c54ccbd4731972af68bfe0aef0278fb66101d8a51cf9b3e` |
| `prisena-paimon-native-files-closed-runs-retained.ax.txt` | 18,224 | `97b12911cef785f5a042fff8012a9ad4df1e2cc941e63355f37274020e94b089` |
| `prisena-paimon-native-files-closed-runs-retained.jpg` | 565,737 | `714f35765a2d321559fedd596787b84121291a1a50540d6c0cdef93b5c214590` |
| `prisena-paimon-native-all-tabs-closed.ax.txt` | 5,303 | `60cb5509ebc65e4f0dda50552698f0f4f7d83f4f1dca613d9bf2056037da0793` |
| `prisena-paimon-native-all-tabs-closed.jpg` | 274,079 | `9b07936e32864fa0a316c2093df345de2db88e7f2a51966845a378e9f620ec09` |
| `prisena-paimon-native-fd-snapshot.py` | 1,444 | `1a849c9ddf0a5ce56d91d32752ea0eba226b095f05930d8fbb39d1e9a1ae7a64` |
| `prisena-paimon-native-fds-beforeclose.json` | 10,941 | `1ccf00d081750c3be2852457f7208549b5ec273835de88bdb4d4177b7c23f69f` |
| `prisena-paimon-native-fds-files-closed-runs-retained.json` | 1,600 | `dddd365a636338cb097aa5d9f247efd7b6a0c21889d5520ceeb89692b3d80747` |
| `prisena-paimon-native-fds-all-tabs-closed.json` | 1,429 | `8a4ebadae6417018ec9ea2b06b0994d63c1bce304b190f528ef4bc5318a6a55a` |
| `prisena-paimon-native-fds-workspace-closed.json` | 1,287 | `2d91567e3d8c77c6fa47ed3e2cae71e4fd12e5bd2fef11f79c55080210dd227a` |
| `prisena-paimon-native-fds-after-quit.json` | 250 | `6d1e8ff847095d0018a89acff08c35166a9efd37722d520dac7863110241673a` |

Excluded resize-attempt images remain at their existing paths and are not part of the accepted minimum-window inventory above. Future observations require their own actual execution and exact pair/source binding.

## Preserved cohort B/C evidence identities

| Actual evidence path | Bytes | SHA256 |
| --- | ---: | --- |
| `/private/tmp/prisena-paimon-aa5-artifact-binding-1wn2m7n4/report.json` | 114,467 | `fa896da861ac39f312cb05bf8ae659e8ed8f9c3ff1d862bbd2daa4e37649d709` |
| `/private/tmp/prisena-paimon-final-verification-tjhyobqb/verification-summary.json` | 20,432 | `0345edd55136d51fdce5e31cc218e47cd086d055ce24e9d28f1f48d15756fdf3` |
| `/private/tmp/prisena-paimon-final-verification-tjhyobqb/passed.json` | 17,582 | `3aeb0f05b7eccb7ef78ce471a266cb2998be37f805d43d9794879b0d9d255707` |
| `/private/tmp/prisena-paimon-final-verification-tjhyobqb/followup/passed.json` | 896 | `f9a9307a54a2360e26e1b1dccf2300b02df16f04fc2a15396e6a3b07177c1777` |
| `/private/tmp/prisena-paimon-native-worker-aa5f78ce.jsonl` | 371,435 | `96dedc9b5a86fd8cd3f6defcd0ccb45cb3804b06cae5bf71e01b2638228fdb05` |
| `/private/tmp/prisena-paimon-native-worker-aa5f78ce.log` | 656 | `0e8744f2a1c99609ba75cff9f465005ae7d2f135df8e4c25b59189feefb5f3ec` |
| `/private/tmp/prisena-paimon-native-app-build-aa5f78ce.log` | 1,017 | `20082c30041329f7e5a0a038d1fed7a120103cd12e904e25e8b4080c98935987` |
| `/private/tmp/prisena-paimon-aa5-all-tabs-closed.ax.txt` | 4,320 | `68cb9035c5b8eb2beb52b6cdb0988dfc6f6b8bc9219faa484758cee9b2e6ab16` |
| `/private/tmp/prisena-paimon-aa5-all-tabs-closed.jpg` | 274,467 | `a49cc7051a14b750ed069174b0bbefb8d5925f7e7dae7cdd3a2239ba0cb508b8` |
| `/private/tmp/prisena-paimon-aa5-fd-snapshot.py` | 1,495 | `3e09c5246d771869b659a83fa8e69bc529fb9a48bd8704fd438c3f8b6dc18f0c` |
| `/private/tmp/prisena-paimon-aa5-fds-after-quit.json` | 248 | `87ebc7c0f62e57bd0ef41dcc4f71230aa942c95d1a3a12d00e9215d51afa469e` |
| `/private/tmp/prisena-paimon-aa5-fds-all-tabs-closed.json` | 1,280 | `264436385007d1738b9c6897b71b291ca16b46ce58bb6ba03243942e6c52afb0` |
| `/private/tmp/prisena-paimon-aa5-fds-before-close.json` | 4,372 | `bf0a26874c12f036973fc12a34eaa47f741ed0593e1dd058a59063a32632ac28` |
| `/private/tmp/prisena-paimon-aa5-fds-files-closed-run-retained.json` | 1,452 | `e88a42b549c26665d76e3e775efee1b736a0d0c457938f05b849e3e11326fe72` |
| `/private/tmp/prisena-paimon-aa5-files-closed-run-retained.ax.txt` | 18,598 | `6e9b65d30799d79785e0a925507bdcd89f0bfafb44faacdfb75d281037e0d012` |
| `/private/tmp/prisena-paimon-aa5-files-closed-run-retained.jpg` | 606,126 | `b9a298ea7ff817d2d6aef1fa72b1caab65316747c4408f97179159bde8b267ce` |
| `/private/tmp/prisena-paimon-aa5-hint-unreferenced-schema.ax.txt` | 7,735 | `51f800614fc75123fa10aa394e724ea73d08aa07b3eddba696665ded893bcf6f` |
| `/private/tmp/prisena-paimon-aa5-min-raw-dark.ax.txt` | 4,252 | `a3cd348a95d8ea0abb1b53027bf2dbf3428c80b9bf9cda086b77bfd3cac5c894` |
| `/private/tmp/prisena-paimon-aa5-min-raw-dark.jpg` | 101,662 | `3537b911f33408659600ed605621de405d941d931df830a313544e266f5965de` |
| `/private/tmp/prisena-paimon-aa5-min-raw-light.ax.txt` | 4,254 | `c06ae46211c694e40c51c2014dbe9a12d799e341c04d8d43e5a8786a3684dbf5` |
| `/private/tmp/prisena-paimon-aa5-min-raw-light.jpg` | 107,138 | `f9a355a0d0135255636efe7114ac6a7314e359ebccd27c3353f48349af452fac` |
| `/private/tmp/prisena-paimon-aa5-min-raw-system.ax.txt` | 4,256 | `5622d30006953c3003adcccff16ad8e1eca07c927c2ac53372a226b43aa9fe1a` |
| `/private/tmp/prisena-paimon-aa5-min-raw-system.jpg` | 106,577 | `49a75a353d3bd5b947518ef52243121675ceaa2fc7fc4e16af2ecd713c225ede` |
| `/private/tmp/prisena-paimon-aa5-native-frame-1440x920.json` | 1,037 | `58a3ef01d28efb88b0c577558646eb47e28386529fa0548f1d8ed456c81d0cfc` |
| `/private/tmp/prisena-paimon-aa5-native-frame-400x270.json` | 1,033 | `45dab36d5200f0826f6f33d7708cc15083a9647c50bbe57b43cbf37afe14162d` |
| `/private/tmp/prisena-paimon-aa5-overview-system.jpg` | 336,050 | `e228b710e9d73a409853e715c9135b7d79fbb29bbb0ecde6df0f302cfa69dbff` |
| `/private/tmp/prisena-paimon-aa5-overview.ax.txt` | 7,219 | `eda2fb180e8ec9d01fec61fc1515b300f5c9f624afc99b481840a271e72cba1d` |
| `/private/tmp/prisena-paimon-aa5-parquet-count.ax.txt` | 18,514 | `94a709b8339525472c24de639245700ebdb92ee4cd396dda3805707161f1ceb4` |
| `/private/tmp/prisena-paimon-aa5-parquet-readonly-expanded.ax.txt` | 7,732 | `2d3cdd93864a40904c4fd36c01f5c5412d0ce5ddb2b807c1fdb8c4dbb9d3b72c` |
| `/private/tmp/prisena-paimon-aa5-pids.json` | 19 | `cbbcd032b8095228cdcd6ebfa82d4f8c88a01ad43979be9be8c6ac6eb67a61d3` |
| `/private/tmp/prisena-paimon-aa5-raw-original.ax.txt` | 8,356 | `56d5a2d4a79fbbf2f1e6db6a1d76a2a083af253774c8dfcf0efdc76d3d9bfda2` |
| `/private/tmp/prisena-paimon-aa5-resize.py` | 1,813 | `614f3e4a2dd5518959d8ded1dff0ca73898283fb213fa97a4ef85ac12fda6844` |
