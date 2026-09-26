# Local Acceptance

Last reconciled: 2026-09-26. This page indexes dated evidence and defines retest
requirements; editing it does not perform another acceptance run. A pass belongs
to the named source, build selection, application receipt, platform and cases in
its report. It does not automatically apply to a newly built artifact.

The default product is local macOS Parquet inspection, read-only SQL and Parquet
test-data generation. Complete Parquet plugins share the Workbench and have
independent application-wide Worker processes. Basic, verifier, auditor and the
seven other formats require explicit development selections. The current
contracts are [plugin composition](FORMAT_PLUGIN_COMPOSITION.md),
[frontend availability](FORMAT_PLUGIN_FRONTEND_INTERFACE.md),
[native authority/lifetime](FORMAT_PLUGIN_NATIVE_INTERFACE.md) and
[credential vault](CREDENTIAL_VAULT.md).

## Dated acceptance index

| Area and date | Recorded result | Exact scope and evidence |
| --- | --- | --- |
| SDK PR review follow-up — 2026-09-26 | Focused A+auditor native smoke and final automated gates passed | [Review record](research/parquet-plugin-sdk-pr-review-20260926.md), application `6393f233…`: corrected declaration fingerprint, actual Preview oracle, typed catalog, real Open/Preview/Query/Rows and representative light/dark/narrow rendering. Remote CI did not start because of a GitHub account restriction. |
| Current-state cleanup — 2026-09-26 | Focused default Settings/Open/Query/Quit smoke passed | [Cleanup record](research/project-state-cleanup-20260926.md), application `3afe7f43…`: unavailable full engine inventory is explicit, five settings remain visible, Settings starts no Worker, native demo COUNT returns 6000, and Quit reaps processes. It is not a repeat of the SDK variant/performance matrix. |
| Complete Parquet SDK — 2026-09-26 | Passed locally: S00–S05/S07; S06 deferred | [SDK report](research/parquet-plugin-sdk-acceptance-20260926.md): four ordinary unsigned release-profile applications, default/basic/verifier/auditor native workflows, independent output readback, concurrency, loss/recovery, Editor ownership and focused latency/lifecycle measurements. Receipts and sanitized raw samples are linked there. |
| Parquet interface P09 — 2026-09-26 | Passed locally on its own candidates; P08 deferred | [P09 report](research/parquet-plugin-p09-native-acceptance-20260926.md): default/A+B native matrix, wide structures, frozen producer, Query/Generate concurrency, independent readback, loss/retry, detach/return and representative presentation. One-shot Plan import failure used a separately identified test-only bundle. This receipt is not the later SDK receipt. |
| SQLCipher vault — 2026-09-22 | Passed isolated native synthetic-credential matrix and scoped automated gates | [Vault evidence](CREDENTIAL_VAULT.md#acceptance-evidence) and [native receipt](research/credential-vault-native-acceptance-20260922.json): native secure sheets, save, protection transitions, restart locked, wrong/correct password, soft lock, reset/archive and missing-credential state. Ad-hoc application, no live S3 calls or user credentials. |
| Rust Generator scope — 2026-09-20 | Six retained writers' output/validation checks and native choice-list check passed at that baseline | [ADR-0147 record](decisions/0147-retire-non-rust-orc-and-hudi-generation.md): ORC/Hudi writers and helpers retired. Default subsequently narrowed to Parquet. Current Parquet output acceptance is the SDK/P09 evidence above; other writers remain development-only. |
| Remote Paimon Query — 2026-09-08 | Deterministic HTTP and exact pinned Silo round trip passed | [Query acceptance](PAIMON_REMOTE_QUERY_PLAN.md#results): six reference-written fixture trees, logical rows/predicates/aggregates, write/source-change rejection and restart recovery. This predates the credential vault and complete-plugin cutover; it is not fresh remote evidence for the SDK candidate. |
| Remote Paimon Logical Preview — 2026-09-08 | Focused real native Preview and partition-URL follow-up passed; its fresh Silo attempt was blocked | [ADR-0114 evidence](decisions/0114-preview-remote-paimon-logical-rows-through-the-frozen-closure.md#verification-on-2026-09-08): unpartitioned/partitioned logical Preview, no Run, exact Snapshot and repaired signing path. That record's Silo attempt stopped at image-download TLS failures; the earlier Query-only pass does not close this Preview gate. |
| Iceberg/Delta/Hudi — 2026-08-30 | Development debug-bundle local native functional matrix and exact pinned Silo matrix passed | [Archived dated record](research/local-acceptance-history-20260926.md#2026-08-30-iceberg-delta-and-hudi-integration-delta): native pickers, bound revision/account, Outline/Breadcrumb, member Preview, Query/Run, Open Latest and Bottom Panel maximize/restore. This was not a clean AppKit-diagnostics or distribution pass. |
| Paimon deep inspection — Phase 0/1 | Implemented; full workflow acceptance remains pending | [Current phase boundary](PAIMON_DEEP_INSPECTION.md#1-status-and-claim-boundary): complete required-size Browser Mock and real native workflow remain distinct gates. The focused Paimon Query/Preview results above do not complete the larger matrix. |
| Connections and one-path-per-Window — 2026-08-17 | Focused owner-confirmed local native smoke passed | [Archived record](research/local-acceptance-history-20260926.md#2026-08-17-connections-activity-and-one-path-native-window-smoke): peer Activities, inline drafts, Window creation/closure and existing-owner focus. Its later focused Silo-backed Parquet Query/endpoint-stop repair has separate evidence in the same archive. |
| Earlier layout/UI deltas — August to September 2026 | Preserve each dated pass and pending case | [Historical acceptance record](research/local-acceptance-history-20260926.md): per-ADR Browser Mock/native observations. The latest SDK smoke is representative; it did not repeat every size/theme/alignment/title-drag/fullscreen combination. |

Historical evidence remains useful for regression selection. ORC/Avro/CSV and
the table formats do not acquire default-product or fresh native acceptance
from passing full-workspace tests or from another plugin's Parquet pass.

## Outstanding and inapplicable gates

| Gate | Current boundary |
| --- | --- |
| Complete repeated native layout matrix | Not accepted by the SDK work. Representative light/dark, reduced-motion, narrow-window and keyboard cases passed; the full required-size/four-alignment/pointer/title-drag/fullscreen matrix must be recorded when claiming that broader result. |
| Remote candidate/release | Not accepted by SDK/P09 local results. The P09 GitHub Silo job did not start because of the account billing/spending limit; SDK did not rerun remote Silo/release. Earlier real-Silo passes remain bound to their older candidates. The Silo lane and its workflow were removed on 2026-09-26, so a remote claim first needs a real S3-compatible gate again. |
| Distribution signing, notarization and final delivered-artifact audit | No completed distribution acceptance follows from the local unsigned/ad-hoc builds. Preserve separate signature, notarization, shipping-exclusion and exact-byte verification gates. |
| x86_64 native UI | Not exercised by the SDK arm64 native matrix. Passing the engine-free Host graph on both macOS targets is dependency evidence, not x86_64 execution. |
| Unknown-format extension and development-format complete composition | Pending. Parquet insertion/removal and selected-bundle checks do not prove arbitrary-format extension or the other formats' complete native ownership migration. |
| Release latency/memory budget and result eviction | No release SLA or constant-footprint guarantee. SDK S06 deferred eviction/disposal changes: Workbench references retire while native delivered results remain owner-lived. |
| Old Keychain/environment/profile credential gates | Superseded by ADR-0152; not current prerequisites. Saving through the vault does not require a Developer ID or Keychain entitlement. Old failures remain historical, and actual old Keychain/AWS files are not touched. |
| Windows, persistent Sessions/Run history and runtime plugin installation | Outside the accepted product slice, not pending cases to infer from macOS tests. |

## Evidence and scope rules

Record **passed**, **failed**, **blocked**, **not run** or **not applicable** per
case. A blocked external test is not a source pass or a source failure. A
retired feature is not an unfinished current implementation requirement.

Every fresh native record must identify the source revision plus relevant dirty
changes, build configuration, selected plugin identities, prepared/application
receipts, build profile, OS/architecture, fixture identities and observed cases.
Use the [application build plan](APPLICATION_BUILD_PLAN.md) to build and verify
the exact candidate. A changed binary, frontend or manifest needs its own receipt;
reuse earlier observations only with explicit evidence that the relevant bytes
and authority/lifetime behavior are unchanged.

Keep these evidence classes distinct:

- Pure/frontend/Rust tests establish the exercised model or contract. Ordinary
  ignored tests do not pass until their explicit lane runs.
- Selected-bundle and dependency checks establish inclusion/exclusion, not a
  working native picker, Worker or WebView.
- Browser Mock is labelled, source-free presentation evidence. It cannot prove
  native authority, AppKit sheets, process failure/reaping or remote reads.
- Real-package conformance, recorded in the dated reports above, exercised
  native Worker/RPC semantics; that lane was removed on 2026-09-26. WKWebView
  rendering and macOS pointer/Window behavior require native interaction.
- Native functional observations establish only the tested workflow. Independent
  readback verifies generated values; producer reopen alone is not an oracle.
- Measurements name their clock, tracing state, sample count and role-labelled
  processes. CUA-to-AX wall readings are upper bounds, not engine time. Encoded
  payload size, logical references, JS objects and OS footprint are different
  quantities. Do not sum unrelated process-local timestamps or lifetime peaks.

Use isolated, ownership-labelled test roots and synthetic credentials. Restore
changed appearance, reduced-motion and default-plugin preferences; preserve
user data and published outputs. Record application errors separately from known
capture-associated AppKit diagnostics. The 2026-08-30 negative-geometry capture
finding is not a blanket clean-log claim or an exemption for new application
errors.

## Automated gate

From the repository root, the broad local gate is:

```sh
./verify-local.sh
```

The current script checks the pinned Bun version, builds TypeScript/frontend,
runs frontend tests, checks rustfmt, runs locked Rust workspace tests and
warnings-denied Clippy, generates a disposable Parquet fixture, then checks the
diff. It does not open a GUI, perform real S3-compatible acceptance or verify a
signed distribution. The Rust workspace tests are unit tests: integration-test
targets, the package conformance lane and the Silo lane were removed on
2026-09-26.

For plugin composition or SDK changes, include the relevant dedicated gates:

```sh
bun run format-plugins:check
bun run plugin-imports:check
bun run frontend-selection:check
bun run format-host:check
```

Build/verify the selected native candidates through `prisena:build` /
`prisena:verify` as specified by the build plan.

Vault changes require the credential crate, core authority/settings and Tauri
host unit tests plus the native checks described in
[vault acceptance](CREDENTIAL_VAULT.md#acceptance-evidence),
including the exact native adapter when its immutable dependency pin changes.
Remote changes require the applicable contained-provider unit matrices. They
have no automated real S3-compatible lane; record such behavior as not run
unless a native remote check exercises it. Run the checks
appropriate to the change; document omitted required checks rather than
relabelling an older report as fresh.

## Native GUI smoke gate

This is a current retest checklist, not another completed run. Select applicable
cases by the changed ownership/behavior and state the omissions. Use real native
picker/Window actions and the ordinary exact candidate; keep deliberate fault
bundles separate from performance and ordinary-artifact evidence.

### Open, structure and File ownership

- Verify default Welcome/Open/Generate selection agrees with the package and
  registry. Open a local Parquet fixture and confirm source identity, Revision,
  schema/counts and producer. Exercise bounded wide-file paging when structural
  capture or rendering changes.
- Browse Overview, Schema, Row Groups, Column Chunks and Pages through Outline
  and Breadcrumb. Preview uses its File Tab's route/Revision and creates no Run.
  Explicit Introspect loads physical detail; Physical entries is the contextual
  Tool, and Stored payload is the Page's direct child using retained sample
  bytes. Unavailable scopes explain the reason and issue no read.
- Exercise independent same-path Sessions and explicit Open Latest. Latest
  creates a new Session, preserves only validated route/SQL intent and copies no
  old native references or Latest Run. Source changes cannot silently relabel
  old evidence; later live reads reject the mismatched Revision.
- Check native folder ownership when changed: zero/one Root per owner Window,
  another path opens another Window, selecting an existing path focuses its
  owner, and Root refresh/removal does not close or refresh open Sessions.
  Opaque Root/Entry/Cursor references stay behind native path authorization.

### Query, Runs and plugin selection

- Execute read-only SQL against `data`; verify full execution totals separately
  from bounded retained rows and batches. Failed/canceled Queries publish no
  successful Run and preserve prior successful Runs and other Sessions.
- Verify the producer's private Run page list, exact result values and optional
  Plan/Arrow behavior. Default Parquet Plan phases, Raw/Map/Profile and metrics
  use the same execution; missing evidence is labelled and never invented from
  Raw text or a separate Explain.
- In applicable A+B configurations, verify absent capabilities stay visible,
  changing the default affects only new independent work, and existing
  Sessions/Open Latest/Jobs/Runs retain their producer. Basic needs no metadata;
  verifier/auditor need no fabricated default Run pages.
- For loading/deferred-page changes, check first use, visible bounded loading,
  cancellation, local rendering failure and display Retry without task replay.
  Test-only injected fault results must name their separate artifact.

### Lifetime, recovery and concurrency

- Move File/Run Tabs between Panes, split/contract the layout and detach/return
  an Editor Window. Preserve Tab/Run identity, draft/route and retained evidence
  without a duplicate Session, source reread or Job.
- Close one owner while another remains usable. Check last-reference Session
  release, pending-completion rejection and owner teardown. A closed Latest Run
  Tab can legitimately leave the Session's reference; native delivered-result
  retention lasts until owner teardown and is measured separately.
- Terminate only a verified test plugin Worker. Affected Files become lost;
  existing Runs remain readable and another plugin continues. Explicit Retry
  starts a new epoch but does not replay work or reopen a File. Explicit Reopen
  establishes a new Session and rejects stale replies.
- When scheduling changes, prove independent plugin Query/Generate overlap and
  same-plugin admission, with correlated native states rather than approximate
  wall timings alone. Multiple owner Windows reuse each plugin process. Normal
  Quit reaps all task-owned Host/Worker processes.

### Generate and published outputs

- Use a new test-owned output child and verify frozen plugin/options across a
  default change. Check all selected outputs and completion disposition;
  publication occurs together only on success without replacing an existing
  tree. Query and opened source data remain read-only.
- Independently read schemas, exact row counts and representative values using
  the agreed external reader. Exercise Open for each published target and the
  current Reveal binding; a later batch must not grant old Tabs a new output.
- Cover cancel/drain, failure/collision and owning-Window close when changed.
  Closing a generation Tab neither deletes output nor implicitly cancels work.
  Resource limits and task concurrency remain per plugin, with owner-window
  request rules preserved.

### Layout, input and presentation

- For layout changes, use `1440 × 920` and `1080 × 700` in light/dark/system
  appearance, plus the affected narrow/native-size case. Exercise Left, Center,
  Right and Justify Panel Alignments and explicitly record the tested matrix.
- Move applicable fixed Tools among regions with native pointer and keyboard;
  verify region-local visibility, empty drop targets, resize, maximize/restore,
  restore strip, fullscreen/window resize, focus and retained requested layout.
  File and Run contextual Tools remain distinct.
- Verify Tab arrows/reorder, shortcuts, menus, focus return, native title-drag
  regions and control no-drag islands. Check scrolling/overflow, inactive Window
  presentation, reduced motion, accessible disabled explanations and status
  announcements. Inspect WebView and native application diagnostics.

## Credential vault native gate

Use an isolated test application/configuration and synthetic credentials. Follow
[the vault contract](CREDENTIAL_VAULT.md) and its exact dependency/build policy.

- Check master-password setup by default, explicit public-key skip with separate
  warning, native secure credential entry/save and no secret in WebView payloads,
  logs, exports or ordinary configuration files.
- Check both protection transitions, current-password requirements, restart
  locked, wrong-password preservation, successful unlock, cancellation and
  persistent visible weak-mode/unfinished-cleanup warnings.
- Verify lock blocks new acquisition while already-issued task credentials keep
  their accepted lifetime. A local construction Check is labelled as such and
  does not claim real remote connectivity.
- Check reset confirmation/archive, preserved non-secret Connections/Mounts and
  required credential re-entry. Do not read/delete real old Keychain items or
  external AWS files. Corruption or failed unlock cannot trigger silent reset,
  fallback credentials or public-key mode.
- For binding/policy changes, add exact-revision/OCC, cleanup, multi-Window status
  and issued-task continuity cases. The 2026-09-22 smoke's in-flight continuity
  evidence was native/core tests, not a live remote long-running Job.

Developer ID signing is not required to prove local vault storage. Distribution
signing/notarization and remote-service integration remain separate gates.

## Development-format and remote gates

Choose an explicit development configuration before testing a non-default
format. Preserve its format-native Revision/account/member hierarchy and
private-child ownership. Use that format's fixtures and reference values; a
Parquet child's physical Preview must not be labelled merged table rows.
Applicable table checks include containment, exact logical Query, physical
member Preview, Open Latest and rejected stale/unknown object access.

Use [Paimon deep-inspection gates](PAIMON_DEEP_INSPECTION.md), the
[table-format plan](TABLE_FORMAT_INTEGRATION_PLAN.md), and the relevant native
contracts for the changed slice. The full native matrix is still required for
an expanded support claim; automated all-format tests are not a substitute.

Remote work additionally needs current vault-backed or anonymous source
admission, exact Connection/Revision/Mount leases, a real S3-compatible
integration gate and applicable provider checks, positive/negative closure/range
behavior, endpoint-stop/restart and bounded failure/cancellation. The pinned
Silo lane that provided the real S3-compatible gate was removed on 2026-09-26
and must be re-established before a remote claim; the
[Silo and shipping gate](research/silo-integration-and-shipping-gate.md) is its
historical procedure. Follow the
[current remote contract](S3_REMOTE_READING.md); ADR-0152 supersedes historical
Keychain/environment/profile instructions. Never publish credentials or broaden
source/output authority to satisfy a test.

## Sign-off record

Add each new result to a dated report with a short row in this index when it
changes the acceptance boundary. Preserve raw sanitized receipts/measurements
and disclose failures or blocked cases. A doc-only cleanup does not update the
historical tested source, signatures, counts or pass dates.

The complete pre-reconciliation per-ADR checklists and sign-offs are preserved
in [Local acceptance history](research/local-acceptance-history-20260926.md).
Those recorded pass/pending states remain unchanged. Current retesting follows
the checklist above and the exact changed contract rather than resurrecting
retired Page/Tool placements, Query models or credential backends.
