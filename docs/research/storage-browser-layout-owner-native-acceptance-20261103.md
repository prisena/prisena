# WP14-4 remote layout hints — scoped owner native acceptance

Date: 2026-11-03. The original owner checklist in
[WP14-4](storage-browser-execution-plan-20261029.md)
is complete within the source cohorts below. This record covers passive layout
hints, their native presentation and ordinary Local row Open. The
[artifact, observation and numeric inventory](storage-browser-layout-owner-native-acceptance-20261103.json)
retains complete source/artifact SHA-256 values, raw record filenames/hashes and
restoration results. Protocol correctness/request comparisons and performance
remain the separate [protocol record](storage-browser-layout-protocol-verification-20261103.md)
and [release loopback measurement](storage-browser-layout-performance-20261103.md).

## Source and artifact cohorts

| Cohort | Source | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- | --- |
| New clean functional native observations | `de9e3fb4a165028139a6b91e82c443b461a68722` | `101cf90a43f45800e15449597e3ccdcfcb2c98cca857782b83e657a3aadd0a4e` | `25d313f323d1319afb70dca903eabd7f591ebb3768390f684c4758018ec7017a` |
| Prior actual native appearance / minimum-window module observations | `d78db649fb2fb37cbf5b07b18e07cca35c9868b0` | `b1f73d014d600e682be2cac5bf03d079a428a66309882f4bbbbc39f74f4adeb4` | `7cff5ccd461668108aabf07cafd2aeb6a4b13530b9d19656f0451bf3d8a12c9e` |

Both preserved pairs were independently hashed while preparing this record.
The combined all-formats development candidate used the opt-in Browser and the
isolated `app.prisena.sb-resume-hd3-20261102` profile. Human native entry and
unlock retained the master-protected vault; no credential value or raw auth log
is archived here. The clean cohort has no temporary credential diagnostic code
or diagnostic strings. This is not a release-profile assertion.

