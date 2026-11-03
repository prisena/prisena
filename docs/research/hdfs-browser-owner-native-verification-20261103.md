# HDFS browsing: scoped owner observations, 2026-11-02–03

This record preserves the actual native observations made while completing
[HD-6](storage-browser-execution-plan-20261029.md#hd-6-wp-h2-接线与-ui波次-4-e-线wp-h2stage-e-合并点l).
It does not close the full C1/WP-H2 checklist or qualify Reader/Open/Preview/SQL.
The remaining cases below retain their separate gates.

## Sources and isolated environment

The first native pair used clean `b2c5d6698e749465df4c9dc7dbc39e3aadea9407`,
before the large-record fix. The second used clean
`34975d60287acc9dfb9b51970061203a1a1f7a85`, including ADR-0250.
Both selected `build-configs/all-formats-development.json` and
`PRISENA_STORAGE_BROWSER=1`. These source commits precede the subsequent
composition with the already merged WP14-3 UI; that composition is not silently
assigned either pair's native acceptance.

| Pair | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- |
| HD-6 `b2c5d669` | `17adde007e0909c0b9f9f600370397b0fbabebf2022746327815d18d888e39c4` | `9a4e7c305b539c3401ed115be902296bffe630ddcb57f47e35f8d2ec2683fc8b` |
| NN receive fix `34975d6` | `9c7d52ffc48768ec62aa61bd7ad9b4a6b0efeb4204fea67358e2c3101f39dc07` | `e2af8dfd70959e5a87da6360a8273bc1cd68e4669255c15f764e6b688feb841c` |

The identifier was `app.prisena.sb-resume-hd3-20261102`, using a dedicated test
profile, not the everyday vault. The owner entered the test master password and
imported the generated Alice and Bob keytabs through native sheets. Native
Connections displayed **Master password · protected · Unlocked**, and a process
restart required the existing password again without re-importing the keytabs.
No password or keytab contents are retained in this record.

The owned HD-8 fixture was the pinned **read** profile, with numeric loopback
KDC/NN endpoints and the controlled DN listener available. It was not the
checklist's exact browse-profile topology. Consequently, no-DN observations
below describe this read-profile cohort; they do not relabel it as browse.
Normal checks started with `dfs.ls.limit=7`; the large-directory case used 1000.
Fixture observers separate their internal walks and heartbeats from external
application traffic. Observation-window durations include tool/human delays and
are not operation latency measurements.

## Native observations on `b2c5d669`

| Action | Observed UI | External fixture facts |
| --- | --- | --- |
| Connection Check after current Alice keytab import | Enctype 20, 32 B, auth-conf and verified AP-REP; KDC ordinal 1; no acceptor subkey; displayed 38 ms | One AS ISSUE, one preliminary NEEDED_PREAUTH and one NN TGS ISSUE, all 20; no ClientProtocol/audit/DN activity or atime changes |
| Root Check `/acceptance/alice` | Directory; 7 entries in the first batch and 3 remaining; 27 ms | One `getFileInfo` and one `getListing`, one acquisition |
| Root Check `oracle.parquet` | Saved path is not a directory; 12 ms | One `getFileInfo`, no listing |
| Root Check `does-not-exist` | Saved path was not found; 14 ms | One `getFileInfo`, no listing |
| Root Check `link-to-mixed` | Symbolic link refused; 16 ms | No file Open, DN activity or atime changes |
| Root Check `link-to-mixed/数据` | Symbolic link in the path refused; 21 ms | No file Open, DN activity or atime changes |
| Root Check `locked` | Directory access denied; 26 ms | The original credential identity was used; no file Open |
| Browse `mixed` | All 21 names, including the CJK→ASCII and `data_数据`→`data_x` boundaries | Actual application browsing, not Browser Mock |

The observed order was:

```text
中文 仓库 数据 日志 统计 表格 订单 Alpha Beta Gamma-数据 Zeta
data-01 data-02 data_数据 data_x data_y orders orders-订单 summary zz zz-最后
```

Changing the saved Mount path cleared its old Root Check presentation. With an
activated `mixed` Root, changing that Mount to `/acceptance/alice` retained the
old 21-row projection and displayed “Configuration changed. Reconnects when you
next browse here.” A separate, confirmed post-edit window lasted **163,793 ms**
with no external KDC, NN, audit or DN activity and no atime changes. During it,
a local Parquet file opened with 6,000 rows/12 Row Groups, Preview showed
0–49 of 6,000, and `SELECT COUNT(*) AS n FROM data` succeeded with 6,000
(displayed 57 ms). An explicit HDFS Refresh then changed the Root URL to
`/acceptance/alice` and displayed its 10 entries.

With three children expanded, the fixture's directory-to-file mutation closed
the old child projection; the UI reported that it could no longer be opened.
Recreating a same-named directory reported replacement and closed its old
subfolders. Explicit collapse/re-expand read the recreated `part-0`/`part-1`
contents. Removing a directory closed its node because the server no longer
reported it. The namespace was reset after these cases. This is the observed
transition workflow, not proof of every concurrent mutation family. The
directory-to-file window includes the fixture's internal HDFS write, a changed
atime for `transition-file`, and an unattributed DN connection-start event; it
is excluded from the zero-DN/atime conclusions below.

Bob's independently imported Connection opened `/acceptance/bob` in a second
Window and showed `notes.txt`, `oracle.parquet` and `reports`. That isolated
window recorded only Bob's AS/TGS and Bob's `getFileInfo`/`getListing` under
`/acceptance/bob`. A separate Mount on **Alice's** Connection pointing to that
same Bob path returned **Directory access was denied** (20 ms). Both original
Bindings remained separate; this was not a display-name-only simulation.

After locking new credential use globally, Bob's explicit Refresh retained the
three rows and displayed CredentialUnavailable with Open Connections, without
an automatic password sheet. The saved local Run stayed independent. The old
Host and Worker were then normally quit and their process absence checked.

Selecting HDFS files and double-clicking `oracle.parquet` produced no HDFS File
Tab. The separate, non-mutation Root Check, mixed-listing, Bob, rebinding-quiet,
lock and fixed-large windows recorded no application file Open, DN activity or
atime change. Mutation windows retain their separate fixture-generated events.
These observations do not grant file-read authority.

## Large reply failure and fixed native pair

At server `ls.limit=1000`, the original native pair showed zero entries and a
misleading TrustChanged message. Its isolated trace nevertheless showed a
successful AS/TGS, authenticated auth-conf, `getFileInfo` and `getListing`.
The subsequent real Driver reproduction isolated a **70,113-byte single GSS
record** beyond the original advertised bounds. The
[ADR-0250 source and component record](hdfs-nn-application-receive-profile-20261102.md)
owns the failure classification, independent allocation measurements, NN-only
profile, original funding and real 5,000-entry Driver regression.

The new native pair was built separately from `34975d6`. After the owner
unlocked the existing vault, the Alice Root showed its ten entries. Expanding
`large` showed `entry-00001` onward, a 50-row window, an item-limit/restart
notice and Show more. Show more reached the next retained window through
`entry-00100`; scrolling to its top showed `entry-00051` and Show earlier.
The first Earlier attempt was interrupted by a Mac lock. After the owner
unlocked the Mac, Earlier returned to `entry-00001`/`entry-00002`. From the
focused first entry, End reached the tree's final retained sibling; this is
keyboard navigation of the retained tree, not source-seek or a 5,000-row jump.

The entire isolated native expansion/paging window recorded **one AS/TGS
acquisition, one `getFileInfo` and five `getListing` calls**, all under Alice
and `/acceptance/alice/large`, with no file Open, DN activity or atime change.
Paging the retained window added no further NN calls. This supports the
bounded native workflow and its disclosed limit; it does not claim that the
UI simultaneously rendered all 5,000 rows or reached all 5,005 source entries.

On 2026-11-03 the same pair was visually checked in Dark and Light at its
current full-size native window; filenames and the selected row remained
legible. System mode was restored and its radio selection verified. One stale
automation-control session required reconnecting and reading the actual state
before the final selection. This does not qualify minimum-window behavior or
VoiceOver audio.

## Explicit refresh failure still under diagnosis

The Mount was then explicitly changed to `/acceptance/alice/large`, making the
large directory the Workspace Root itself. Its initial activation/listing and
Show more to the second window succeeded. Clicking that Root's Refresh then
showed **Paused: a limit was reached**, rather than returning to the first
window. The isolated trace contains only the initial one AS/TGS acquisition,
one `getFileInfo` and five `getListing` calls: the subsequent Refresh did not
reach credential acquisition or NN dispatch. This is a failed owner case,
separate from the corrected record-size refusal. A dedicated reproduction is
being added at the Application/Core explicit-retry boundary. It remains open
and must not be counted as a successful refresh/restart-of-listing check.

## Remaining owner evidence

- Final composition with the current UI, the failed native refresh/restart-of-listing,
  and the remaining paging/recovery cases.
- Full system/light/dark, minimum-window, keyboard and VoiceOver checklist.
- The complete mixed Check/browse acquisition-budget and failure/recovery
  matrix, and its separate performance evidence.
- Exact browse-profile CP-H2 topology, calibration after HD-7, and all
  Reader/Host receipt, Open and later row-reading gates.

Non-secret raw records, exact artifact descriptions and the UI journal were
retained locally under `prisena-storage-completion/native/`; their facts and
scope are copied here rather than relying on temporary files as acceptance.
No credential bytes or raw authentication payloads are part of the record.
