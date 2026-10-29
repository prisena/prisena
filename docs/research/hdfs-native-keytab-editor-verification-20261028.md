> Reconciled-source scope, 2026-10-29: the body below records the original
> Draft877 component at `4fc568c4627ee68728570244dadd007f5c51486f`. A new dependent
> source stack rebases all36 changed files onto `548532d0f9b59d4ba1ddfe302cd35ea28d3786a6`;
> generated-wire regeneration, combined compilation/frontend checks and native
> input/vault acceptance have not run for that stack. The user declined the test
> vault setup; this source preparation neither requests it again nor bypasses it.
> The original component observations below remain historical facts, not new
> combined application acceptance.

# HDFS native keytab and Connection editor verification

**Partial acceptance; keep this increment in a Draft PR.** Source
`fd08e60f5a6a131308d38f20fc993a833fe55593` implements the HDFS configuration and
literal-path editors, generated mutation contracts, owner-window keytab input
and the distinct vault envelope. The actual native session reached vault setup;
the owner chose “暂时不设置” (temporarily decline setup). Setup was canceled.
No keytab was imported and no Connection or Mount was committed. Successful
native import, replacement, vault read and restart remain unverified. HDFS
Check, discovery, Reader, Parquet Open/Preview and SQL stay disabled.

The later copy-only follow-up adds HDFS to the empty Connections description.
It does not change the native backend or generated wire types. The final App
below predates that copy follow-up; browser and frontend checks cover the copy
separately. No later source inherits an earlier native acceptance automatically.

## Source and automated checks

The increment retains all 831 locked package identities; its only lock edge is
`prisena-core → prisena-hdfs-auth`. The controlled provider, auth implementation,
SQLCipher source pin and Tauri capabilities are unchanged. Root lock SHA-256:
`7581b178bd3145b46f956cc16efeb8d5b4dd4c86342fcad8d0e3d39a21c90473`.
The Host dependency gate admits exactly the auth leaf, with no engine or Reader
exception. Secrets, import paths and passwords remain outside WebView types.

Actual checks on `fd08e60f`, using Rust 1.98.1 and locked dependencies:

| Check | Actual result |
| --- | --- |
| Ordinary workspace tests | 3,054 passed, 0 failed, 32 existing ignored |
| Workspace all-target strict Clippy | Passed; this is a workspace-code gate, not independent lint qualification of the outside-workspace provider |
| Bun suite | 2,466 passed, 0 failed; 40,400 assertions |
| Frontend build / distribution assets | Passed; no Browser Mock recordings in output |
| Generated wire / format registration / plugin imports | Passed |
| Engine-free Host graph, both macOS targets | Passed |
| Rust format / diff whitespace | Passed |
| Isolated debug Tauri App and paired Worker build | Passed; ad-hoc signed, not a distribution/notarization result |
| Copy-only follow-up | Frontend build passed; 20 affected tests, 129 assertions passed |

The provider remains outside the workspace. No provider tests/examples or
stopped HDFS adverse workflows were executed by these checks. Existing ordinary
application/vault tests are included. Generated wire outputs came from Rust.
Independent source Standards review found no actionable findings; Spec review's
remaining stale vault-status prose was corrected before the source commit.

Public local check record:
`/private/tmp/prisena-hdfs-native-editor-gates-20261028/final-result.json`, SHA-256
`e744d6e85c7c87a3c49c0b2e89649bb24f8913197616d6ccb795514ade78b1dc`.
The independent frontend build overlapped the initial build sequence. After
all frontend writers stopped, the final native bundle was built serially; the
artifact identity below belongs to that final build. No unrelated process was
terminated to coordinate the builds.

## Actual isolated native observations

The debug App used bundle ID `app.prisena.hdfs-keytab-20261028` and its own
Application Support directory. It did not open the existing product vault.
Its final executable pair is bound to `fd08e60f`:

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 103,392,208 | `3daaa3bc4c51a47c25a5aaafb16566afd6f62983848340d42e129a2e46443f89` |
| Worker | 418,532,896 | `bdeabf5f3568343e7a43e1cadd9c225e33ab79346eb33ee2adfd4ee269c4e7fa` |

The native HDFS form displayed the non-secret realm/client/KDC/NN/DN mapping
fields and limitations. Adding a second DataNode row focused its Host field;
removing it returned focus to Add DataNode without losing the first row's
values. Import and save opened the native master-password setup sheet. The
operator was asked to enter and submit their own test password; they declined.
The sheet was canceled without entering a password or selecting the weak key.
The native cancellation status reported that settings were not changed, and
the registry remained at zero Connections and zero Mounts.

The keytab picker and principal-confirmation sheet were not reached. A prepared
synthetic, unregistered input-only keytab was never imported and was removed.
It supplies no KDC or authentication evidence. No credential content is included
in this record or the screenshots.

System, light and dark form presentation was inspected in the native App.
Theme testing changed only isolated test preferences; System was restored.
Thus the credential cancellation saved no registry mutation, but this record
does not claim the whole test settings file was never written. The unsaved
form was closed and the App quit normally. Its observed Host PID was absent
after quit; the Worker was not launched in this sequence.

Native observation record and screenshots remain local in
`/private/tmp/prisena-hdfs-keytab-native-20261028`, including
`native-partial.json`, `setup-canceled.png` and the three theme screenshots.
They establish only the interactions described here, not successful vault
storage, credential cleanup under every path or HDFS access.

## Browser presentation and remaining acceptance

A separate Browser Mock check at 400×270 verified that the form's scrollable
body exposed the Name field and Cancel/Import actions through focus and scroll,
with no browser console warnings/errors. This covers presentation only. Direct
programmatic focus also moved an overflow-hidden ancestor by 15 pixels; no
claim of complete header/scroll-layout acceptance is made. The owned browser
tab and Vite server were closed and the viewport override was reset.

Before this increment can merge, complete the actual native positive sequence:
operator-created test vault, native principal/keytab selection, committed HDFS
Connection and literal Mount, replacement creating a new Binding/Revision,
and restart with retained non-secret settings and vault-owned credentials.
Keep cancellation, OCC and safe failure semantics covered. Rebuild and rerun
applicable gates if implementation changes. The user's declined setup is not
permission to use a weak key or another password entry path.

Authentication acquisition additionally retains the separately recorded
[16 MiB owner-payment gap](hdfs-auth-adapter-verification-20261028.md).
Neither this UI increment nor its automated checks resolves that gap. The
[implementation plan](../HDFS_IMPLEMENTATION_PLAN.md) still requires concrete
Host/Reader ownership, discovery, file witnesses and Parquet/native acceptance
before application HDFS access can be claimed.
