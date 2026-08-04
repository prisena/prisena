# Security Policy

## Supported versions

Prisena has no supported production release.

| Version | Status |
| --- | --- |
| `main` / `0.1.x` | Experimental development prototype; best-effort fixes only |

This policy documents the current trust model and known limitations. It is not
a security guarantee.

## Trust model

The current application is designed for one trusted local macOS user inspecting
local Parquet files. The implemented Workspace may retain up to eight
user-authorized local-directory discovery Roots and several revision-bound local
Inspection Sessions in one process; it adds no directory-backed dataset, remote
source, authentication, authorization, multi-user isolation, server, telemetry,
or update channel.

The native process is trusted to:

- open files selected through the macOS/Tauri picker and retain their canonical
  paths in opaque process-local Sessions;
- open directories selected through the native folder picker, retain their
  canonical paths behind opaque process-local Root references, and enumerate
  bounded lazy pages of directories and regular `.parquet` or `.pq` candidates;
- activate a discovered candidate through opaque Root and Entry references,
  revalidating its canonical location and file stamp before focusing an exact
  open Revision or creating a fresh Inspection Session;
- reread only a path already owned by a Session when Open Latest Revision is
  requested;
- read Parquet metadata, bounded physical Page headers, and bounded inline data
  for a named Session and validated structural scope;
- execute read-only DataFusion SQL;
- return JSON metadata and summaries to the local WebView, with explicit item
  and cell limits on selected collections.

The WebView receives display paths as local inspection context, but it cannot
submit an arbitrary filesystem path to a native read command. Enumeration and
activation accept only opaque Root, Entry, and Cursor references retained by the
native process. The WebView is also not trusted with complete Arrow buffers. Its
Tauri capability grants the default core permissions, the open dialog, and the
main-window-only `core:window:allow-start-dragging` command used by the fused
WebView title bar. No other window mutation permission is granted.

## Existing controls

The file/folder pickers, canonicalization, bounded Workspace discovery,
read-only SQL, evidence limits, revision stamp guard, opaque reference routing,
Open Latest, Root removal, and explicit Session close are implemented. Their
automated native and MockRuntime checks cover the non-picker contracts. The
current native pickers and complete GUI workflow received manual acceptance on
2026-08-04. Browser Mock evidence alone does not prove those native
interactions, so future cross-stack changes must rerun the manual smoke gate.

- Native file and folder pickers are the only interfaces that introduce new
  filesystem paths. Open Latest Revision accepts a Session ID and can reuse only
  the canonical path already retained by that native Session. Workspace listing
  and activation accept only opaque native references; the WebView cannot submit
  an arbitrary replacement path.
- A path selected by the direct file picker is canonicalized and must identify
  a regular file.
- A selected Workspace Root must be a canonical regular directory and not a
  symlink. Scans revalidate the Root and requested directory, skip symlinks and
  special entries, filter regular candidates by `.parquet` or `.pq`, and reject
  entries that resolve outside the selected Root. Activation revalidates the
  Root, candidate type, canonical containment, and current file stamp before
  opening or returning exact path-and-stamp Session matches.
- Workspace enumeration is count-bounded: at most eight Roots; 100 entries by
  default and 500 per page; 10,000 raw entries inspected and 5,000 retained per
  directory; 256 cached directories, 20,000 cached entries, and 1,024 active
  Cursors per Root. Root refresh invalidates old Entry and Cursor references.
- Removing a Workspace Root releases discovery state only. Existing Sessions
  and their revision-bound evidence remain open and independently closable.
- DataFusion `SQLOptions` rejects DDL, DML, and non-query statements.
- Session-scoped metadata, physical Page, inline-preview, and query commands
  reject a path when its observed size or modification time differs from the
  Session's opening stamp. Already cached evidence may remain visible with its
  old Revision label; it is not silently refreshed or treated as a byte
  snapshot.
- Closing a File Tab explicitly releases only its corresponding native Session.
  Session IDs are routing identifiers, not authorization secrets.
- Result rows, batch descriptors, metadata pages, inline-preview rows and leaf
  columns, and cell strings have count or length limits before crossing the
  Tauri interface. Physical Page scans additionally cap Pages per Column Chunk
  and bytes per header; inline preview applies an approximate response-accounting
  budget and retains at most 16 warnings. Projected column metadata that cannot
  fit that preview budget produces unavailable evidence rather than an
  unbounded row payload.
- Schema-field preview accepts a Parquet `fieldPath`, not a filesystem path, and
  rejects it above 4,096 characters before matching it against the
  Session-retained schema.
- Offset Index locations may be retained only when their declared aggregate
  size is no more than 16 MiB for one Session. They support Page-row mapping;
  the WebView does not receive arbitrary file offsets to drive native reads.
- Inline current-data preview is revision-scoped inspection, not SQL execution.
  It creates no Run or Plan and cannot replace Latest Run. Dictionary and Index
  Pages, and Data Pages without a trustworthy logical row range, return an
  explicit unavailable result rather than exposing encoded values as rows.
