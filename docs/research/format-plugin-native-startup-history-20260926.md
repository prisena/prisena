# Native interface and startup migration history, archived 2026-09-26

This record preserves dated checkpoints and acceptance evidence previously
embedded in the active native/startup contracts. Its statements describe their
recorded migration stage; references to subsequent work, one aggregate package,
old defaults or incomplete Parquet acceptance are historical, not current
instructions. No original measurement or receipt has been reclassified.

Current contracts are [the native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md)
and [startup and availability](FORMAT_PLUGIN_STARTUP.md). Current complete
Parquet composition and authoring are described in
[composition](FORMAT_PLUGIN_COMPOSITION.md) and [the SDK](FORMAT_PLUGIN_SDK.md).
The later [P09 native acceptance](parquet-plugin-p09-native-acceptance-20260926.md)
and [SDK acceptance](parquet-plugin-sdk-acceptance-20260926.md) record their own
exact candidates, coverage and remaining limits.

## Native interface migration checkpoints

> **Current Parquet plugin packages (map #422, 2026-09-25):** each selected
> Parquet plugin compiles only its own adapter source into its own package and
> process:
>
> - `parquet_adapter.rs` for the default plugin;
> - `parquet_basic_adapter.rs` for the non-shipping Open-only plugin;
> - `parquet_verifier_adapter.rs` for the non-shipping verifier.
>
> Plugin-neutral Worker glue lives in `parquet_plugin_support.rs`. A Job's
> result allowance is the smaller of its operation's declared maximum and its
> frozen `resultPayloadMib`. Query operations declare the 64 MiB contract
> ceiling and every other operation 2 MiB
> ([#498](https://github.com/prisena/prisena/issues/498)). The checkpoints
> below are dated history. P09's [local native matrix](parquet-plugin-p09-native-acceptance-20260926.md)
> covers the final default/A+B packages, independent process failure/retry,
> simultaneous Jobs and bounded readback; distribution remains separate.

> **Parquet process checkpoint (#404):** the application build now gives each
> selected Parquet plugin its own immutable package identity and backend
> process, compiled from the generated factory table. The existing Host owns
> one shared registry across Windows; each plugin separately owns scheduling,
> retained state and its resource limits. Source/output authority, owner
> checks, complete publication and exact epoch fences are unchanged. Legacy
> development formats retain their aggregate Worker. Default settings and
> complete frontend ownership are still subsequent ADR-0151 work.

Worker Job settings retain the common committed document revision, but each
registered plugin independently acknowledges it. Dispatch checks only that
producer's acknowledged revision and exact epoch. Control acknowledgements run
independently, and registration performs no RPC while holding the application
registry lock. A failed or slow plugin can leave the aggregate Settings notice
pending without blocking another plugin that has acknowledged the revision.

> **Provider-routing checkpoint (ADR-0151 / #402):** the native Host can admit
> explicitly selected Parquet providers with overlapping private operation,
> Job, Session and Run identities. A validated inventory selection is frozen
> before source acceptance and lazy startup. Session-derived operations retain
> their original provider and exact live epoch. Public Job/Run handles are
> Host-owned; Worker Job IDs remain private RPC/evidence identities. The Tauri
> result envelope exposes a bounded `workerJobId` only to correlate its strictly
> decoded private evidence; it is never accepted as dispatch authority.
> Worker response correlation violations fence that connection, while an invalid
> caller receipt is rejected without stopping a healthy Worker. Production
> packaging still contains one Default Worker; independent plugin packages,
> capability manifests and default-selection UI remain later ADR-0151 work.

> [!IMPORTANT]
> **Accepted target, implemented and cut over on 2026-09-20 by
> [#322](https://github.com/prisena/prisena/issues/322).** ADR-0139 through
> ADR-0146 define this interface. The single featureless host
> (`crates/prisena-core/src/host.rs`) owns the independent per-entry
> supervisor, bounded capability-directory read/retry commands, the
> application-wide revision event and the generic Job/Session/generation
> command surface; every per-format Tauri command, `embeddedMigration`
> provider and static dispatch path is gone. The Worker uses the exact
> Protobuf descriptor identity and two bounded tonic/prost gRPC connections
> over inherited Unix streams; the non-shipping lifecycle adapter exercises the
> bounded asynchronous Job scheduler, cancellation, result store and owner
> release, and the build-selected production adapters of `prisena-default-worker` ship
> on that runtime. The lifecycle adapter owns a complete retained Session
> arena, enforces its frozen Open Budget, reports scoped retention, and
> projects bounded Overview/Structure/Outline pages without source reads. The
> host exposes only Window-owned opaque Session handles, combines strict
> private decode acceptance with idempotent receipt/attachment, retains
> File/Run references, and releases the Worker Session in the background after
> the last reference.
> Session Query resolves through that Session's Inspection owner, freezes
> a declaration-validated engine settings snapshot in the gRPC Job, and
> validates a bounded immutable Run envelope before attachment. When public
> Query is selected, the Default Format Worker executes DataFusion against its
> Session provider, fully drains results and reports independent native plan
> and metric outcomes. DataFusion may remain an internal Open dependency when
> public Query is absent.
> Generate carries one native-path create-only grant into a Worker-owned
> mode-0700 staging transaction, reports an honest publication disposition and
> returns a bounded relative-path envelope. The host installs one current
> Window binding before receipt and resolves its opaque Open/Reveal actions
> after Worker loss. The non-shipping lifecycle adapter proves all eight fake
> output shapes and sequential direct fake ORC/Hudi helpers as dated foundation
> evidence. [ADR-0147](../decisions/0147-retire-non-rust-orc-and-hudi-generation.md)
> retires the production ORC/Hudi Generate Functions and helper closures;
> the default build includes only Parquet inspection, Query and the Parquet
> writer under [ADR-0149](../decisions/0149-focus-the-default-product-on-parquet.md).
> Other format adapters and writers remain explicit development selections.
> The host and runtime implement exact local/remote source grants,
> post-capacity credential request/supply, expiry/read gates and correlated
> Connection Revision revocation with epoch failure on a missing
> acknowledgement; the host's own remote surface is engine-free S3 discovery
> (ADR-0140), and object bodies are read only by the Worker.
> `prisena-default-worker` owns one executable and exact internal format-feature
> closures selected by [ADR-0148](../decisions-archive/0148-select-first-party-format-capabilities-at-build-time.md),
> with Query and each Rust writer selected independently. Internal DataFusion
> may remain for Open when public Query is disabled. Catalog validation occurs
> before Hello; the built package is the one provider of each selected format.
> The frontend capability store and availability presentation are implemented.
> Signing, notarization and remote release acceptance are not claimed; the
> dated routing evidence and limits are below.

## Startup migration checkpoints

> **Package/process checkpoint (#404):** build-selected Parquet plugins now
> receive separately compiled packages and inventory entries. Each uses the
> existing application-level lazy supervisor: concurrent first requests join
> one process, Window-owned Sessions share only their plugin's connection,
> and loss/retry/shutdown remain isolated by provider and epoch. The default
> selects one full Parquet plugin; the explicit two-plugin development
> configuration also selects an Open-only verification plugin. Other formats
> retain one legacy development Worker. The real package test in
> [Application Build Plan](../APPLICATION_BUILD_PLAN.md) verifies process sharing,
> loss isolation, explicit recovery and reaping; the complete GUI matrix
> remains #410. Earlier one-Default-Worker statements below are cutover history.

> **Provider-routing checkpoint (ADR-0151 / #402):** trusted inventory may name
> multiple Parquet providers. Selection is qualified by the stable Worker group
> and fixed inventory entry; `ValidatedOperationSelection` cannot be fabricated
> by a renderer or reused across supervisor inventories. Selecting an operation
> does not start its process. The accepted selection survives lazy startup;
> starting another provider cannot capture the pending request. Unqualified
> lookup rejects multiple candidates even when only one is healthy. The other
> formats retain their existing single-owner admission rules. This is routing
> infrastructure; the normal application build still packages one Default Worker.

> [!IMPORTANT]
> **Native availability and frontend implemented; product cutover landed on
> 2026-09-20 by [#322](https://github.com/prisena/prisena/issues/322).**
> The single featureless host validates the build-selected inventory before a
> renderer exists, verifies entries independently, starts eager and first-use
> lazy Workers, publishes the bounded revisioned capability directory, keeps
> offline recognition, isolates epoch loss and supports exact-revision retry.
> The inventory names exactly one provider for each selected public format:
> one `prisena-default-worker` package with independently selected Rust Generate
> Functions under [ADR-0148](../decisions-archive/0148-select-first-party-format-capabilities-at-build-time.md);
> no `compatibility-all` or `selected-worker` composition and no
> `embeddedMigration` entry exists in the source tree. The observable frontend
> store, Status Bar recovery surface and lost-Session presentation exist in
> the frontend.

## Startup artifact evidence from 2026-09-20

The 2026-09-20 [cutover PR #344](https://github.com/prisena/prisena/pull/344)
passed prepared startup admission and wrote dev-profile prepared receipt
`d4ab74e6…` and release-profile prepared receipt `b7be43c7…`; its arm64
application receipt was `9dc91173…`. The
subsequent [build-selection PR #355](https://github.com/prisena/prisena/pull/355)
passed default and Paimon-only startup admission and application builds under
the v3 plan/receipt schema. These are artifact and process checks, not proof
of a current native WKWebView interaction matrix or x86_64 application receipt.

## Native implementation and acceptance record from 2026-09-20–21


The implemented Worker seams cover exact dual-lane/epoch admission, package
and protocol faults, source/credential/revocation, Session publication and
receipt/expiry, cross-Window scheduling and cancellation, selected Query and
Generate, frontend availability/retry and owner/process teardown. Evidence
for a build or Browser Mock does not imply a native acceptance pass.

The [Application Worker Cutover](../decisions-archive/0144-build-one-default-format-worker-with-the-application.md)
happened once, on 2026-09-20 by
[#322](https://github.com/prisena/prisena/issues/322), after all eight
adapters landed. It removed `compatibility-all`, `selected-worker`, static
direct dispatch, `embeddedMigration` and host format/engine/writer/helper
dependencies in the same product switch. No shipping format mixes providers
or falls back to static execution; rollback is an exact source revert plus a
rebuilt prior artifact/receipt through the build plan, never an in-process
fallback.

| Dated evidence | What passed | Limit |
| --- | --- | --- |
| [Cutover PR #344](https://github.com/prisena/prisena/pull/344), merged as `cfc058d86664e585b28075a3fcdc2aef885c9e4c` on 2026-09-20 | 760 Rust tests (4 ignored), 1,849 frontend tests, fmt/Clippy/typecheck/build, engine-free Host graph on both macOS targets, dev-profile prepared receipt `d4ab74e6…`, release-profile prepared receipt `b7be43c7…`, arm64 application receipt `9dc91173…`, and the required-size light/dark four-alignment Browser Mock matrix. Its pinned Silo CI gate passed. | The author could not run Docker locally; the CI result is separate from that local environment. The then-bundled ORC/Hudi helpers were retired later by #353. |
| [Cleanup PR #353](https://github.com/prisena/prisena/pull/353), 2026-09-20 | Removed production C++ ORC/JVM Hudi generation while retaining their Rust inspection and Query routes; six Rust writers remained. | Older fake/helper lifecycle tests are historical only. |
| [Build-selection PR #355](https://github.com/prisena/prisena/pull/355) and [frontend-pruning PR #356](https://github.com/prisena/prisena/pull/356), 2026-09-20 | Default and Paimon-only development-profile `.app` builds and exact receipts, final default `prisena:verify`, 1,853 frontend tests, selected-format Rollup module audit, and #355's pinned Silo CI gate passed. | Paimon-only Inspect and Generate bundles prove selected frontend roots; they are not a full native interaction matrix. |
| Focused current multi-owner and availability checks, 2026-09-20 ([test-fixture PR #357](https://github.com/prisena/prisena/pull/357), merge `90c5d36b0f055421e1bf7432c196ef8b0505420f`) | The complete `availability_supervisor` target passed 9/9 after aligning its fixture with current selected Functions; `parquet_worker::public_worker_keeps_windows_independent_and_rejects_revision_drift` passed 1/1 with `format-parquet,query,generate-parquet`. | These prove the tested Worker owner/revision isolation and supervisor recovery, not native multi-Window focus, picker or teardown behavior. |
| [Parquet Preview PR #361](https://github.com/prisena/prisena/pull/361), 2026-09-20 | Random-access/local preview parity passed for File, Page, Column Chunk and Schema Field scopes; 62 Parquet, 7 Worker and 31 frontend tests passed. A rebuilt, verified arm64 release app (application receipt `359004a9e6efe4141904ca1668ff9eab84f68fe8f053fbaea4efec61c683ef3a`) showed 128 rows under one `vendor_id` column in native WKWebView for `prisena-demo.parquet` Data Page #1, after the prior row-width mismatch. | Focused Parquet Preview path only; other format routes and the full native interaction matrix are not established by this check. |
| [Worker retry PR #362](https://github.com/prisena/prisena/pull/362), 2026-09-20 | 87 core tests passed. A verified local arm64 release integration build containing #361 and #362 (application receipt `cfa309e6be1eace7b4ae5c9d7ac69fccc08c0640f778d39e4816268c99a33271`) passed two native Worker-termination/Retry cycles: lost-Tab Reopen succeeded; ordinary Open succeeded as the first request after another Retry; the prior Session remained lost until explicit Reopen. | The integration build is focused native evidence, not a complete close/retry/quit matrix or a distribution artifact. |
| Paimon inspection-only native smoke, 2026-09-20 | `build-configs/paimon-inspect-only.json` produced verified arm64 application receipt `0d29b64536138650e289c0c25cdb3369a5752ac43a118942879011431e6e4bca`. The inventory selected only Paimon and 20 Paimon-owned Functions, including private Parquet/ORC/Avro child readers; the frontend module audit retained Paimon and its child views while removing unselected standalone format roots. Native WKWebView opened `append_only` and previewed five logical rows; nested Parquet, ORC and Avro files exposed native structure and physical-row Preview. Two real Windows owned distinct Roots and Sessions with one unchanged Worker PID/epoch: selecting Window A's Root from B focused A, closing B left A's Preview callable, and application quit reaped the Worker. | This build still exposed a disabled Parquet `Open File…` menu action and ambiguous Query wording; those findings need a fixed-bundle recheck. The smoke does not cover the full interaction matrix or distribution. |
| Paimon inspection-only entrypoint recheck, 2026-09-20 | The corrected arm64 release app (application receipt `ae023451c4380d37ba4f5f8c465e6dd0489ae08b566bd3003362256665297204`) passed `prisena:verify`. In native WKWebView, the File menu omitted unselected Parquet `Open File…`, Settings omitted Query Engine and returned no result for the Query-only `queryConcurrency` or Generate-only `generateConcurrency` controls while retaining `openConcurrency`, and `append_only` opened with five logical Preview rows. Bound Revision separately showed an eligible table Query provider and public Query omitted from this build. The earlier corrected receipt `dc72b3d8…` also showed that `⌘O` created no picker or error Tab. | This focused recheck does not repeat the full child-format or two-Window matrix on the final artifact; those paths were exercised on the preceding pre-fix receipt. It is neither an x86_64 nor a signed/distribution acceptance. |
| Default composition regression, 2026-09-20 | The restored all-format arm64 release app (application receipt `92bf45d3137466a4b7d6366e07ae368c093abbf6e3297bd6e2124fb04f46a054`) passed `prisena:verify`. Native WKWebView listed eight inspection targets and Generator, retained Parquet `Open File…` in the File menu, and displayed the Query Engine Settings domain. | This is a focused entrypoint check, not a repeat of every format, Query or Generate interaction on the restored artifact. |
| Default local cutover path, 2026-09-21 | On the same `92bf45d3…` arm64 release receipt, native folder and file pickers bound `test-data` and opened Parquet; Explorer independently opened CSV and ORC. All three exposed format-native structure and real Preview rows. Parquet Query returned 6,000 for `COUNT(*)` and 1 for `MIN(vendor_id)`; the old Run retained its SQL/result, with readable Raw Plan and Arrow batch. Generator published a five-row REGION Parquet file in a fresh `/private/tmp` tree, while an SF1 LINEITEM batch was canceled during preparation with no published child. Closing a CSV Tab, a Run Tab and a second Window left the first Window's ORC Stripe Preview callable on the same Worker PID/epoch. Terminating only that Worker made File Sessions lost but kept the delivered Run readable; explicit Retry started epoch 2, same-slot Reopen restored the Parquet File Tab and its SQL draft, and ordinary Open succeeded. Normal application Quit reaped the Worker. | The Published outputs table clipped its inline Open column at ordinary 1204px and zoomed 1396px widths, so the published REGION file was opened and previewed through the native File picker instead. This path does not cover every format, startup-phase fault, theme/alignment, x86_64 or distribution gate. |
| Published output Open repair, 2026-09-21 | The corrected default arm64 release app (application receipt `9dfe91d5edece0405984446343e09278834c99942ae29a931283ec9a70ca1763`) passed `prisena:verify`. At the ordinary 1204px native window width, the Published outputs Open button was visible inside its card; clicking `Open region · Parquet` created a new File Tab for the published file, whose five declared rows and `0–4 of 5` Preview were readable. Normal Quit reaped the app and Worker. | This is a focused correction of the clipping seen on `92bf45d3…`, not a replay of that receipt's entire cutover path or the minimum-size/theme/fault matrix. |
| Additional local format routes, 2026-09-21 | On the same `9dfe91d5…` arm64 receipt, native pickers opened a standalone Avro OCF file (one Header, one Block, one Preview row), Paimon `append_only` (Snapshot 2 and five logical Preview rows), Delta `table-with-dv-small` (Version 1, one active file, one Deletion Vector and ten physical file rows), Iceberg `native-v2` metadata JSON (Snapshot 41 and three physical file rows), and Hudi V6 COPY_ON_WRITE from an isolated extraction of the tracked archive (latest completed Instant, two `id IN (1, 4)` Query rows and four physical base-file rows). | Delta/Iceberg/Hudi physical file Preview reused a Paimon-specific note, and Hudi File Group/Slice listing rows advertised no-op Open actions. These findings need a corrected-bundle recheck. This pass is not an all-format or minimum-size/theme acceptance on one artifact. |
| Table child presentation recheck, 2026-09-21 | The corrected default arm64 release app (application receipt `e3febeb48abf4a74319d1974d1cb46a7c59ced4ff9ce9bd3a58c11f0b6ee85e8`) passed `prisena:verify`. Native Delta active Parquet Preview still returned ten physical rows but now described file rows without Paimon terminology. Hudi File Groups and File Slices showed their retained identities without a no-op Open; the real Active Base Files link still reached Parquet Row Groups and a four-row physical Preview with the generic note. Paimon child Parquet Preview retained its format-specific system-column explanation. Normal Quit reaped the Worker. | This focused native recheck covers Delta, Hudi and Paimon presentation. Iceberg's same generic copy is covered by the shared rendering regression, not a repeated native Iceberg Open on this receipt; minimum-size/theme/fault and distribution gates remain separate. |
| Forced narrow macOS tile, 2026-09-21 | On the same verified `e3febeb4…` arm64 app, Window → Move & Resize → Left produced an observed 768×845 window. Worker status opened before and after lazy start, showing eight selected formats and the ready epoch. A new REGION Parquet batch published in a disposable `/private/tmp` tree; its visibly rendered inline Open control created an independent five-row File Tab, whose Preview returned `0–4 of 5`. A Query in that Session returned `COUNT(*) = 5`. A native picker then opened `prisena-demo.parquet`; Row Group 0 → `vendor_id` Column Chunk 0 → physical Page #1 Preview reported one `vendor_id` column and `0–49 of 128` Page rows without a row-width error. The window returned to its previous size, normal Quit reaped the Worker, and the disposable output was removed. | macOS tiling forced the width below Tauri's configured 1080px minimum while height remained above its 700px minimum; this is a 768×845 stress check, not exact-minimum acceptance. Computer Use AX clicks on some visible table cells reported `cannotClickOffscreenElement`; pointer coordinates activated them. Keyboard/VoiceOver reachability, clean console, light/dark and four-alignment native matrices remain unproved. |

The [source-revert and rebuilt-artifact rollback record](application-worker-cutover-rollback-20260920.md)
compares the pre-cutover artifact with a cold rollback. Its one non-identical
`Assets.car` is an unchanged `actool` reproducibility limit, not proof of a
Worker byte drift. The dated arm64 checks above cover the local
picker/Open/Query/Generate/cancel/close/retry/quit path and the repaired
Published-output Open, but do not make a complete all-format, startup-fault,
minimum-size/theme/alignment or accessibility matrix on one final artifact.
There is no x86_64 application receipt or signed/notarized or remote-release
acceptance.

Browser Mock and isolated gRPC tests are supporting evidence only. Earlier
helper tests are historical and do not prove current ORC/Hudi generation.
Prisena remains a local macOS inspection application under development; signing, notarization and
remote/distribution acceptance remain separate and unclaimed.
