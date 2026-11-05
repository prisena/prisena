# WP-F default-path candidate — gate inventory and native run-sheet

> **WP-L implementation, 2026-11-05:** the old Explorer and fallback selection
> are retired. The mode matrices below retain their original WP-F source and
> observations; they are not commands for selecting a current legacy path.
> Local/S3 always use Browser. Exact `=1` without the LEGACY marker still gates
> optional protocols. Historical dual-path measurement source/results are
> preserved by the [retirement record](storage-browser-legacy-harness-retirement-20261105.md).
> New WP-L automated/native verification is recorded separately; no earlier
> result or the owner's Sleep/Wake exception is relabelled by this change.

Date: 2026-11-03. Base: main `f0f65c4c19f418ed1a57767e98ec7a71a61e52cf`.
This is a prepared implementation and a remaining-work inventory, not a native
acceptance record. [ADR-0253](../decisions/0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md)
owns the process selection and retained protocol opt-in. WP-F merge and WP-L
remain gated by the [execution plan](storage-browser-execution-plan-20261029.md).

Latest checkpoint, 2026-11-05: the integrated D4 candidate has performed default-
mode observations and full combined automated checks. The [partial native
record](storage-browser-default-native-verification-20261104.md) binds the
executed source/artifacts and distinguishes completed cases from the remaining
gates below; it is not WP-F or HD-7 acceptance.

## Accepted default scope and HDFS activation timing

Under the owner's standing recommendation delegation, the coordinator selected
Local/S3 as this WP-F default scope. [ADR-0253](../decisions/0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md)
explicitly refines the timing in [ADR-0245 D-H11](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md):
HDFS remains behind explicit `PRISENA_STORAGE_BROWSER=1` until C1/WP-H2 and its
own default-path native gates are separately closed and a reviewed activation
change admits it. Neither the WP-F flip nor Local/S3 acceptance automatically
qualifies HDFS. Its saved configuration/keytab administration and existing
opt-in source, credential, protection and role gates remain unchanged.

## Automated preflight for this isolated candidate

After replacing the initial hand-written boolean check with the Rust
`StorageBrowserModeResponse` schema, formal `wire:write` and `wire:check` pass
with **123 schemas** on this main-based branch, plus the generated TypeScript
outputs. Both native mode replies retain their scalar JSON boolean shape and
use the generated validator; the frozen Browser contract/wire files are unchanged.

- Schema unit tests: 9 passed; pure three-state selection: 3 passed.
- Tauri production-selection/credential-guard test: 1 passed, with four
  isolated default/0/1/legacy-wins child processes exiting successfully. The
  held-registry assertions establish refusal before registry/vault access in
  non-opt-in modes; opt-in reaches the original lock and is canceled there.
- Existing SFTP/FTPS entry refusal tests: 2 passed; FTPS Mounted Root gate: 1 passed.
- Core, Tauri and schemas lib/tests strict Clippy, Rust format and diff checks pass.
- Frontend build passes (9 dist files, no mock recording); 50 focused tests,
  628 assertions pass. No UI, external fixture or native App was started here.

The initial pre-wire-fix results are preserved separately on the verification
host and are not presented as validation of the final generated-response source.
Full combined checks, independent review and the native gates below remain
necessary before merge. These selected checks do not close WP-F or WP-L.

## Prior observations to retain

The following actual native observations already exist on the verification
host in `/private/tmp/prisena-storage-completion/native/ui-observations.json`.
Their original source labels and numeric reports remain authoritative; the
WP-F patch does not relabel them as runs of its own source or artifact.

| Existing source/scope | Actual result | Boundary |
| --- | --- | --- |
| `a8d8612d`, opt-in Local | Real folder rows, row recognition/Open; creation, case-only and NFC→NFD spelling changes appeared automatically. | Existing Local workflow, not a new default-mode run. |
| `a8d8612d`, opt-in Local | Closed Root retained its File, completed COUNT=6,000 Run and working Preview 0–49. | Root/Session/Run lifetime already observed. |
| `a8d8612d`, opt-in Local | 50-row windows, More and Earlier worked under the 10,000-entry scan limit. | No full-directory sort/index claim. |
| `a8d8612d`, opt-in S3 | Background metadata update preserved keyboard focus; complete three-entry prefix rename removed the old name and added the new one. | Large unordered/truncated negative proof was not claimed. |
| `a8d8612d`, opt-in vault | S3 paused with retained rows and no repeated unlock sheet; 609.9 s observed 0 requests, while Local changes continued. Original S3 lease still served explicit foreground browsing; unlock recovered background LIST before another browsing gesture. | No lost-unlock-hint fallback claim. |
| `a8d8612d`, opt-in slow S3 | Root close retained other-Window backend work and no late rows; a separate post-close 412 s window had 0 requests. | Whole pre-close count included an unattributed normal LIST; no stronger timing inference. |
| `69eceba8`, legacy comparison | Actual Web Inspector reload returned navigation type `reload`; locked saved-lease browsing continued. | Only the legacy half of the reload contrast. |
| `d78db649` / `de9e3fb4`, combined | S3 real Parquet Open: 6,000 rows / 12 RG, Preview and COUNT=6,000; Root close retained File/Run. Later marker/rebind and ordinary Local row Open are in the committed WP14 record. | Displayed query durations are not performance samples. |

