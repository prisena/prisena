# HDFS manual browsing: owner continuation, 2026-11-04

The remaining finite manual-browsing cases in this record actually ran. This
supplements the [earlier native history](hdfs-browser-owner-native-verification-20261103.md)
and its repaired refresh workflow; it keeps every source/artifact cohort and
failure separate. It does not grant Reader/Open/Preview/SQL, default-path or
release authority, or silently close unrelated full C1 qualification.

## Sources and environment

macOS **27.0.1**, **arm64**, Rust **1.98.1**, target `aarch64-apple-darwin`;
debug all-formats development, normal frontend. The identifier was
`app.prisena.sb-resume-hd3-20261102`, with a dedicated master-password vault.
The owner entered passwords and selected every keytab through native sheets.
No secret content is retained here.

| Clean native source | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- |
| `fd93e046599b5a915dfe350f97f395d1cdc70f3e` | `77fcb8be56f34032d7e3268e9c5615e2441a654a6c78ca7e4c07c2af97683a78` | `e38b48408a5569e0e53ba86b0bf84534e9e76aa2a1d109d1dee90d05088366db` |
| `9665c13a46725dc74942fa7665d42afbefa0b753` | `b3afffa65c4e4eb8524a976f666d94db6f04901e78d38754e011b1091d3057a5` | `0aa166c7793468d45b4a074bf962c5c191b35ae6cb25db32890976eee6756ac1` |

The latter differs only in the CSS narrow-pane fix from the former; Rust,
wire, credentials and namespace behavior are unchanged. Opt-in runs explicitly
used `PRISENA_STORAGE_BROWSER=1`; the legacy control below used `0` with the
same preserved pair and saved profile. This evidence does not relabel the
later merged source as an artifact that was executed.

The pinned HD-8 **read** fixture and separately created timing1000 extension
were used under the [coordinator execution decision](storage-browser-native-cohort-decision-20261103.md).
This is not the unmodified browse topology or Reader isolation. Numeric
loopback KDC/NN/controlled-DN ports, privacy and `dfs.ls.limit=1000` stayed
explicit. Observer walks/heartbeats are internal and excluded from external
application counts. Durations below are observation windows including delays,
not operation latency.

## Paging and actual WebView lifetime on fd93

More showed entries 51–100 and Earlier returned to 1–50, with keyboard focus.
This navigates retained rows, not global source seek.

An actual Inspector Reload page action (navigation type `reload`) restored an
already accepted Root and its first 50 rows: one fresh Alice AS/TGS, one
getFileInfo and one getListing, no DN or atime changes.

Changing timing1000 to mixed retained stale 50-row evidence and Configuration
changed/Reconnect. Actual reload paused with no old rows; the 103,379 ms window
had no external KDC/RPC/DN. Explicit Try again then acquired once and showed
mixed's 21 rows and new URL. ABA mixed→timing1000→mixed without an intermediate
browse also required explicit recovery; real reload/no old rows was followed
by 68,776 ms externally silent. Removing the Root then actual reload showed
No Folder Opened, retained saved configuration, and 237,823 ms of silence.

## Service refusal, authentication pause and key replacement on fd93

Wrong configured SPN `nn/wrong.test@PRISENA.TEST` produced Protection failure
(7 ms): one AS then one service TGS LOOKING_UP_SERVER, no alternative SPN or NN/DN
connection. A subsequent explicit Root open made one more budgeted acquisition
and the same refusal. Protection is not D-H5 AuthPaused; explicit attempts
remain budgeted. The following 99,408 ms idle window was externally silent.
The owner restored the correct SPN and original keytab; Check verified (14 ms).

After the owned fixture rotated Alice to kvno 2, the vault's old kvno 1 keytab
caused actual Authentication paused (5 ms). Check was disabled for 60 seconds.
Root browsing, Refresh and Check Path could not clear it. Refresh directed the
user to Check Connection/new keytab; Check Path also refused AuthPaused. The
172,205 ms window including these gestures had no external KDC/RPC/DN. Expiry
only enabled Check. One later explicit Check failed again (7 ms) and disabled
it for the next minute. Each real Check produced exactly one PREAUTH_FAILED
plus one preliminary challenge, with no service TGS or NN/DN access.

