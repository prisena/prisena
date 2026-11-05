# Storage Browser default-mode native continuation, 2026-11-04

Status: **scoped Local/S3 default-path native record**. The
[final standalone verification](storage-browser-default-final-verification-20261105.md)
records the prescribed checks and owner-directed exception. This record retains
the executed Native source/artifact identities. HD-7 and Reader acceptance remain
separate; this is not whole-app, release or unrun-cohort qualification.

## Executed source and environment

- Source: `d4b671757d327be30cb78147e9e5e2b5664b6cb2`, clean combined default-path,
  calibration and native HDFS admission-guard candidate.
- Dedicated identifier: `app.prisena.sb-resume-hd3-20261102`; debug,
  `build-configs/all-formats-development.json`, checked normal frontend.
- Host SHA-256: `8291274bed50f04d729bc54a794f9dbd7a996d5480a898bf55491c58765adf57`.
- Worker SHA-256: `f53315ed633a9387b8afe3e34bff2e87606e094fd85432ade33d837f0cc238f0`.
- macOS 27.0.1, arm64, existing external display. Both Browser environment
  variables were explicitly absent at launch; the preserved Info.plist contains
  neither in LSEnvironment. Later documenting commits are not relabeled as
  executed artifacts.
- The existing isolated master-password vault, six Connections and twelve
  Mounts were retained. The owner entered the password only in native sheets;
  no credential value or keytab content belongs in this record. After the
  explicitly approved disposable WP3 cleanup, five Connections and eleven
  Mounts remain; the other saved configurations and credentials were retained.

Full combined preflight passed: 4,580 reported Rust passes, zero failures,
91 ignored; strict Clippy, wire125 schemas/3 outputs, both Host graphs and
format. The unchanged frontend blobs passed 2,823 Bun tests and the native
hook's checked build. These checks do not supply native acceptance by themselves.

## Default protocol boundaries and directory feedback

HDFS Check and all Mounted Root Open buttons were disabled. SFTP/FTPS Check,
Edit, Add Path and Open were disabled, with explicit opt-in disclosure; saved
trust data remained and no last match was reported since startup. A 1,836,490 ms
external HDFS observation window contained zero KDC, NN or DN activity and zero
namespace/atime changes;611 internal DN heartbeats were separately excluded.
This is a quiet-window duration, not operation latency or a forced-IPC test.

The Local100k fixture contained exactly100,000 ordinary files:99,999 empty text
placeholders plus one fixed346,300-byte Parquet copy. Native More/Earlier moved
bounded50-row windows, with item-limit/restart disclosure. The owner directly
answered that disclosure was clear and the workflow acceptable. The earlier
remote SFTP100k answer retains its own9665 source. See the revisitable
[index-demand checkpoint](storage-browser-index-demand-decision-20261104.md);
no full traversal, latency distribution or index authority is inferred.

## Real Local and S3 data

The Local copy and `s3://owner/oracle/prisena-demo.parquet` each actually opened
as6,000 rows/12 Row Groups. Preview displayed0–49 of6,000; read-only
`SELECT COUNT(*) AS n FROM data;` succeeded with6,000. Query durations displayed
by the UI are not performance samples. Closing Local100k retained its File and
Run; returning to Overview displayed the retained Preview. File/Run retention
through WebView document replacement is not claimed from this observation.

The anonymous WP3 S3 Root also browsed while the vault was Locked, and its
normal Root close displayed No Folder Opened. After the owner explicitly
confirmed deletion, the native final confirmation removed that anonymous
Connection and its one Mount. Settings committed with five Connections and
eleven Mounts; no fixture object was deleted. The reopened S3 File and completed
6,000-count Run remained usable after Root close and Connection cleanup.

## Background update, vault lock and actual reload

S3 `meta/a.csv` changed10→1,011 bytes in the controlled fixture and updated
without refresh; exact keyboard focus stayed on a.csv. Lock new credential use
kept retained rows and then displayed CredentialUnavailable, without an unlock
sheet. The fixture's subsequent2,022-byte value remained unfetched by background
work. In the same locked process, a small Local fixture automatically showed
creation and rename (three→four files). The scoped S3 log window had zero requests.

CmdOptionI opened the test App's own docked Web Inspector; Safari was not used.
Native Inspector CmdR and read-only navigation entries confirmed actual
`navigate`→`reload`. Local restored four files. S3 restored its accepted Root and
made one signed foreground LIST with the originally issued mounted Generation;
background work then returned to CredentialUnavailable.

That S3 handoff is **expected**, as explicitly required by ADR-0239 decision4
and LOCAL_ACCEPTANCE WP7 step5. Old Browser leases retire, while the native
Window Root retains its existing finite-operation policy. The initial contrary
interpretation of older research wording was corrected; no runtime fix was
made. The research clarification preserves accepted ADR bodies and all Binding,
activation and fresh-background-acquisition fences.

## Nonempty Local delivery reload, 2026-11-05

The test App's own Native Inspector symbolic breakpoint was configured and
read back before use. An initial Complete snapshot with zero rows was retained
as preparation only. Continuing to the actual listing-result Patch paused
`runCallback` before application: lease `lease-35628`, epoch1, sequence2,
six upserts and six ordered rows; the visible Root still showed zero rows.
No application function was replaced or monkeypatched.

While that actual delivery was paused, the owned marker was renamed from
`inflight-before-reload-20261105.txt` to `inflight-renamed-20261105.txt`, and
`inflight-after-pause-20261105.txt` was created. The temporary breakpoint was
deleted before real Inspector CmdR. Read-only navigation evidence reported
`reload`, with document time origin changing from approximately
`1793793864693` to `1793844351294`. The new document displayed seven current
entries, including the renamed and newly created markers; the old name did not
return. That state remained stable through the subsequent appearance/keyboard
checks. The Inspector was closed and no temporary breakpoint remains.