The committed [WP14 owner record](storage-browser-layout-owner-native-acceptance-20261103.md)
retains source/artifact hashes and the actual 400×270 point minimum and
System/Light/Dark observations at d78. It closes that finite layout checklist,
not all source-specific default-switch gates. Its later clean records supersede
earlier aggregate `remaining` arrays within their scope. SFTP/FTPS ordinary
Open Copy and SQL now work, but changed-trust, disconnect/recovery and full
source-specific acceptance remain separate; these protocols stay opt-in.

`native/mounted-network-volumes.json` recorded zero SMB/AFP/NFS volumes.
WP8 step 6's mounted-network-volume case was not applicable to that recorded
machine state. It does not require provisioning a new network volume to finish
this run; if the current machine now has one, use the existing checklist.

## Owner-directed verification exception, 2026-11-05

The owner explicitly instructed “不用检测这个能力了，跳过吧” for the requested
system Sleep/Wake check. Do not request that scene again for this task or count
it as passed. It is excluded from this task's completion gate; the implemented
behavior and its unverified native scope remain unchanged. No other Must,
protocol, Reader or release gate is waived. Accepted decision bodies are not
rewritten by this task-specific instruction.

## WP-F gate resolution, 2026-11-05

1. The actual nonempty Local delivery-in-flight reload now has a positive D4
   record: real Patch6 paused before application (GUI0), mutation while paused,
   temporary-breakpoint deletion, actual CmdR/new document and stable seven
   current rows with no old marker. The independent Spec review found no extra
   syscall-barrier requirement in WP7. Earlier empty/status preparations are
   excluded. The record also supplies S3 locked document reload, committed
   access A→B→A and reload with zero requests until explicit activation, and
   approved ordinary WP3 cleanup. Slow S3 Window-close/revocation repeats keep
   their Extended category. Final whole-change review remains below.
2. Retain the owner-directed Sleep/Wake exception above as not run/not passed.
   Review the remaining Local/S3 appearance/focus scope against the actual D4
   checks and explicit unchanged-module comparison in the partial record. Prior
   native observations keep their original source/artifact identities; no fresh
   whole-app or minimum-window run is inferred from a Git identity.
