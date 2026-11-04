# Connections narrow-pane native verification, 2026-11-04

The actual 400×270 Window exposed fixed 88px labels leaving only a few
characters for long authentication values. The Connections pane now declares
its inline-size container and stacks definition labels above values at widths
up to 230px. Native status text wraps normally; wider panes retain two columns.
Existing vertical scrolling was usable and was not rewritten.

## Source and checks

- Native platform: macOS **27.0.1**, **arm64**, target
  `aarch64-apple-darwin`; Rust **1.98.1** (`48a229ceaefd4985c50990b14116b6d856af0985`), LLVM 22.1.8. Observed with `sw_vers -productVersion`, `uname -m`
  and `rustc -Vv` during this continuation.
- CSS review commit: `c7f68947f1d9e5409a485a32d82cae873f0d5d6b`, on main
  `0831d41deaf96fe73481dae088757eba089094cd`.
- Clean native composition: `9665c13a46725dc74942fa7665d42afbefa0b753`, with only
  this CSS delta from the earlier `fd93e046` manual-browser composition.
- CSS SHA-256: `0ad5847c1fb1e96c2d6d3541c450c3e6652a686b54419aeca58ed1a31aaa84b9`.
- Host SHA-256: `b3afffa65c4e4eb8524a976f666d94db6f04901e78d38754e011b1091d3057a5`.
- Worker SHA-256: `0aa166c7793468d45b4a074bf962c5c191b35ae6cb25db32890976eee6756ac1`.

The paired App/Worker used debug all-formats development and explicit
`PRISENA_STORAGE_BROWSER=1`, identifier `app.prisena.sb-resume-hd3-20261102`.
The isolated test vault stayed master-password protected. The owner unlocked
the new process; saved Alice/Bob and S3/SFTP/FTPS credentials were retained.
The owned HD-8 read fixture, its timing1000 extension and restored original
kvno 1 keytabs were used. No credential content is retained here.

`bun run build` passed type-check, plugin-import and no-Mock asset gates.
Browser Mock checks at 400×270 in System/Light/Dark showed all 17 definition
rows stacked in a 170px pane, using 117–137px value widths and visible Check
focus. At 1280×720, the 280px pane kept 88px label columns and 132/152px values.
These are presentation checks, separate from the native execution below.
Independent Sol Standards and Spec reviews of the fixed CSS diff each found
zero issues. This evidence-only supplement changes no source behavior.

## Actual native minimum workflow

The restored native Window was 400×270 (800×540 screenshot pixels at 2×):

- Connections displayed **Master password · protected · Unlocked**. Keyboard
  navigation opened Alice's detail and reached Check. Its actual auth-conf /
  AP-REP result verified; the displayed 14 ms is a Check duration, not a
  first-window or paint measurement.
- The long availability value now used full-row word wrapping. It remained
  legible in System, Dark and Light; System was restored afterwards.
- Keyboard traversal reached Realm and the exact NameNode principal field,
  scrolling them into view with visible focus. The unmodified Access form
  was canceled, without another credential import or settings commit.
- Native Check Path reported a directory, 1,000 first-batch entries and zero
  remaining. Its typed result and limits were visible; the full path and proof
  labels were present in the accessibility tree. Displayed duration: 81 ms.
- At this size, the existing Dock layout temporarily suppresses Explorer in
  the Primary Side Bar and explicitly offers **Move Explorer to Bottom Panel**.
  That existing recovery was used. The Root showed its first 50 rows. End and
  Space reached 51–100; Home and Space on Earlier returned to `entry-00001`.
  The focused row and Earlier button had visible focus. This is retained
  paging, not global source seek. The disclosed reduced-selection notice was
  observed when the selected row left the page.
- Explorer was restored to the Primary Side Bar and the Panel hidden again.
  This preserves the existing minimum-size suppression/recovery behavior.

The independent fixture window recorded **3** Alice AS/TGS acquisitions
(Check, Check Path, Open), **2 getFileInfo + 2 getListing**, no DataNode activity,
and no namespace/fileId/atime changes. Paging and theme/form interaction added
no further acquisition. Its 776,816 ms observation window includes tool delays
and is not an application latency sample.

The [machine-readable record](connections-narrow-native-verification-20261104.json)
retains exact artifacts, raw counters/hash, browser geometry and source-bound
review facts. This verifies the CSS repair and this finite native workflow;
full C1/WP-H2, before-first-observe/legacy cases, Reader/Open/default-path and
release gates remain separate. Accessibility names/focus were inspected; no
VoiceOver audio execution is claimed.