- Plan Artifacts and Plan Projections have explicit per-Artifact text, node,
  edge, attribute, metric, label, and warning limits. Any truncation or partial
  coverage is reported in the evidence payload.
- Plan Phase Pair consumes only one Inspection Session's Latest Run evidence.
  It adds no native command, persistence, filesystem access, network access, or
  cross-Run retention.
- The application has no deliberate network or shell/process interface.
- Workspace Roots, listings, and Explorer state are process-local. There is no
  filesystem watcher or persistence interface.
- Generated and secret-bearing paths are excluded from Git.

These controls reduce accidental capability. They do not make the application
a sandbox for hostile files or hostile SQL.

## Known limitations

- Tauri Content Security Policy is currently disabled with `csp: null`.
- The app is not packaged, code-signed, notarized, sandbox-entitled, or updated
  through a trusted channel.
- Query execution has no cancellation, timeout, memory limit, disk limit, or
  scan-byte budget. Count-limited WebView collections do not imply bounded
  native work.
- Inline preview is row/column/cell/response-accounting bounded but does not use
  the global query mutex, cancellation, or a general native memory budget. A
  physical Page request may scan as many as 100,000 bounded headers before
  returning one metadata page.
- IPC responses have no overall total-byte ceiling. Complete schema text,
  metadata strings, SQL, and result column count can still produce a large
  payload despite the collection and cell limits above. Plan-specific limits
  do not make the complete `QueryResult` byte-bounded, and the inline preview's
  approximately 2 MiB accounting budget is not a hard serialized IPC ceiling.
- Twin Canvas can render two bounded Raw Artifacts or Projections at once. It
  does not increase IPC data, but WebView memory and rendering work remain
  dependent on both captured Artifacts.
- The query mutex serializes execution; additional calls may wait rather than
  being rejected.
- The in-memory Session registry has no explicit open-Session or aggregate
  retained-footer memory limit. Each Session may additionally retain Offset
  Index locations when their declared size is within the 16 MiB cap. Several
  File Tabs can therefore retain more native and WebView memory even though
  only two Panes are visible.
- Workspace discovery count limits do not create an aggregate byte ceiling for
  retained names, display paths, or complete IPC payloads. A directory listing
  is point-in-time discovery rather than a watched filesystem snapshot;
  activation must still revalidate the selected candidate.
- Workspace containment and revision checks are path-based and are not bound to
  one descriptor-relative open. A concurrent filesystem mutation between
  canonicalization or metadata checks and `read_dir` / file open—including the
  opens used for Page inventory and inline preview—can create a
  time-of-check/time-of-use race, including a possible Root-boundary escape.
  The prototype assumes a trusted local user who is not racing those paths.
  Production use requires descriptor-relative component traversal and open
  (for example `openat` plus no-follow semantics) with containment and stamp
  derived from the same opened descriptors. This is a release blocker, and the
  current tests do not prove race-free containment.
- A malformed or adversarial Parquet file still exercises the Rust Parquet and
  DataFusion dependency stack.
- The Target Revision guard is based on path, size, and modification time. It
  is not a cryptographic integrity check and can miss a same-size replacement
  with the same timestamp.
- Non-null query and inline-preview values are formatted to strings before
  transport. Both previews are for inspection, not lossless export.
- Browser development mode uses mock data and provides no native security
  evidence.
- Dependency installation and the first Rust build may access package
  registries even though the running application has no intended network path.
- The provisional application identifier is not tied to a verified domain or
  signing identity. It must be reviewed before distribution.

## Safe use

- Run the prototype as a normal, unprivileged user.
- Prefer copies of valuable Parquet files while the Session, revision, and
  failure model is still experimental. An old Tab is cached evidence, not a
  durable snapshot of bytes that can always be queried later.
- Authorize only local directories whose visible names and paths are appropriate
  to expose in this single-user development WebView, and remove a Root when its
  discovery scope is no longer needed. Removing it does not close open Tabs.
- Do not open untrusted files on a sensitive workstation.
- Do not execute untrusted or unexpectedly expensive SQL.
- Monitor disk and memory use for large files or full scans.
- Do not expose the development WebView or Tauri commands to remote content.
- Do not redistribute a development binary as a trusted application.

## Reporting a vulnerability

There is no public vulnerability-reporting address or remote issue tracker
configured for this local repository. Report suspected vulnerabilities
privately to the repository owner through the existing internal communication
channel. Do not place credentials, private data, exploit code, or an unpatched
vulnerability in a public issue.

Before any public release, this section must be updated with a monitored private
contact, expected acknowledgement time, supported versions, and disclosure
process.

## Security gates before distribution

At minimum, a distributable build requires explicit decisions and verification
for:

- application identity, ownership, and license;
- a restrictive CSP and audited Tauri capabilities;
- query cancellation and enforceable resource budgets;
- dependency and supply-chain scanning;
- hostile/corrupt Parquet tests and fuzzing strategy;
- `.app` bundling, entitlements, signing, notarization, and update integrity;
- a private vulnerability-reporting channel;
- privacy and telemetry policy, even if the policy remains “no telemetry.”