`de9e3fb4` directly follows `d78db649` and changes only
`src-tauri/src/macos_ftps_credential_sheet.rs`, the FTPS account/master-password
purpose wording merged independently in [#979](https://github.com/prisena/prisena/pull/979).
The native file SHA-256 is
`e552a35a70e1580f08737a6915cbc4d0df3fff7b6f165141f9a9c9b77170f11a`;
its own native copy/Cancel verification is included in the inventory. Temporary
diagnostic builds are not acceptance cohorts.

The actual System, Light and Dark observations and the human-resized **400 ×
270 point** minimum window (800 × 540 screenshot pixels) remain bound to the
original d78 pair. Independent Git-object comparison proves identical trees for
`src` (`ab190b0ec4822d07d0fd972aed44cfe04679c9b5`), `tests`
(`bea48d9eb7e45bc795f61eb5316550ca423ba1b2`) and `design`
(`94827190e4b32b0237100e7783d8faa42f066131`). This retains already-tested native
UI-module evidence on unchanged UI source. Appearance was **not rerun on de9**;
this record does not claim a fresh de9 whole-app appearance pass. Browser Mock
screenshots are not substituted for those native observations.

## Original owner checklist

| Requirement | Actual scoped observation |
| --- | --- |
| Expanded remote marker directory and ambiguity | S3, SFTP and FTPS `t` listings exposed Delta, Hudi, Iceberg and Paimon together. All four names remained available with the remote-table-reading-unavailable description. |
| No table Open | The clean SFTP `t` context menu contained only Open Folder, Open from Connection, Refresh, Collapse All, Copy Path, Copy Name and Close Folder. Enter collapsed and re-expanded the hinted directory without a File or Run; the new Window retained No active tab. Prior d78 S3 context/Enter observations and clean FTPS unavailable-hint observations retain their own source bindings. |
| Collapse withdraws the child hint | Clean SFTP `t`: four hints disappeared on Enter collapse and returned after Enter expansion and actual listing. Clean FTPS long child: collapse removed the hint. Prior d78 S3 `t` collapse/Enter restore is retained at d78. |
| Root is the table root | Mounting S3 `owner/t`, SFTP `/data/owner-layout/t` and FTPS `/t` produced all four unavailable hints on each Root header. Parent Roots did not inherit a child's fact. |
| Ordinary Local row recognition/Open | The actual Local Folder picker opened `/private/tmp/prisena-storage-completion/local-fixture`; double-clicking its `prisena-demo.parquet` row opened 6,000 rows / 12 Row Groups and Preview rows 0–49. No passive remote hint was promoted on Local. This adds no Delta or other format/source qualification. |
| System / Light / Dark and minimum window | Actual d78 native observations passed, retained as unchanged UI-module evidence as described above. |

The SFTP child test used a new fourth Window with an ordinary
`/data/owner-layout` Root. Escape closed the menu, Enter toggled only the `t`
expansion and no new File/Run appeared. Its menu's generic Open Folder / Open
from Connection entries are not a format/table Open action.

## Additional finite lifecycle observations

On each backend, an owned empty `metadata` marker was temporarily moved out of
its original location. An explicit complete refresh withdrew **only Iceberg**;
restoring the original marker and refreshing restored all four hints. Each of
`ftps-marker-mutation.json`, `sftp-marker-mutation.json` and
`s3-marker-mutation.json` records `restoreRequired: false` and its restoration
timestamp; the final owner record confirms all fixture markers restored.

S3 and SFTP Mount edits `t → long` immediately removed old hints, marked retained
rows stale and required explicit Reconnect. Reconnect observed Delta only;
restoring `t` retired the long-scope hint before four fresh hints returned.
More changed a displayed 50-row window and Earlier was reachable. S3's first
marker was outside the displayed window while its hint remained. FTPS's
601-entry long child also retained Delta across window navigation and withdrew
it on collapse. The unordered SFTP marker index was not asserted. These are
**display-window observations**, not native resident-cap eviction or complete
large-directory/100k qualification. Clean FTPS uppercase-directory, symlink and
ordinary-file marker negatives passed; earlier SFTP negatives remain at d78.

## Numeric and ordinary-file boundaries

The raw numeric reports and their SHA-256 values are embedded in the JSON
inventory:

- `wp14-s3-clean-root-mark.json` fixes sequence 276;
  `wp14-s3-clean-root-stats.json` records 32 requests, all successful LISTs,
  with no HEAD/content GET. Signed requests do not establish a credential
  acquisition count. This native window is not the paired zero-additional-
  request experiment qualified by the separate protocol record.
- `wp14-ftps-clean-mark.json`, `wp14-ftps-clean-before-file.json` and
  `wp14-ftps-clean-after-file-close.json` retain cumulative server counts.
  Total RETR was 0 after CheckPath/listing/hints and 1 after ordinary file Open
  Copy. This bounds content activity and makes no zero-extra-metadata-request
  or acquisition-count inference.

The clean SFTP and FTPS file flows each captured **346,300 bytes**, SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`,
opened 6,000 rows / 12 Row Groups, Preview 0–49 and successful
`SELECT COUNT(*) AS n FROM data` returning 6,000. File and completed Run tabs
remained after their Root closed, with Local work in another Window. These
ordinary files retain captured-copy observational provenance and a local
descriptor witness; server continuity and directory/table Open are not proved.
Displayed query durations and UI automation roundtrips are not performance
measurements.

## Scope and retention

This closes the original finite WP14-4 owner checklist for the combined sources
above. It does not change remote table Open/Catalog decisions or promote any
format/source profile. Trust-transition, full Reader, budget/account-zero,
100k and default-switch qualifications stay with their existing workstreams;
they are not additional gates invented for this WP14-4 owner closeout.

The committed JSON preserves the scoped facts and numeric contents. Original
sanitized records remain on the verification host under
`/private/tmp/prisena-storage-completion/native`, with filenames and SHA-256 in
that inventory. Native screenshots were inspected in the tool history; no
Browser Mock image or unexecuted checklist is relabelled as native acceptance.
Earlier aggregate `remaining` arrays are historical snapshots and do not
supersede the later source-bound owner observations. This documentation creates
no additional native run and makes no PR merge claim.
