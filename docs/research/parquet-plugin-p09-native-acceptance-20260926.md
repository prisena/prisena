# P09 final local Parquet plugin native acceptance, 2026-09-26

**Status:** the local Parquet-first interface/native matrix in [#500](https://github.com/prisena/prisena/issues/500) is accepted. The tests used real packaged RPC Workers and native WKWebView, with one separate, explicitly fault-injected release-profile bundle for the Plan import failure. P08 remains deferred: the measured 8 MiB result path does not confirm its earlier 240 ms bridge extrapolation. No signing, notarization, remote Silo acceptance, dynamic plugin installation, frontend process isolation, or seven development-format support is claimed.

## Candidate and source identity

The tested implementation source was `main@f1190f9ce4e24c3ce8c79d7b18ae852457c04139`, containing the frozen-default and result-capacity fixes [#504](https://github.com/prisena/prisena/pull/504)–[#505](https://github.com/prisena/prisena/pull/505), cross-Session Query [#506](https://github.com/prisena/prisena/pull/506), multi-output/frozen-Job repairs [#507](https://github.com/prisena/prisena/pull/507), and the normally eliminated Plan fault probe [#508](https://github.com/prisena/prisena/pull/508). This report changes documentation only. The default product selects only the full Parquet plugin; `parquet-verifier` is a non-shipping development contribution.

| Local unsigned release-profile bundle | Build configuration | Application receipt | `prisena:verify --profile release` prepared receipt |
| --- | --- | --- | --- |
| Default | `build-configs/default.json` | `c70065cbbeecb219fdcd50b37a13a6a15295d37e62a34aafdb809256661f3dee` | `16259540c15ad9bc1972be07f93531e27dd591a0affd121a18cd8401a264c09c` |
| A+B | `build-configs/parquet-verifier-development.json` | `37b3272131b6f80ffa8832ae736f258a5e5f5528f09ff09f90cefd50b0614d23` | `940607613fff72de6902916aecad0ec15b079acfb6dda5a0f906aea043727b9a` |
| One-shot Plan failure, **test only** | A+B, `VITE_PRISENA_TEST_FAIL_PLAN_ONCE=1` | `ba757fdc64ef7e7fe367e2c34387abdb88bbe3478eb2c440f710866667c94d41` | `940607613fff72de6902916aecad0ec15b079acfb6dda5a0f906aea043727b9a` |

The test-only flag is absent from both ordinary bundles. Their emitted JS contains neither that flag nor the injected error text. The default main JS `index-CXXNdwyg.js` and Plan chunk `PlanPane-IVXq4GKU.js` are byte-identical to the pre-probe #507 build. The A+B #507 and final #508 `.app` trees differ only in macOS-generated `Assets.car`; their Host executable and both Worker packages are byte-identical. This establishes which earlier #507 native observations apply to the final A+B runtime. The injected bundle has a distinct application receipt and is never used as ordinary release-performance evidence.

The final source passed the following local gates. A dated earlier [candidate record](parquet-plugin-p09-candidate-20260925.md) remains historical rather than standing in for these results.

| Gate | Observed result |
| --- | --- |
| `bun test tests`, TypeScript, default production build | 2,057 tests across 180 files, 13,419 assertions; typecheck and build passed |
| Frontend selection and plugin imports | All 18 selected profiles and complete-plugin import boundary passed |
| Real prepared-package conformance | A + Open-only B, A + Query/Generate verifier B, and Preview-without-Query package lanes passed after #507 |
| `cargo test --workspace --locked --no-fail-fast` | 55 binaries, 815 passed, 3 existing ignored |
| Parquet Worker with `format-parquet query generate-parquet` | 13 passed, 3 explicit optional scenarios ignored; eight-table native Worker generation passed |
| Workspace all-target Clippy, rustfmt, assets and Host graph | Warnings denied; `format-plugins:check` passed; `format-host:check` found an engine-free Host on both macOS targets |
| Default and A+B receipts | Both release-profile application builds and their matching prepared verification passed; hashes are above |

Hardware was Mac16,8 (Apple M4 Pro, 24 GiB RAM), macOS 27.0 build 26A428, Bun 1.4.0 and rustc 1.94.0. Ordinary native observations used the approximately 1200 × 768 window and system appearance; one narrow-window case used the macOS Left half at approximately 768 × 845. Source fixture SHA-256 values:

| Fixture | SHA-256 | Relevant shape |
| --- | --- | --- |
| `test-data/prisena-demo.parquet` | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` | 6,000 rows, 12 Row Groups, 15 leaves |
| `/private/tmp/prisena-plugin-perf-20260923/wide-96x128.parquet` | `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e` | 96,000 rows, 96 Row Groups, 128 leaves, 12,288 Column Chunks |
| Generated five-row REGION Parquet | `e4b3fb9b50151129a7c7e6622939e239b28771d11101c25fecd012bdd6618c08` | Near-capacity Query source |

## Native correctness matrix

| Requirement | Observed result |
| --- | --- |
| Complete and optional plugin capabilities | Settings showed A with all five capability groups and B with Open/Query/Generate but metadata/data Preview explicitly not provided. B's native File used its independent verification page; its Run offered only Summary/Rows and explained absent Plan/Arrow. Changing the whole-plugin default affected only new Open/Generate. Existing File, accepted Job and immutable Run bindings stayed with their producer. Selecting B in the A-only default build produced the typed `formatPluginDefaultNotSelected` failure and a Settings entry naming B as not included; restoring A recovered new Open. |
| File, Preview, Tool and structural hierarchy | Final ordinary default bundle opened the 6,000-row and 96,000 × 128 sources. The wide file exposed 96 Row Groups and 128 leaves. Native navigation reached Row Group 0, c000 Column Chunk 0 and physical Page 0. Row Groups paged `0–49 of 96`, Column Chunks `0–49 of 128`, Page Preview `0–49 of 128`; explicit Page Introspect revealed Physical entries. |
| Query and immutable Run | Wide `COUNT(*)` returned 96,000. A full 128-column scan drained 96,000 rows while its Run Result retained 500; returning to the older COUNT Run still showed its SQL and 96,000 result. A and B each queried generated outputs. |
| B Query + A Query | In the final ordinary A+B bundle, `/* prisena-verifier:hold */` kept B running. A's Run action remained enabled and published `COUNT(*) = 6000` while the status bar still reported a running Query. B was observed still running, then explicitly canceled; A's delivered Run remained 6,000. No B Run was published by the canceled attempt. |
| A Generate + B Generate | Two owner Windows independently accepted SF1, eight-table batches. A used Gzip, B Snappy. At B's accepted start A still showed running; 36 role-labelled CPU samples had both Workers at or above 1% over a 6.661 s sampled span. Both native Generation Tabs ended `COMPLETED`, all eight outputs published, and both Workers remained READY. No application-wide permit appeared. |
| A Query + B Generate | In the byte-identical #507 A+B runtime, B's SF1 Gzip batch started at `2026-09-25 20:30:37.296 UTC`; A's 100,000-row bounded sort Query started at `20:30:39.684 UTC` and its engine duration was 915 ms. B's output writes covered that interval and continued through about `20:30:50 UTC`. A published one Run retaining 500/100,000 rows; B completed all eight outputs. These are same-host wall anchors for overlap, not a subtraction of process-local performance clocks. |
| Generated-output readback | An independent DuckDB reader checked all eight A/B SF1 outputs: matching schemas and counts of 5, 25, 10,000, 150,000, 200,000, 800,000, 1,500,000 and 6,001,215 (REGION through LINEITEM). REGION names were AFRICA, AMERICA, ASIA, EUROPE, MIDDLE EAST. Both Lineitem outputs had `(min order key, max order key, sum quantity) = (1, 6000000, 153078795.00)`. B natively opened/query-counted its 6,001,215-row output; A independently opened that same output under a new Session and Preview showed `0–49 of 6,001,215`. [Raw counts](parquet-plugin-p09-20260926/ab-independent-readback.csv). |
| Process failure and recovery | Terminating only B's verified Worker PID marked B File Sessions lost while A completed another Query and both already-delivered A/B Runs stayed readable. Worker status showed one failed plugin; explicit Retry started a new B epoch, with no task replay. The old B File still required explicit Reopen, after which B again queried five rows. Normal Quit reaped Host and plugin processes. |
| Owner realms and local display isolation | Two owner Windows shared one process per plugin; opening/querying in the second Window did not start a duplicate Worker. A delivered Run moved into an Editor Window with Result, Plan and Arrow available, then returned to its owner with its Arrow route retained. File/Tool/Run boundaries and malformed/wrong-producer/stale-epoch cases also pass the focused automated and real-package gates. |
| Appearance, motion, keyboard and lazy pages | Light/dark and a 768 px half-window were visually checked with usable Query/Result and no observed overflow. With macOS Reduce Motion temporarily enabled, B's plugin loading text, SQL and Cancel remained visible; cancel published no Run. The setting was restored to its original Off value. Left/Right arrows switched File/Run Tabs and ⌘P activated the selected File. Plan, Arrow and Generate first use loaded in native WKWebView. |
| Chunk failure and Retry | In the separate fault-injected release-profile A+B bundle, the first Plan import failed only inside that Run view. Run Result still displayed 6,000 and the Worker stayed READY. The Run-local `Retry display` loaded Executed Physical Plan in the same Run without starting another Query. The ordinary bundle has the same frontend bytes as before the probe. |

Before [#507](https://github.com/prisena/prisena/pull/507), SF0.1/SF1 multi-table A Generate lost its Worker because progress validation incorrectly required *current-output* rows to be globally monotonic. A second native attempt published files but misreported `ownerMismatch` after the default changed because a Job poll reported the new settings revision rather than its accepted revision. The repaired eight-table Worker test, frozen-revision unit test, and native A/B publication above are the red/green evidence. The older failed candidate's outputs were isolated in disposable test directories and never used as accepted results.

## Native timing and resource observations

The [raw UI wall samples](parquet-plugin-p09-20260926/native-ui-wall-samples.csv) time a CUA action through the first accessibility observation with usable content. They include input delivery, AX traversal and capture, so they are upper bounds on application response, not pure render or engine time. Cold samples each used a new app process; warm Open Latest samples used successive independent Sessions. All samples are local release-profile runs of the ordinary default executable whose code is byte-identical to the final ordinary bundle.

| UI scenario | n | Median ms | p95 ms | Result |
| --- | ---: | ---: | ---: | --- |
| Cold process to Welcome | 5 | 968 | 1,075 | All usable |
| Cold picker confirmation to File | 5 | 2,029 | 2,152 | All five-row REGION Sessions ready |
| First Query to visible Run | 5 | 1,214 | 1,246 | `COUNT(*) = 5` each time |
| Warm Open Latest to ready File | 20 | 1,224 | 1,232 | Every new Session ready; >20 Tabs |
| Warm near-8-MiB Query to visible Run | 20 | 1,521 | 1,569 | Each captured 500 of 625 rows |

The near-capacity SQL retained four 3,930-character string columns over 500 rows, producing 8,381,358–8,381,666 private-result bytes (about 99.9% of the default 8 MiB cap). One warm-up preceded the 20 reported samples. [Raw correlated stage durations](parquet-plugin-p09-20260926/near-capacity-8mib.csv) use monotonic clocks **within** each realm; no cross-process timestamps were subtracted.

| Stage, n=20 | Median ms | p95 ms |
| --- | ---: | ---: |
| Worker execute, including encoding | 10.7 | 12.1 |
| Worker finalization | 20.4 | 22.3 |
| Host fetch/reassembly/validation | 45.9 | 49.3 |
| WebView `resultBridge`, including Host fetch | 63 | 67 |
| Paired `resultBridge − nativeFetch` remainder | 16.4 | 19.1 |
| WebView JSON parse / plugin decode | 3 / 1 | 3 / 1 |
| Run Summary React commit / first frame opportunity | 179 / 260 | 248 / 328 |
| Maximum sampled frame gap during Job dispatch | 18 | 28 |

The paired remainder includes Tauri command and JS bridge overhead besides transfer, so it is **not** a pure bridge measurement. Still, the complete measured `resultBridge` median of 63 ms is below the old 240 ms *bridge-only extrapolation*. The earlier P08 optimization hypothesis is not confirmed; no optimization or regression SLA is accepted from these observations. WKWebView advertised `requestAnimationFrame` but not the Long Task entry type (`rafYesLongTaskNo`); unsupported Long Task observation is unavailable, not zero. First-frame opportunity is not proof of displayed GPU pixels. With five cold samples p95 is the maximum; with 20 warm samples it is the 19th ordered reading. Neither has strong tail resolution.

`footprint --noCategories --format bytes` identified the sole newly launched WebContent PID alongside the Host and the Worker. After 21 near-capacity Runs in one Window, current physical footprint was Host 400.3 MiB, WebContent 729.8 MiB and Worker 96.3 MiB, or 1,226.3 MiB together; each process's lifetime peak was 415.7, 778.5 and 136.9 MiB respectively. These per-process peaks did not necessarily occur simultaneously. Retaining many 8 MiB Runs is materially memory-intensive and should be included in a future product budget rather than called a leak from these samples alone.

For two owner Windows and two SF1 eight-table Generate Jobs, [the role-labelled raw sample](parquet-plugin-p09-20260926/ab-process-resources.csv) has 401 unique times at a **measured** median 191 ms spacing. Maximum sampled CPU was Host 5.5%, WebContent-1 14.5%, WebContent-2 17.5%, A Worker 100.1% and B Worker 100.0% (macOS `%CPU`, where about 100% means one logical CPU). Maximum sampled RSS was 122.5, 162.1, 167.8, 381.5 and 387.6 MiB in that order. Both Workers were simultaneously above 1% in 36 samples spanning 6.661 s. After the work, current `footprint` values were Host 46.0, WebContent-1 142.4, WebContent-2 146.0, A 381.3 and B 381.9 MiB, 1,097.4 MiB together; individual lifetime peaks were 51.1, 248.5, 386.4, 381.3 and 382.0 MiB. macOS compression makes RSS and `phys_footprint` different measures. The sample spacing, short overlap and lack of an agreed regression budget limit quantitative claims.

## Acceptance boundary

The local Parquet interface and native matrix is complete on the exact built plugin set. The static compilation model, one app-wide backend process per selected plugin, optional capability model and Session-bound producer rules remain unchanged. Other formats are still development-only. P08 may be reopened only with a new measured bottleneck and an agreed regression budget. Remote Silo validation did not run: [the GitHub Actions job](https://github.com/prisena/prisena/actions/runs/36183320447) never started because of the account billing/spending limit. That is neither a pass nor a source regression. Signing, notarization, distribution and remote-release acceptance remain separate gates.