This is an actual nonempty listing-result **delivery-in-flight** reload. It does
not claim an underlying filesystem syscall was held pending. The earlier status
pause and empty activation snapshot do not supply this positive result.

## Appearance and retained minimum-window module evidence

On D4, the Local seven-entry view was actually checked at the large native
Window in System, Light and Dark. Keyboard Tab traversal reached the roving
entry; ArrowDown moved focus from the renamed marker to the after-pause marker.
Dark and restored-System screenshots showed a visible row focus ring. An AX
click that merely selected a row was not counted as keyboard-focus success.
The final appearance is System.

The [module comparison](storage-browser-default-ui-module-comparison-20261105.json)
records Git blob identities for30 Explorer/style/semantic-mark modules: every
listed module is identical between the natively checked9665 source and D4.
The complete `src` difference is also inventoried. Its production changes are
the generated scalar mode validator/native protocol selection and Connections
availability, plus HDFS-only copy; the mock calibration change is not native.
The earlier d78→9665 Tree/controller hunks add diagnostics only, while the CSS
change is scoped to the Connections definition rows.

The earlier actual System/Light/Dark and human-resized400×270 observations keep
their original d78/9665 source/artifact bindings in the
[owner record](storage-browser-layout-owner-native-acceptance-20261103.md) and
[Connections record](connections-narrow-native-verification-20261104.md).
This retains unchanged UI-module evidence; it does not claim a fresh D4 minimum-
window run or broader whole-app/backend/native qualification. New protocol
behavior and the remaining process/lifecycle gates cannot inherit acceptance
from these Git identities.

## Explicit legacy process controls, 2026-11-05

The [native process record](storage-browser-default-process-modes-20261105.json)
keeps controlled launch environments, independently checked Host/Worker hashes
and separate external observer windows. Each process used the same preserved D4
pair and isolated identifier; Info.plist injected neither Browser variable.

- `=0`, with no legacy marker: actual old row-based Explorer listed seven files.
  Tab/Down/Enter opened the fixed Parquet as6,000 rows/12 RG with Preview0–49.
  Root close retained the File and Preview. The vault stayed protectedLocked,
  without an unlock sheet. HDFS Check/three Mount Open buttons and SFTP/FTPS
  Check/Edit/Add Path/Open were disabled; five Connections/eleven Mounts and
  existing trust remained. The801,460ms window recorded zero external KDC/NN/DN
  activity and zero namespace/atime changes;267 internal heartbeats are excluded.
- `=1` with `LEGACY=0`: the legacy marker won. The same old seven-entry row
  projection and protocol refusal controls were actually observed while the
  vault stayed Locked. Its452,102ms window had zero external HDFS activity and
  zero namespace/atime changes;151 internal heartbeats are excluded.

Both exited through native CmdQ with exit0; the next launch verified that the
same-pair Host and Worker had actually stopped. The durations are quiet windows,
not request latencies. Offscreen AX row clicks and name-only Quick Access were
preparation limitations; the actual legacy File Open used real keyboard input.
No new legacy S3 or forced-IPC success is inferred from these Local observations.

The explicit `=1`, legacy-absent process was then launched with the same checked
pair. HDFS/SFTP/FTPS entry controls were available. The owner unlocked the original native sheet,
and the actual HDFS Check verified NameNode authentication/protection. Explicit
Alice Root Open (whose saved scope is `/acceptance/alice/large`) displayed
fifty rows and More with fresh-per-listing Kerberos, NN-reported names and no
file-Open disclosure. This establishes the opt-in selection/continuation case;
its automatic timing, permission/auth pauses, retirement and Reader gates stay
separate.

## Explicitly unclosed observations

The owner clarified that the reported wake was only lock/display-off recovery.
The requested system Sleep/Wake case was not executed. On2026-11-05 the owner
explicitly instructed “不用检测这个能力了，跳过吧” (skip this verification).
It is excluded from this task's completion gate and remains **not run/not passed**;
no implementation or qualification is changed by that instruction. A file
created after that report automatically appeared (four→five) while S3 stayed
locked. Power-log display-wake assertions are not system-sleep proof.

## Unlock recovery and access-revision retirement

After the owner unlocked the native sheet, three signed background LISTs were
recorded before another browsing gesture (two for `owner/`, one for
`owner/meta/`). The visible `a.csv` then showed the new 3,033-byte fixture value
without Refresh, expansion or Check. This is positive automatic unlock recovery;
it does not test a lost unlock hint.

Native Edit Access committed signing region `us-east-1` → `us-west-2` →
`us-east-1`, preserving the credential Binding each time. The old projection
retained twelve rows with ConfigurationChanged/Reconnect. Actual Inspector
CmdR changed the document time origin and reported navigation type `reload`;
the new document had no old rows and showed the paused location with Try again.
A 137,334 ms marker window after the committed revision change contained zero
HTTP requests, LISTs or signatures. Only explicit Try again restored twelve
source-reported rows. This duration is a quiet window, not request latency.

The actual S3 oracle was reopened, Preview 0–49 and COUNT=6,000 succeeded, then
closing its Root retained the File and Run with the result cell. After Root
close the controlled `meta/a.csv` fixture was restored to ten bytes; its modified
time changed as part of the test. The Parquet oracle was unchanged.

The nonempty Local delivery case above has been performed; stronger pending-IO
scope is not claimed. The final default-scope review and exact standalone checks are recorded in the
linked final verification. HDFS calibration counters/retirement and all
Reader/release gates remain open. A debugger preparation pause on a real status
delivery or the empty activation shell is not the nonempty delivery result. The current record grants no
HDFS file Open/Preview/SQL or broader cohort.