The owner imported alice-kvno2.keytab. Check verified (11 ms); the old Root
remained Configuration changed until explicit Reconnect restored its first 50
rows. Check + Reconnect made two acquisitions and one fileInfo/listing group.
The coordinator then restored original Alice/Bob kvno 1, privacy and ls-limit
1000, and the owner restored alice.keytab. Check verified (15 ms). No temporary
key version is left as the saved Alice credential in this final state.

## One shared foreground budget and immediate close on fd93

After a quiet period, one contiguous native UI sequence ran one Connection
Check and eleven Root Refreshes, followed by a thirteenth Refresh and Close.
The first twelve visibly produced a verified Check or retained first 50 rows.
The thirteenth retained old rows while their source-reported qualifier went
away; no explicit queue/retry-time text was visible. Close followed within
1,562 ms of that gesture, then No Folder Opened. This timestamp establishes
control order, not application latency or an internal queue-state receipt.

The server recorded exactly 12 AS/TGS acquisitions and 11 fileInfo/listing
groups, no DN or atime changes. The following 73,833 ms after close had zero
external KDC/RPC/DN; work did not revive at budget expiry. Earlier control
scripts aborted before Check/Refresh and are retained in the journal. The
separate earlier budget window also recorded 12 acquisitions within 36 seconds;
its less precise close timing is not substituted for this immediate-close run.

## Genuine edit before the first observation on 9665

A natural Open while Connections was selected had already observed, so that
preparatory attempt was not counted as this race. A real native Safari Web
Inspector symbolic breakpoint then held the actual Tauri entry before IPC:
`storage_browser_observe`, `existing=false`, `directoryKind=root`. No app-code
monkeypatch, Local Override, delayed DOM action or credential automation was
used. Read-only function metadata identified its actual name `value`; the
installed Tauri 2.11.5 template independently confirms that entry.

Two native Workspace windows were used. While the original Root's first call
was paused, the other window committed timing1000→mixed→timing1000, with
Settings were committed after each save. Pre-open→pause (149,066 ms) and
pause→ABA saved (168,670 ms) had zero external KDC/RPC/DN. Both temporary
symbolic breakpoints were removed, then the original call resumed. The Root
showed 0 rows, **Not connected. Browse to connect.**, and a Connect button;
this was not an empty completed directory.

An actual WebView Reload then returned `navigation=reload`,
`notConnected=true`, `hasFirstRow=false`. A new 141,555 ms post-reload window
remained externally silent. Only explicit Connect restored the first 50 rows,
with exactly one fresh AS/TGS and one fileInfo/listing group, no DN.

The journal also preserves the missed `invoke`-name attempt (one discovery,
not a pass), a breakpoint probe on an existing lease (not a first observation),
and input-focus errors corrected before the genuine case. Incidental unrelated
Safari content was not used or archived as project evidence.

## Minimum presentation and legacy control on 9665

The [narrow-pane record](connections-narrow-native-verification-20261104.md)
binds the actual 400×270 System/Light/Dark result, keyboard-accessible form and
Check Path, and retained More/Earlier through the existing Dock recovery.
Explorer was restored to Primary and Panel hidden; no VoiceOver audio run is
claimed. Accessibility names and visible focus were inspected.

After normal opt-in quit, the same pair/profile launched with
`PRISENA_STORAGE_BROWSER=0`. Six saved Connections and twelve Mounts remained,
including the separately added SFTP 100k test path. The master-password vault
stayed Locked; no unlock or credential entry was needed. HDFS stayed unchecked,
with explicit unavailable copy. Check Connection and all HDFS Open buttons were
disabled; Check Path in the Mount menu was disabled too. Normal legacy quit
exited 0. The whole 190,654 ms startup/UI/quit window had zero external KDC/RPC,
no DN and no namespace/atime change. Forced-native-command refusal retains its
separate unit coverage; no Inspector command was injected to bypass these UI
gates.

## Scope and retained evidence

The [raw record](hdfs-browser-owner-native-verification-20261104.json) preserves
all source/artifact facts, counter windows and failed preparations. Earlier
kind/mutation/identity/lock/5,005-entry and repaired-refresh observations retain
their [original source boundaries](hdfs-browser-owner-native-verification-20261103.md).
The first-window diagnostic has its own twenty-sample record in PR #981; its
rAF opportunity is not physical paint. This record supplies the remaining
finite HD-6 manual owner cases for this cohort, while complete C1/cohort,
remote distribution, HD-7 automatic calibration, Reader/Open/Preview/SQL,
100k owner feedback, default switch and full VoiceOver execution remain
separate. It changes no capability or activation by itself.
