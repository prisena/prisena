# Security Policy

## Implemented Worker delegation seam and Application Worker Cutover

[ADR-0140](docs/decisions/0140-delegate-session-source-authority-to-format-workers.md)
changes the intended source interface to trusted first-party Workers receiving
explicit local paths or resolved remote scope and job-bound credentials. The
host keeps Connection/Keychain authority and resolves each job through the
Session's original binding; the Worker enforces read-only scope, expiry,
revocation and format-native object/Revision checks.

The host immediately rejects new reading jobs and their late results after revocation and
requires the Worker to confirm its read fence. Missing confirmation fails that
Worker's epoch, including its other Sessions. Retained zero-I/O structure stays
accessible in an acknowledging Worker. An ordinary Session/Window close
instead removes host authority immediately and requests background release,
without waiting for drain or killing a shared Worker solely for slow release.

This contract cannot retract copied credentials, path knowledge or requests
already sent to a service. Secret transport is bounded and private to the
native host/Worker channel; it remains forbidden in WebView messages,
settings, logs and diagnostics. Zeroization is best effort, not proof that
library copies are erased. Worker verification and process supervision do not
provide an OS sandbox or cloud-side credential revocation.

The common contract, host and Worker runtime enforce this delegation seam,
including post-capacity credential delivery and correlated Revision-revocation
acknowledgement. The Application Worker Cutover
([#322](https://github.com/prisena/prisena/issues/322), 2026-09-20) wired the
production format adapters and Worker-owned Session publication into the
application: the host keeps only engine-free S3 discovery
(`crates/prisena-core/src/remote_discovery.rs`) with its own SigV4 signer,
object bodies are read only by the Default Format Worker under a delegated
`SessionSourceAuthority`, and remote Worker Sessions publish no in-process host
read ledger. No remote or release acceptance follows from the cutover itself.
The [native interface](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md) is the
implementation reference; later sections preserve current controls and risks.

[ADR-0141](docs/decisions/0141-own-inspection-sessions-in-format-workers.md)
also moves native Session identity/publication and supported resource-limit
enforcement into the Worker. The host still validates Window ownership,
Worker epochs and bounded payloads, but does not independently audit Worker
retention or enforce a cross-Worker structure-account ledger. Reported use is
not RSS or verified total memory. Delivered bounded Run evidence may remain
after epoch loss; it cannot authorize new reads or recover Worker state. The
cut-over host follows these rules; resource-admission descriptions below that
name the retired static kernel are historical evidence only.

[ADR-0142](docs/decisions/0142-run-worker-operations-as-asynchronous-jobs.md)
accepts separate private gRPC control/bulk connections with explicit Protobuf
validation and bounded private JSON. A method deadline never implies Job
cancellation; explicit cancel/revoke acknowledgement or enforced drain failure
fences the Worker epoch. Settings may adjust the declared Job/result limits,
while fixed wire/parser bounds and read-only SQL remain mandatory. Secrets are
absent from policy snapshots and result reports. Duplicate submission,
receipt/expiry and owner-loss rules must prevent repeated execution and orphan
Session retention. The cut-over application dispatches every format
operation through this Job protocol; release acceptance of these enforcement
rules is not claimed.

[ADR-0143](docs/decisions/0143-route-query-by-target-kind-and-capability.md)
keeps read-only SQL admission and exact source/Revision enforcement in the
executing Worker. The host authorizes a Session-bound Query route and checks
common ownership/schema/bounds without an engine parser. A second Query
provider cannot inherit another Worker's Session or receive source authority
through fallback. Reserved future compute-channel credentials are distinct from
storage credentials; source names and local picker grants do not authorize
uploads or prove cluster access. Killing a wrapper does not prove remote work
stopped. These are accepted design requirements, not implemented remote support.

[ADR-0144](docs/decisions/0144-build-one-default-format-worker-with-the-application.md)
requires the packaged application to contain one exact platform-matched Worker
Package and its declared helpers. A phase-complete build receipt binds current
closed source to the assembled host/frontend/Worker/resource tree but does not
replace runtime artifact/Hello checks, code signing, notarization or Gatekeeper.
`format-host:check` must reject engine, format, Worker-runtime and helper
dependencies through normal and build edges for both supported macOS target
graphs. The cutover removed static fallback and mixed-provider paths, and
`bun run prisena:build` is the only application build; signing, notarization
and release acceptance remain unclaimed.

[ADR-0145](docs/decisions/0145-derive-frontend-capability-availability-from-live-worker-state.md)
exposes only bounded trusted Worker entry/function/profile identities, safe
diagnostic codes and opaque retry references through the Format Capability
Directory. It never sends paths, raw native failures, credentials, endpoints,
process IDs or build state. Renderer Callability and Retry controls are
presentation: native code rechecks Entry State Revision, Worker epoch, catalog,
owner and source on every action. Invalid/stale directory state disables calls
without erasing last-delivered evidence or falling back to compiled Functions.
The cut-over frontend routes every native read through this directory; native
and visual acceptance evidence remains with #323.

[ADR-0146](docs/decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
delegates one canonical local parent identity and create-only child name to the
trusted Worker. It is cooperative path scope, not descriptor confinement; no
Session, remote credential or existing-table write authority accompanies it.
Helpers run only as direct Worker children with cleared environment, bounded
pipes and no shell/PATH, inherit supervised process-group cleanup and receive
no secrets. Host result receipt never authorizes publication/deletion, and
ambiguous Worker loss never triggers automatic cleanup or overwrite. The
cut-over Worker owns the production writers and both packaged helper closures;
release acceptance of these controls is not claimed.

## Workspace-owned Editor Windows

ADR-0119 permits only the owning application's exact URL with a fixed Editor
Window fragment to create a linked popup. The native shell denies other popup
destinations and navigation away, records the owner/child relationship, and
closes children when the Workspace owner closes. The exact opened child must
connect before the frontend moves any Tab. Its UI reads projections and calls
the opener's existing actions; native Session registries, source permissions,
Open budgets and query serialization remain owned by the original Workbench.
This same-origin UI relationship is not an isolation boundary or a sandbox.

ADR-0124 makes each presentation an independent top-level macOS window. The
owner/Editor relationship is recorded in the application directory, never as
an AppKit parent that couples native movement or Spaces. Native geometry,
focus/restore and Editor close commands still derive the Workspace owner from
the invoking Window and validate the requested native label against that
directory. They grant no new source authority and cannot manage another
Workspace's windows. Native focus/closed events are directed to that owner;
Open menu actions target only the focused window's owner, and Settings targets
only the focused presentation.

ADR-0120 gives each popup a fresh WebKit user-content controller before Wry
installs its scripts and message handler. WebKit's supplied opener configuration,
data store and immutable URL-scheme handlers remain shared; this does not claim
independent native IPC authority. Editor Window movement uses AppKit's system
title bar, so its capability now contains only `core:default`, with no dialog
or `allow-start-dragging` permission. Source operations still use the owner's
existing actions.

ADR-0122 makes that ownership rule enforced rather than merely intended. The
command extractor that derives a Workbench from the invoking native Window
refuses the fixed Editor Window label namespace instead of resolving it, so a
child cannot obtain a native Workbench, Root, Session registry or Open budget
of its own. That invariant now holds for every Workbench-deriving command path
rather than for the extractor family alone: every such command takes the
extractor, the directory offers no Window-shaped lookup at all, and the
remaining label lookup is Workspace-owner-only by contract and assertion.
Closing a child only removes registry entries.

A native Open picker may be presented on an Editor Window, because the child's
Command Center runs action closures the owner holds and the sheet would
otherwise appear on a Window the reader is not looking at. The requested Window
is honoured only when the shell's own Editor Window registry maps it to exactly
the calling Window; any other label falls back to the owner rather than failing
the Open. Presentation is all that moves: the Workbench, Open budget, Open
Attempt registry and resulting Session stay with the caller, and the Editor
Window capability still carries no dialog permission, so a child cannot open a
picker itself. All of this is a consistency rule inside one trusted same-origin
relationship, not an isolation boundary.

## Offline generated-output authority — implemented baseline

ADR-0091 adds local creation only through the Generator Activity. The native
caller resolves its exact local Root or a separate native-picker directory
reference; the WebView cannot submit an arbitrary destination path. Output
names are constrained and only a new child directory may publish. A retained
directory handle and exclusive rename protect existing names; complete results
are addressed by Window-owned opaque references before normal fresh Open.

Cancellation and publication share a terminal claim. Close/quit fence delayed
admission and drain workers before exit. Cleanup traverses held directory
handles with no-follow child opens, refuses changed root identity, and reports
failure instead of walking a substituted pathname. Existing SQL, Session
providers, opened tables and remote Connections remain read-only.

The bundled Java helper receives a clean environment and owned temporary/home
directory, no Connection credentials, and no usable command PATH. Its fixed
ORC/Hudi writer entry points use local storage without catalog/site settings;
the runtime has been exercised with network activity denied. This is not an OS
writer sandbox: upstream writers still use local paths, and concurrent local
path manipulation remains a prototype limitation. Force termination can leave
unpublished staging. Build-time downloads are checksum-verified and separate
from offline runtime use; notices and dependency manifests ship with the helper.
See [the generator contract](docs/DATA_GENERATOR.md) for verification and limits.

ADR-0089's advanced controls are closed typed values, never a free-form writer
property map. Unknown keys/enums, invalid values and incompatible settings are
rejected before output creation. Conservative layout limits bound projected
Parquet Row Groups/pages and table-file counts. Java protocol 2 requires an
explicit marker and a strictly decoded options object, so an older helper
cannot silently generate a different configuration.

## Supported versions

Prisena has no supported production release.

| Version | Status |
| --- | --- |
| `main` / `0.1.x` | Experimental development prototype; best-effort fixes only |

This policy documents the current trust model and known limitations. It is not
a security guarantee.

## Trust model

The current application is designed for one trusted local macOS user inspecting
local Parquet files. Each native Window may retain zero or one user-authorized
local-directory discovery Root and several revision-bound local Inspection
Sessions. A native directory derives the caller from the trusted
WebviewWindow label and isolates Root, Session, opaque-ID, and Open-attempt
state between Windows; only query execution is serialized process-wide. The
application still adds no directory-backed dataset, remote data plane,
multi-user isolation, server, telemetry, or update channel.

The native process is trusted to:

- open files selected through the macOS/Tauri picker and retain their canonical
  paths in opaque process-local Sessions;
- open directories selected through the native folder picker, retain their
  canonical paths behind opaque process-local Root references, and enumerate
  bounded lazy pages of directories and regular `.parquet` or `.pq` candidates;
- focus the existing owner of a canonical Root, bind a truly blank caller, or
  create a new owned Window, never appending a second path to one Window;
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
submit an arbitrary filesystem path to a native read command or select another
Window's Workbench. Enumeration and activation accept only opaque Root, Entry,
Cursor, and Session references retained by the invoking Window's native owner.
The WebView is also not trusted with complete Arrow buffers. The Tauri
capability is scoped to the exact `main` label and native-minted
`prisena-window-*` labels; it grants default core permissions, the open dialog,
and `core:window:allow-start-dragging` for the fused title bar. It does not use
the unrestricted `*` Window pattern or grant another window-mutation command.

An opened Paimon table directory's own metadata — snapshot JSON, manifest
lists, manifests, manifest entries, and index manifests — is untrusted input,
exactly like a Parquet footer. It names other files, and the dependency
follows those names.

## Accepted remote trust extension — implemented, not release-accepted

ADR-0053 through ADR-0056 and
[`docs/S3_REMOTE_READING.md`](docs/S3_REMOTE_READING.md) define the security
contract for the Connection-based S3-compatible slice. Settings, credential,
Window ownership, guarded transport, remote Root, complete remote Parquet
Session, and the guarded remote Paimon append-only vertical slice are
implemented. Remote Paimon freezes a positive/negative object closure and uses
fresh purpose budgets for Preview and Query. Broader provider/adversarial, native, and
release gates are not complete. The supported application claim remains
local-only until those gates pass.

A Tauri-composed `prisena-core::application_settings` owner opens an owner-only
application-config directory descriptor, accesses fixed children relative to
that descriptor, creates an owner-only lifetime lock, rejects lock/mirror
symlinks and non-regular mirrors, enforces the 8 MiB bound before parsing,
exposes second-process contention, and strictly classifies typed V1 mirrors as
ready, recovery-required, unsupported-version, or damaged. It retains validated
non-secret Connection, Mount, and tombstone records in the native snapshot;
checks exact discriminators, field grammars, identities, cross-record
references, and the 256/32/1,024/256 limits; and runs no cleanup or remote
operation. One internal cleanup-reconciliation transition now uses exact
document-revision concurrency and an atomic backup-then-primary mirror commit;
an indeterminate post-commit failure freezes that settings owner. Explicit
backup recovery preserves the same revision, verifies the classified primary
identity, and quarantines its unreadable bytes before replacement. Typed
Connection/Mount/cleanup mutations are validated as whole candidate documents
before the same commit boundary. `ConnectionAuthority` owns native identities,
revision gates, safe projections, and non-serializable leases. The macOS shell
composes an owner-Window secure AppKit Sheet and exact device-local Keychain
stage/read/update/delete operations. Separately, the native
`remote_access` path performs revision-guarded HEAD/range requests, retains
complete Parquet and Paimon structure arenas, serves guarded live reads and
private DataFusion readers, and shares only validated revision-keyed cache
blocks. Paimon's injected Operator admits no write/delete/rename/create-dir or
unknown post-Open object operation.
The deterministic unit and loopback suites cover its current adversary
contract. Remote Open Latest
reacquires a fresh Generation only through the retained Session's exact
still-live Connection Revision and Mount binding. The Connections Activity,
bounded Bucket Discovery/manual Mount, remote Root, safe summaries, and typed
remote Session failures are composed through Tauri. The broader remote Paimon
fixture/adversarial matrix, signed native, and signed/notarized delivery gates
are not complete.

The currently implemented, host-mediated access path keeps network and
credential authority in the native host process:

- The WebView receives only sanitized Connection/Mount/status/evidence
  projections. It cannot receive or submit a Credential Secret, provider,
  signed request, raw object URL/key, service continuation token, Version ID,
  ETag, native capability, byte offset, or range.
- Static credentials enter through an owner-Window AppKit secure Sheet and are
  stored as one non-synchronizing, device-local, when-unlocked Keychain item.
  The native settings document stores only an opaque Binding identity and
  non-secret Source/configuration. Environment-only, one named Shared Static
  Profile, and anonymous are explicit non-fallback Sources; no default AWS
  provider chain, SSO, credential process, ECS, or IMDS path is admitted.
- During development bring-up, environment-only and the named standard shared
  static profile are the actionable default Sources because the unsigned build
  cannot write the Data Protection Keychain. Environment values and standard
  `~/.aws/credentials` / `~/.aws/config` files remain plaintext user-managed
  inputs; Prisena never copies them into settings, never follows ambient profile
  or path overrides, and never silently falls back between Sources. This is an
  explicit interim tradeoff, not a claim that those Sources provide secure
  storage.
- Every native remote operation requires an opaque Access Lease bound to one
  exact Connection Revision, independently resolved Credential Generation,
  target scope, transport policy, and revocation gate. Connection edit never
  rebinds an existing Session. Prior-Revision revocation and deletion reject
  new work and late results without erasing retained evidence.
- HTTPS with system trust is the default. Cleartext HTTP is permitted only when
  explicitly selected by that Connection Revision and remains continuously
  warned. The choice does not permit invalid certificates, HTTPS-to-HTTP
  redirect downgrade, or cross-origin signed redirect replay.
- A remote object is readable only through a Version-ID-qualified or
  ETag-conditioned Object Revision. The weaker tier also validates size,
  Last-Modified, range, and response identity and fails closed when a condition
  is missing, ignored, or inconsistent. ETag is an opaque entity tag, not a
  digest. A malicious/nonconforming service that ignores conditions or reuses
  ETag, size, and time remains a documented residual risk.
- Remote Paimon receives only a same-Connection-Revision, same-bucket,
  canonical-prefix-contained read capability. Every queryable object must be
  in the complete Validated Object Closure at an exact Object Revision.
  Absolute/external/cross-bucket/parent/sibling references and
  `_EXTERNAL_PATH` fail closed; incomplete closure disables whole-table query.
  This is capability confinement, not a hostile-process or network sandbox.
- Parquet data and query paths use guarded ranges. Ignored Range or a returned
  full object is an error, not permission to stage it. Small Paimon metadata may
  be completely read only for a declared purpose under the exact #137 budgets.
  One retry/cache/request ledger applies to inspection, Paimon, DataFusion,
  Root Check, and Bucket Discovery.
- Successful remote Open must consume ADR-0050 through ADR-0052's complete
  Structure Snapshot and atomic Session Publication Point. Later structure
  navigation performs no network I/O. Preview, Page Detail, query, and
  separate-target Open remain Live Source Reads and can become unavailable
  without invalidating retained evidence.
- The native settings document uses strict limits, optimistic concurrency,
  owner-only files, a lifetime OS lock, atomic committed mirrors, explicit
  recovery, and non-authorizing cleanup/deletion tombstones. Corrupt,
  unsupported, second-process, or commit-indeterminate state never silently
  resets or widens authority.

The compatibility claim is limited to operations Prisena uses and tests; it is
not complete S3 support. Deterministic HTTP adversaries remain authoritative.
The digest-pinned Silo service is external development/CI infrastructure only,
and final artifacts must pass the clean-job exclusion audit in #139. Browser
Mock evidence never proves this trust boundary.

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
- Workspace enumeration is count-bounded per Window-owned Root: 100 entries by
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
- Workspace Roots, listings, and Explorer state are Window-owned and
  process-local. There is no filesystem watcher or Workspace persistence
  interface.
- Generated and secret-bearing paths are excluded from Git.
- Opening a Paimon table directory validates every name the pinned snapshot's
  closed manifest set can cause to be opened — its manifest-list, manifest,
  and each manifest entry's data, changelog, deletion-vector, and index file
  names — against an allowlist before that name is used to open anything. A
  name is accepted only when it is non-empty, is neither `.` nor `..`,
  contains no `/` or `\`, and consists only of ASCII alphanumerics, `.`, `_`,
  and `-`; an accepted name is then joined onto the directory the snapshot's
  own structure predicts, so it resolves where the structure says by
  construction rather than by a second check. A present `_EXTERNAL_PATH` on a
  data file is a violation. This containment is temporal, not physical: reads
  are confined by validating names before they are used, not by confining the
  process, and it must not be described as a sandbox.
- The same walk that enforces this containment also produces the structure
  evidence the routes render, so evidence cannot exist for a path the walk
  never validated. A File Reference for drill-in into a data file can be
  minted only by that walk, so containment extends to drill-in by
  construction rather than by a separate check.
- A containment violation disables query for the whole table, with an
  explicit reason, rather than excluding the offending files and querying the
  rest: a partial read would return quietly wrong rows. The validating walk
  is itself bounded to 20,000 validated manifest entries and 64 MiB of
  manifest bytes charged from `stat`, not from attacker-declared sizes;
  exceeding either bound disables query and marks the structure
  validated-through-N without refusing the open.
- Prisena constrains its own calls into the Paimon dependency: it constructs
  no REST catalog, no REST environment, and no Paimon-owned cloud `FileIO`
  (`rest_env` is always `None`). Remote Paimon receives only the caller-owned
  contained Operator from `remote_access`. Prisena calls no vector-search, hybrid-search,
  full-text, or index-build builder, and registers no user-defined table
  function through the dependency's SQL context. `reqwest` and `libloading`
  are linked by the dependency and unreachable on this path; neither can be
  removed by feature selection.
- The registered Paimon table provider implements `insert_into`. DataFusion
  `SQLOptions` rejects DDL, DML, and non-query statements for every Session;
  remote Paimon additionally rejects mutation at the injected Operator. Local
  Paimon still relies on the statement policy, so relaxing it touches the
  product's read-only guarantee.

These controls reduce accidental capability. They do not make the application
a sandbox for hostile files or hostile SQL.

## Known limitations

- Connection-based S3 remote Parquet access, the remote Paimon append-only
  vertical slice, Object Revision guards, native
  multi-Window one-path ownership, and Keychain credential handoff are
  implemented with deterministic coverage; the pinned Silo compatible subset
  also passes, including real remote Paimon Open and Query before and after
  restart; deterministic PK/DV/schema-evolution/ORC Query also passes. Signed
  native interaction, broader provider/adversarial coverage,
  signing/notarization, and final artifact acceptance still block a supported
  remote data-plane claim.
- Even after implementation, the ETag-conditioned Object Revision tier will be
  observational rather than cryptographic or provider-versioned. A hostile or
  nonconforming compatible service may defeat it by ignoring conditions or
  reusing all observed identity fields.
- Remote containment will confine only the capabilities Prisena issues. It will
  not sandbox the server, network, TLS trust store, dependency code, DataFusion,
  or the native process.
- Explicit cleartext HTTP will expose object names, credentials/signatures, and
  data to network observers and modifiers. Continuous UI warnings reduce
  accidental use but do not make cleartext safe.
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
  File Tabs can therefore retain more native and WebView memory independently
  of how many recursive Split Tree Panes are visible.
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
- That same path-based containment limitation applies to an opened Paimon
  table: a name that passes the open-time allowlist may still be a symlink
  pointing outside the table directory, and symlinks are not separately
  checked here either.
- A malformed or adversarial Parquet file still exercises the Rust Parquet and
  DataFusion dependency stack.
- Paimon manifest decoding is an accepted denial-of-service exposure:
  decompressed size is unbounded and the decoder preallocates from an
  attacker-supplied entry count, so a malicious manifest can abort the
  process and take other open Sessions with it. This is accepted, not a
  release blocker, and is part of a recorded upstream report for
  apache/paimon-rust that has not been filed.
- One property of the Paimon dependency is easy to mistake for a safeguard
  and must not be relied on as one: its local storage operator is rooted at
  `/`, and its object-store layer rejects any operation path containing `..`,
  so a manifest-supplied name with a parent segment happens to fail on its
  way through. That is incidental normalization inside a transitive
  dependency, not a guarantee, and it is no defense at all against the case
  that matters: an absolute path such as `/etc/passwd` contains no `..`,
  resolves inside that root, and is read without complaint. The allowlist
  gate described under Existing controls, not this incidental behavior, is
  what refuses that case.
- The Target Revision guard is based on path, size, and modification time. It
  is not a cryptographic integrity check and can miss a same-size replacement
  with the same timestamp.
- Non-null query and inline-preview values are formatted to strings before
  transport. Both previews are for inspection, not lossless export.
- Browser development mode uses mock data and provides no native security
  evidence.
- Dependency installation and the first Rust build may access package
  registries even though the running application has no intended network path.
- The selected application identifier is `app.prisena.desktop`, and the future
  Connection credential service is
  `app.prisena.connection-credential.v1`. Control of `prisena.app` and a signing
  identity are not yet verified, so distribution and real persistent Keychain
  items remain blocked. A later identity change requires explicit settings,
  Keychain, signing, and application-container migration.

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
- Paimon support: no release may claim it unless the open-time containment
  gate exists; that gate is implemented and covered by adversarial fixtures,
  and the first slice it gates is now implemented end to end, but the symlink
  and denial-of-service limitations recorded above still apply to it;
- `.app` bundling, entitlements, signing, notarization, and update integrity;
- if Connection/remote access is present: the complete deterministic protocol,
  credential, Object Revision, range, retry/cache/budget, Paimon closure,
  Session/query, and secret-sentinel matrix from #139;
- signed native macOS acceptance for owner-Window AppKit Sheet, Keychain lock/
  replacement/cleanup, several native Windows, revocation, remote unavailability,
  and WKWebView secret/network absence;
- the exact digest-pinned Silo integration lane for only its assigned compatible
  subset, with hermetic cleanup and no silent skip/fallback;
- a separate clean macOS build and exact `.app`/archive inventory, signature,
  sentinel, dependency, resource, sidecar, and delivered-hash audit proving no
  Silo/client/image, test harness/binary, credential, fixture, data, or log is
  shipped;
- a private vulnerability-reporting channel;
- privacy and telemetry policy, even if the policy remains “no telemetry.”