3. The actual Local and remote ≥100,000-entry owner feedback is now received:
   both finite workflows were acceptable, and Local coverage disclosure was
   clear. The [index-demand checkpoint](storage-browser-index-demand-decision-20261104.md)
   records the current no-go without permanently ruling out future demand.
   Published WP-P comparison records Local reach5,000→10,000 with the same
   APFS unordered sequence, and S3 reach100,001 versus the old20,000 cap; the
   compatible prefix/object defect was repaired by PS-B (#950). The coordinator
   retains the published parity conclusion and production D8 policy, with no
   unresolved Local/S3 parity regression identified. Ring CPU remains source-
   bound component evidence, not native first-frame qualification or index
   authority; broader WP13-M measurement/qualification remains separate.
4. Integrated D4 full preflight passed: 4,580 reported Rust passes/zero failures,
   91 ignored; strict Clippy, wire125 schemas/3 outputs, Host graphs and format,
   plus the unchanged frontend's 2,823 Bun passes and checked native build.
   The #975 integration guard gap was reproduced and repaired as recorded below.
   Default-mode UI and external quiet counters were actually observed. The
   linked process record now supplies actual `=0`, `=1` and legacy-wins cases:
   legacy Local Open/Preview and protocol refusals, plus opt-in NN verification
   and first HDFS window. Final independent whole-change review remains. These
   selection cases do not qualify HD-7 timers or Reader behavior; HDFS keeps
   explicit `=1` and separate role gates.

### HD-6 integration audit before WP-F merge

The concrete `#975` source (`d6ce448c`) adds routes absent from this candidate's
main base. Rebase/integration must review these names, not only replace current
main's `enabled()` occurrences:

- `src-tauri/src/remote_roots.rs`: `open_mounted_root`'s HDFS dispatch,
  `open_hdfs_mounted_root`, `check_hdfs_mounted_root` and the native capture/
  unlock continuation. Both HDFS entry commands must refuse the default mode
  before the unlock/capture work can lead to acquisition or NN activity.
- `src-tauri/src/connection_runtime.rs`: `mounted_root_action`'s HDFS capture,
  `hdfs_mount_scope`, `hdfs_browser_runtime`, `hdfs_browser_budget` and
  `begin_hdfs_browser_discovery`; also all `hdfs_connection_check_target`
  call sites, including the rechecks inside an already-admitted operation.
  Keep explicit protocol admission at original caller entry and before actual
  Browser preparation; a hard-coded `true` recheck cannot mint new admission.
- `src-tauri/src/host.rs`'s `BrowserMountAccess` HDFS adapters, then
  `application/source.rs`'s HDFS branch and
  `application/hdfs_source.rs::prepare_hdfs_source`: trace the actual native
  registry and driver factory so deferred observe/reload cannot substitute
  global Local/S3 Browser selection for HDFS protocol admission.

Repeat the fresh-process default/0/1/legacy-wins matrix against the integrated
source, including direct HDFS Root Check/Open/deferred calls and the fixture's
KDC/NN quiet counters. Keep existing original-operation continuation, scope/
Revision/ABA fences and C1/C2 gates; this audit is not permission to rewrite them.

Extended run-sheet cases (other slow-S3 close/revoke variants, AWS ordered range,
network faults and lost-hint fallbacks) retain their stated evidence categories.
Do not silently relabel every Extended case as a new Must gate or mark unrun
cases passed. The accepted WP-P parity rule and outstanding real defects still
apply.

## Native default-mode smoke after the above gates

Use the isolated owner-session profile and preserved App/Worker pair. Record
commit, build selection, hashes, macOS and actual startup environment; no secret
or personal browsing content belongs in the record.

| Process selection | Expected native behavior |
| --- | --- |
| Both variables absent | Explorer uses Storage Browser; Connections keeps S3 usable, existing SFTP/FTPS rows read-only and HDFS Check unavailable. Direct mutation/trust/credential/Check/Mounted Root commands refuse unadmitted protocols before a sheet or network call. |
| `PRISENA_STORAGE_BROWSER=0` | Legacy Explorer; old Local/S3 workflow remains usable. New Browser commands refuse. |
| `PRISENA_STORAGE_BROWSER=1` | Existing explicit protocol path remains available with its current credential, trust and HDFS role gates. |
| `PRISENA_STORAGE_BROWSER=1`, `PRISENA_STORAGE_BROWSER_LEGACY=0` | Legacy wins. Protocol operations refuse as in legacy, despite `=1`. |

In the default process, open the disposable Local fixture, observe a local
change, open the canonical Parquet and retain its File/Run after Root close.
Open the S3 fixture, page/focus, verify a background refresh and locked-vault
pause/resume using the already-saved synthetic credential. Verify real document
reload retains no stale lease or late rows. Check Local/S3 at actual minimum
size and required appearance modes, recording only newly performed observations.
Normal quit must retire the actual process pair before changing process modes.
Inspect any preserved bundle's `LSEnvironment` too: an old acceptance bundle
that injects `PRISENA_STORAGE_BROWSER=1` cannot be called a default-mode run
merely because the launching shell omitted that variable.

Default-mode smoke is recorded against the final integrated candidate; passing
opt-in evidence alone does not create it. Once WP-F is merged and this default
workflow passes with no unresolved parity regression, prepare WP-L separately.
The explicit HDFS/SFTP/FTPS boundary survives deletion of the legacy fallback
until its own policy and native gates permit a change.


## HD-6 integration guard correction, 2026-11-04

Rebase onto main `d2e4d32d` exposed the audited gap: HDFS Root Open/Check still
used the general `enabled()` selection, and deferred native adapters had no
narrow protocol guard. No candidate App was launched. The in-progress build
was stopped before native acceptance, preserving its failed-build log.

The native Root commands now require explicit opt-in. HDFS-only Mount capture,
scope, preflight, budget, shared runtime startup and both initial/delayed
discovery preparation check the same frozen narrower decision. Connection Check
rechecks carry it rather than hard-coded `true`; the original operation,
Revision/ABA, activation and budget checks remain. The generic Core test ports
receive no product-mode boolean or new source authority.

A real fresh-process default/0/1/legacy-wins regression first failed at the
held-registry preflight (exit101). The repaired matrix verifies actual HDFS
Mount capture refusal outside opt-in, zero keytab reads, refusal before held
registry access and a dormant shared runtime. In opt-in, the same calls reach
the original held lock. The original unlock/ABA tests retain every assertion
and run in explicit-opt-in child processes. All15 native registry tests and
Tauri lib/tests strict Clippy pass. The later clean D4 combined checks and
actual default-mode protocol refusal/quiet window are recorded in the linked
partial native record. Other process selections remain pending; the correction
alone does not close WP-F or authorize default HDFS.
