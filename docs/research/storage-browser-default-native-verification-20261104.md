# Storage Browser default-mode native continuation, 2026-11-04

Status: **partial native record, not WP-F/HD-7 acceptance**. This record keeps
performed observations separate from the remaining gates in the
[run-sheet](storage-browser-default-path-gates-20261103.md). Both candidate PRs
remain drafts while those gates are open.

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
  no credential value or keytab content belongs in this record.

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
normal Root close displayed No Folder Opened. The ordinary Connection cleanup
remains separately unperformed.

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

## Explicitly unclosed observations

The owner clarified that the reported wake was only lock/display-off recovery.
No actual system Sleep/Wake event was observed; it is not marked passed. A file
created after that report automatically appeared (four→five) while S3 stayed
locked. Power-log display-wake assertions are not system-sleep proof.

Automatic unlock recovery is currently awaiting the owner's native password
entry, with no refresh/expand/Check requested. Delivery-in-flight Local reload,
configuration restoration/access-edit quiet, disposable Connection cleanup,
other native process modes, actual sleep/wake, source-specific appearance gaps,
HDFS calibration counters/retirement and all Reader/release gates remain open.
The current record grants no HDFS file Open/Preview/SQL or broader cohort.
