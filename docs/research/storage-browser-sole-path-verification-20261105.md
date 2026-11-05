# WP-L sole Browser path verification

Date: 2026-11-05. Production/native source is
`14fa78f67ec0eb2bd5a85537e706e3b9d6e295c8`, based on merged main
`854c2c7d7ca16660f70ad30c9c19a05a5775e763`. The narrow manual HDFS first-refresh
fix is merged in #988; this branch does not include #984's automatic calibration.

## Automated and independent review

The complete workspace Rust tests, workspace strict all-target Clippy, measurement
feature strict Clippy, explicit measurement contract, formatting, wire generation
check, Host dependency graph, generated plugin registration and marks checks all
passed. Frontend build and all 2,763 Bun tests passed; dist contained no mock
recordings. Results bind source `2bd273d44f4b2e85bc671c6cfda197548d82b166`.
The final rebase changes only the inherited manual-P2 native verification document;
production and test inputs are equivalent. The final native build uses 14fa78f6.
Raw command records are under `/private/tmp/prisena-storage-completion/` with
prefixes `wpl-manual-rebase-rust-20261105` and
`wpl-manual-rebase-frontend-20261105`.

Independent Sol Standards and Spec reviews of the exact main854-to-14fa range
reported no code findings. They verified original Local descriptor and S3 lease
ownership, Root-close fences, independent File/Run lifetime, generated old-DTO
removal, the exact protocol opt-in boundary, saved S3 Mock provenance and mounted
row width measurement. These reviews do not substitute for native acceptance.

## Browser presentation

The actual Browser Mock UI at the ordinary localhost URL used the sole Browser
interface. System, Light and Dark modes rendered; System was restored. Normal
900-by-620 layout retained horizontal tree scrolling and keyboard selection.
The 400-by-270 Browser viewport remained readable with a seeded File/Run and an
adaptively hidden sidebar; that is not a native minimum-size Explorer claim.
Closing the Root retained File/Run. The saved S3 fixture retained its remote
identity, cleartext HTTP disclosure and explicit live-read action. The temporary
viewport, browser tab and Vite server were restored/closed after the check.

## Exact-source native observations

The debug all-formats-development local test bundle contains the checked ordinary
frontend and no Browser selector in its plist. Host SHA-256 is
`5b8796b5e23f2f64f06ef1d66f9485ff0cb38d006903e58f001dc46789850211`;
Worker SHA-256 is
`a53465685ceb13f79ae2c3acf19e70424d38338d096cac72cb494ea93a44aedf`.
The copied development bundle has a verified local ad-hoc outer seal; Worker
bytes/signature are unchanged. This grants no distribution qualification.

A fresh process with `PRISENA_STORAGE_BROWSER=0` and no LEGACY marker used
Storage Browser for the native Local folder picker and four fixture rows.
Actual keyboard navigation opened `short.parquet`: 6,000 rows, 12 row groups,
15 leaves, working Preview rows 0-49 and a real COUNT result of 6,000.
Closing the Root showed No folder while its File, Run and result remained.
HDFS, SFTP and FTPS Check/Open controls remained disabled with opt-in disclosure,
retaining existing trust configuration. The vault stayed protected and locked;
this process performed no credential unlock or Lock action. A rendered 195-byte
leaf exceeded the pre-existing native recognition component limit of 128 bytes;
no successful long-leaf Open is claimed. Five Connections and eleven mounts
were retained. The process exited before the opt-in process launched.

Raw artifact, launch and observation records are in the `native/` subdirectory
with prefixes `wpl-final-native-artifact-20261105`,
`wpl-final-zero-native-launch-20261105` and
`wpl-final-zero-native-observations-20261105`.

The owner unlocked the final opt-in process and shrank its native window to
400-by-270 points (800-by-540 Retina pixels). System, Light and Dark modes were
observed there; System was restored. Start/Connections remained readable, with
Explorer and Properties explicitly temporarily unavailable at that size. After
normal-window S3 work, the same native minimum displayed the retained Run and
its 6,000 result without overlap. This is adaptive minimum-layout evidence,
not a claim that every optional sidebar is visible simultaneously.

The real saved S3 root listed twelve entries. Opening
`oracle/prisena-demo.parquet` produced 6,000 rows, twelve row groups and fifteen
leaves with HTTP-cleartext and ETag revision evidence. Native Preview displayed
0-49 of 6,000. A real `SELECT COUNT(*) AS rows FROM data` succeeded with result
6,000. Closing the Root retained its File, completed Run and result. Actual
keyboard entry activation completed Open when the native tool could not click
the virtual row's offscreen geometry; this was not a product defect.

HDFS Check independently verified mutual AP-REP, auth-conf and enctype 20 for
Alice. A new saved HDFS timing directory Window showed its actual fifty-entry
first window and manual-refresh/more-available disclosure. HDFS file Open
remained unavailable as intended. A separate SFTP mounted Window listed six
entries and recorded a real match of the existing server host key. The SFTP
Check command itself explicitly proved local credential decoding only; it is
not relabelled as a network check. A separate FTPS mounted Window listed six
entries over its existing trusted exact certificate. These three temporary
Windows were normally closed, returning to the same retained S3 File/Run.
Five Connections and eleven mounted paths remained; no trust or credentials
were replaced and no vault Lock was performed.

These observations close this WP-L migration smoke with no unresolved parity
regression found. They do not repeat the protocols' entire acceptance suites
or claim new Open Copy, HD-7 timer, Reader or distribution qualification. Raw
records are in `native/wpl-final-optin-native-observations-20261105.json` under
the same verification directory. Earlier protocol acceptance keeps its original
source binding. The final reviewed production code remains 14fa78f6; subsequent
verification edits are documentation only.

## Preserved scope

The owner skipped system Sleep/Wake for this task: not run and not passed.
The owner temporarily declined a new vault-lock action; that does not waive
HD-7's separate fresh lock/recovery gate, and no lock was performed. Earlier
native/performance evidence retains its own original source and artifacts.
The historical dual-path harness is preserved at its fixed revision in the
[retirement record](storage-browser-legacy-harness-retirement-20261105.md).
Reader file activation and all remaining Reader/native qualification are
separate in #986. HDFS/SFTP/FTPS still require exact protocol opt-in.
