# Security Policy

The current product is a macOS data engineering application supporting local
Parquet inspection, read-only SQL and new Parquet test-data generation.
Other formats are under development and disabled by default
([ADR-0149](docs/decisions/0149-focus-the-default-product-on-parquet.md)). The
controls and known risks below also cover explicit development configurations
and remote-access work; the narrower default does not close their release gates.

## User-controlled credential vault (ADR-0152)

The application host now owns one SQLCipher 4.19.0 credential vault shared across
Windows. Master-password protection is the default. An explicitly confirmed
fixed public default key is available: anyone obtaining that database can decrypt
it with the key published in the source. This is weak protection, despite the
ciphertext file format. No per-install key file or OS Keychain authorization is
required. The protection mode remains visible; cleanup of old weak copies must
finish before the interface reports full master-password protection.

Native AppKit sheets collect both master passwords and service credentials;
WebView commands and events contain intents and safe status only. Manual lock
prevents later vault reads but does not revoke already issued Generations or
cancel running tasks. Forgotten-password reset archives the old ciphertext and
requires re-entry; it cannot recover secrets. Old backups retain their original
protection. Mode changes use a verified staged database and durable manifest
publication. File ownership, bounds, no-follow checks and the process lock are
implemented for macOS/Unix; do not infer Windows filesystem acceptance.

The current schema-V5 Settings document retains the credential migration
introduced in v4: only vault-static and anonymous sources are admitted. Earlier
non-secret Connections and Mounts are preserved, saved credentials require
re-entry, and missing vault Bindings are minted. Existing Keychain items and
external AWS files are neither read, imported nor deleted; no legacy resolver
or default credential chain remains.

The immutable root Cargo patch pins the public `prisena/rusqlite` native adapter
source. Preserve its local source-build, runtime engine/schema/integrity checks
and no-system-SQLite fallback policy; dependency-pin changes require the vault
and native integration gates. The vault protects stored credentials, not an
already-compromised native process. See [current behavior and validation](docs/CREDENTIAL_VAULT.md)
and [ADR-0152](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md).
Application distribution and signed-artifact acceptance remain separate.

Superseded Worker/Keychain migration descriptions are preserved in the
[security history](docs/research/security-history-20260926.md).

## Worker delegation and plugin boundaries

Each selected complete Parquet plugin is a repository-owned frontend/backend
pair with its own immutable native package and lazy application-wide Worker
process. Windows share their plugin's process; scheduling, resource limits and
failure are per plugin. Other selected development formats retain their
aggregate Worker. Frontend plugins share the Workbench, so this composition is
neither frontend isolation nor an OS sandbox. The default selects only the full
`parquet` plugin; extra Parquet implementations and formats require explicit
development configurations. See [composition](docs/FORMAT_PLUGIN_COMPOSITION.md)
and [the native contract](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md).

The Host owns Window/Connection/vault authority and engine-free S3 discovery.
Workers receive explicit local paths or resolved remote scope. Remote reading
Jobs acquire fresh job-bound credentials after capacity is reserved, through the
Session's original Binding/Connection Revision. The owning Worker alone reads object bodies,
validates read-only scope, expiry, format-native Revision and object closure,
and publishes its retained Session. The Host has no format arena, engine,
writer, body-read ledger or static fallback. Accepted Jobs, Sessions, Reopen,
Open Latest and immutable Runs retain their producer; a default change cannot
supply a replacement provider for existing authority.

Connection revocation immediately rejects new reading Jobs and late results.
The Worker must acknowledge its exact read fence; missing acknowledgement
fails that Worker's epoch, including its other Sessions. Retained zero-I/O
structure remains accessible in an acknowledging Worker. Ordinary Session/Window
close instead removes host authority immediately and requests background
release. Slow ordinary release alone does not terminate a shared Worker.

This contract cannot retract copied credentials, path knowledge or service
requests already sent. Secrets use bounded private native Host/Worker channels
and never enter WebView messages, Settings, logs or diagnostics. Zeroization is
best effort and cannot prove that library copies are erased. Vault lock denies
new credential acquisition, while already-issued Generations continue; it is
not Connection revocation or cloud-side credential revocation.

Private inherited Unix streams carry separate gRPC control and bulk lanes,
with exact package/catalog/epoch correlation, explicit Protobuf validation and
bounded private JSON. A method deadline does not cancel a Job. Missing explicit
cancel/revoke acknowledgement or enforced cancel-drain failure fences that
Worker's epoch. Duplicate submission, receipt/expiry and owner-loss rules
prevent repeated execution and release unclaimed orphan Sessions. Fixed
wire/parser bounds remain mandatory even when Settings change the admitted
Job/result policy. Policy snapshots and reports contain no secrets.

The Host checks native Window ownership, exact epochs and bounded results. It
does not independently audit Worker retention or enforce a cross-Worker
structure-account ledger. Reported retained use is not RSS or verified total
memory. Delivered immutable Runs can survive Worker loss but cannot authorize
new reads. Native delivered-result snapshots remain owner-lived after the last
Session reference closes; zero Workbench references do not establish zero
native bytes or a constant-memory guarantee for a long-lived Window.

Read-only SQL admission and exact source/Revision enforcement belong to the
executing Worker. The Host validates the Session-bound Query route without an
engine parser. A second Query provider cannot inherit another Worker's Session
or receive authority by fallback. External compute-channel credentials remain
reserved and distinct from storage credentials; source names and local picker
grants authorize neither uploads nor cluster access. Killing a wrapper cannot
prove remote work stopped. Implemented S3 storage reading remains a separate
read-only path without release acceptance.

The [Application Build Plan](docs/APPLICATION_BUILD_PLAN.md) binds each selected
platform-matched package and the matching Host/frontend/resources to exact
source and phase-complete receipts. Runtime artifact and Hello verification
remain required. Public SDK identity, plugin-private schemas and artifact bytes
are separate checks; none accepts unverified or mixed-build code. There is no
runtime plugin directory, installer or fallback implementation.
`format-host:check` rejects engine, format, Worker-runtime and helper dependencies
through normal/build edges on both macOS targets. These controls do not replace
Developer ID signing, entitlements, notarization or Gatekeeper acceptance.

The Format Capability Directory exposes only bounded trusted entry/Function/
profile identities, safe diagnostic codes and opaque Retry references. It
excludes paths, raw native failures, credentials, endpoints, PIDs and build
state. Renderer Callability/Retry are presentation: native code rechecks Entry
State Revision, epoch, catalog, owner and source on every action. Invalid/stale
directory state disables new calls without erasing delivered evidence or
falling back to compiled Functions. Local [SDK native acceptance](docs/research/parquet-plugin-sdk-acceptance-20260926.md)
records its exact scope; it does not close the security gates below.

Generate delegates one canonical local parent identity and create-only child
name to the trusted Worker. This is cooperative path scope, not descriptor
confinement; it conveys no existing-table write, Session or remote credential
authority. Worker-local cancellation/publication and complete output validation
precede no-replace publication. Host receipt does not authorize publication or
deletion. Ambiguous Worker loss cannot trigger automatic adoption, retry,
overwrite or cleanup. The selected Rust writers run in their owning Worker;
ORC/Hudi generator helpers are retired. Distribution acceptance remains separate.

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

ADR-0147 removes the ORC C++ and Hudi JVM writer helpers. The retained six
Rust writers run inside the Worker with no additional generator subprocess.
Concurrent local path manipulation remains a current limitation; forced
termination can leave unpublished staging.
See [the generator contract](docs/DATA_GENERATOR.md) for verification and limits.

ADR-0089's advanced controls are closed typed values, never a free-form writer
property map. Unknown keys/enums, invalid values and incompatible settings are
rejected before output creation. Conservative layout limits bound projected
Parquet Row Groups/pages and table-file counts. ORC/Hudi writer options are no
longer accepted; the two former helper protocols are historical.

## Supported versions

Prisena has no supported production release.

| Version | Status |
| --- | --- |
| `main` / `0.1.x` | Development build; best-effort fixes only |

This policy documents the current trust model and known limitations. It is not
a security guarantee.

## Trust model

The application is intended for one trusted local macOS user. A native
Window owns zero or one user-authorized local-directory or S3 Mount discovery
Root and several revision-bound Inspection Sessions. The native Window
directory derives ownership from the trusted WebviewWindow label and isolates
Root, opaque handle and Open-attempt state between Windows. The Host owns
Window/Connection/vault authority, engine-free discovery and bounded
presentation records. Each selected complete Parquet plugin's Worker owns its
Sessions, source-body reads and Jobs; selected development formats use their
aggregate Worker. The default build selects Parquet inspection, Query and the
Parquet writer. Strict build configurations declare any development formats,
additional Parquet plugins or omitted capabilities. The implemented
S3-compatible data plane is not release-accepted. The application has no
multi-user isolation, inbound server, telemetry or update channel.

These trusted native modules can:

- accept local file/table or directory selections only through native picker
  or Root authority, recognize selected public formats from verified inventory,
  and enumerate bounded lazy pages through opaque references;
- focus the existing owner of a canonical Root, bind a blank Window or create
  a new owned Window without appending a second Root to one Window;
- accept a discovered candidate under its current Root authority and carry an
  exact source grant into Worker Open, even if Root discovery state later
  refreshes or closes; an already accepted request is not re-admitted through
  the Root's later generation;
- delegate exact local paths or contained remote scope and fresh job-bound
  credentials to the selected Worker, which validates format-native Revision,
  object closure and read budgets before publishing a Session;
- run read-only DataFusion SQL as a Worker Query Job only when public Query is
  compiled; the default policy admits one active Query per Worker and at most
  one unfinished Query per Session, with configurable bounded scheduling;
- return bounded private evidence through gRPC to the Host and only decoded,
  bounded presentation projections to the local WebView.

The WebView receives display paths as local inspection context, but it cannot
submit an arbitrary filesystem path to a native read command or select another
Window's Workbench. Enumeration and activation accept only opaque Root, Entry,
Cursor, and Session references retained by the invoking Window's native owner.
The WebView is also not trusted with complete Arrow buffers. The Tauri
capability is scoped to the exact `main` label and native-minted
`prisena-window-*` labels; its declared permissions are `core:default` and
`core:window:allow-start-dragging` for the fused title bar. Native picker commands
validate their own Window/source authority; the renderer has no generic dialog
permission. The separate `prisena-editor-*` capability contains only
`core:default`. Neither capability uses an unrestricted `*` Window pattern.

An opened Paimon table directory's own metadata — snapshot JSON, manifest
lists, manifests, manifest entries, and index manifests — is untrusted input,
exactly like a Parquet footer. It names other files, and the dependency
follows those names.

## Accepted remote trust extension — implemented, not release-accepted

ADR-0053 through ADR-0056 and
[`docs/S3_REMOTE_READING.md`](docs/S3_REMOTE_READING.md) define the security
contract for the Connection-based S3-compatible slice. Settings, credential,
Window ownership, guarded transport, remote Root, complete remote Parquet
Session, and contained remote Paimon/Iceberg/Delta/Hudi adapters are
implemented. Remote Paimon freezes a positive/negative object closure and uses
fresh purpose budgets for Preview and Query. Recorded deterministic and pinned
Silo runs covered their stated compatible subsets; the Silo lane and the Rust
integration tests that drove real Workers were removed on 2026-09-26, leaving
unit-level deterministic coverage. Broader provider/adversarial, native and
release gates are not complete. The supported application claim
remains local-only until those gates pass.

A Tauri-composed `prisena-core::application_settings` owner opens an owner-only
application-config directory descriptor, accesses fixed children relative to
that descriptor, creates an owner-only lifetime lock, rejects lock/mirror
symlinks and non-regular mirrors, enforces the 8 MiB bound before parsing,
exposes second-process contention, and strictly classifies the current V5 mirror
as ready, recovery-required, unsupported-version, or damaged. It retains validated
non-secret Connection, Mount, and tombstone records in the native snapshot;
checks exact discriminators, field grammars, identities, cross-record
references, and the 256/32/1,024/256 limits; and runs no cleanup or remote
operation merely by parsing the document. Settings mutations use exact
document-revision concurrency and an atomic backup-then-primary mirror commit;
an indeterminate post-commit failure freezes that settings owner. Explicit
backup recovery preserves the same revision, verifies the classified primary
identity, and quarantines its unreadable bytes before replacement. Typed
Connection/Mount/cleanup mutations are validated as whole candidate documents
before the same commit boundary. `ConnectionAuthority` owns native identities,
revision gates, safe projections, and non-serializable leases. The macOS shell
composes owner-Window secure AppKit sheets and the process-wide vault adapter.
Credential staging, Settings commit compensation and deferred Binding cleanup
remain native operations. The Host's `remote_discovery` performs
engine-free, read-only S3 candidate discovery; the Worker alone reads object
bodies through delegated source authority, freezes format-native positive and
negative observations, retains structure arenas and serves guarded live reads
and private provider readers. Its remote adapters use revision-guarded
HEAD/range requests and validated revision-keyed cache blocks. Paimon's
injected Operator admits no write/delete/rename/create-dir or unknown
post-Open object operation.
The deterministic unit and loopback suites cover its current adversary
contract. Remote Open Latest
reacquires a fresh Generation only through the retained Session's exact
still-live Connection Revision and Mount binding. The Connections Activity,
bounded Bucket Discovery/manual Mount, remote Root, safe summaries, and typed
remote Session failures are composed through Tauri. The broader remote Paimon
fixture/adversarial matrix, signed native, and signed/notarized delivery gates
are not complete.

The Host mediates Connection and vault authority, resolves fresh credentials
for each reading Job and delegates only its accepted scope. The Worker holds
those job-bound credentials and performs the object-body network reads:

- The WebView receives only sanitized Connection/Mount/status/evidence
  projections. It cannot receive or submit a Credential Secret, provider,
  signed request, raw object URL/key, service continuation token, Version ID,
  ETag, native capability, byte offset, or range.
- Static credentials enter through owner-Window AppKit secure sheets and are
  stored in the selected master-password or explicitly warned public-default-key
  vault. Settings retain only opaque Binding IDs and non-secret configuration.
  Current sources are vault-static or anonymous. No environment/profile/Keychain
  fallback or default credential chain is admitted.
- A vault lock prevents subsequent acquisition but leaves already issued
  credential copies usable by their accepted operations. It does not assert
  erasure from arbitrary memory, swap, crash dumps or remote service requests.
- Host discovery and Root operations require an opaque Access Lease bound to
  one exact Connection Revision, independently resolved Credential Generation,
  target scope, transport policy and revocation gate. Worker reading Jobs
  receive a delegated source authority and fresh job-bound credentials through
  that retained binding. Connection edit never rebinds an existing Session;
  Prior-Revision revocation and deletion reject new work and late results
  without erasing retained evidence.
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
  Host discovery and Worker reading each apply their own purpose-bound
  retry/cache/request budgets; there is no cross-process aggregate byte ledger
  that proves a total RSS or network-use limit.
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
The digest-pinned Silo service was external development/CI infrastructure only;
its lane was removed on 2026-09-26, and `tests/silo/pin.toml` remains as input to
the delivered-artifact audit. Final artifacts must pass the clean-job exclusion
audit in #139. Browser
Mock evidence never proves this trust boundary.

## Existing controls

Native pickers, canonicalization, bounded Workspace discovery, read-only SQL
when Query is compiled, evidence limits, revision/object guards, opaque
reference routing, Open Latest, Root removal and Session release are
implemented across Host and Worker. Their automated and Browser Mock checks
cover distinct scopes. The [SDK native record](docs/research/parquet-plugin-sdk-acceptance-20260926.md)
covers receipt-bound local plugin workflows; the
[vault native record](docs/CREDENTIAL_VAULT.md#acceptance-evidence) covers isolated
synthetic credential entry and lifecycle. Neither is distribution or complete
remote-service acceptance. Earlier checks retain their dated limits in the
[security history](docs/research/security-history-20260926.md).

- Native file, folder and output pickers plus an authorized Workspace Root are
  the interfaces that introduce local filesystem authority. Open Latest uses
  the Session's exact retained source binding; Workspace listing and
  activation accept only opaque native references. The WebView cannot submit
  an arbitrary replacement path.
- A path selected by the direct file picker is canonicalized and must identify
  a regular file.
- A selected local Workspace Root must be a canonical regular directory and
  not a symlink. Scans revalidate the Root and requested directory, skip
  symlinks and special entries, and recognize only compiled public format
  candidates (files, table directories or explicit Iceberg metadata JSON)
  within the selected Root. Activation validates the candidate and its grant
  at acceptance; a queued request carries that grant into capture rather than
  rechecking the Root's later discovery generation.
- Workspace enumeration is count-bounded per Window-owned Root: 100 entries by
  default and 500 per page; 10,000 raw entries inspected and 5,000 retained per
  directory; 256 cached directories, 20,000 cached entries, and 1,024 active
  Cursors per Root. Root refresh invalidates old Entry and Cursor references.
- Removing a Workspace Root releases discovery state only. Existing Sessions
  and their revision-bound evidence remain open and independently closable.
- When public Query is selected, the Worker uses DataFusion `SQLOptions` to
  reject DDL, DML and non-query statements. Query-off builds publish no SQL
  or Run Function even when DataFusion remains a private Open dependency.
- Local Worker live reads and Query validate the Session's bound source
  Revision; remote reads use conditional Object Revisions and the frozen
  validated closure. Already retained evidence may remain visible with its
  old Revision label, but it cannot authorize a fresh read or be treated as a
  byte snapshot.
- Closing the final File/Run Tab reference releases its Host Session handle
  immediately and asks the Worker to release its native Session in the
  background. Session IDs are routing identifiers, not authorization secrets.
- Result rows, batch descriptors, metadata pages, inline-preview rows and leaf
  columns, and cell strings have count or length limits before reaching the
  WebView. Worker gRPC control/bulk messages and result transfers have their
  own fixed encoded bounds. Physical Page scans additionally cap Pages per
  Column Chunk and bytes per header; inline preview applies an approximate
  response-accounting
  budget and retains at most 16 warnings. Projected column metadata that cannot
  fit that preview budget produces unavailable evidence rather than an
  unbounded row payload.
- Schema-field preview accepts a Parquet `fieldPath`, not a filesystem path, and
  rejects it above 4,096 characters before matching it against the
  Session-retained schema.
- Offset Index locations may be retained only when their declared aggregate
  size is no more than 16 MiB for one Session. They support Page-row mapping;
  the WebView does not receive arbitrary file offsets to drive native reads.
- Inline current-data Preview is a cancellable, bounded Worker live-read Job,
  not SQL execution. It creates no Run or Plan and cannot replace Latest Run.
  Dictionary and Index Pages, and Data Pages without a trustworthy logical row
  range, return an
  explicit unavailable result rather than exposing encoded values as rows.
- Plan Artifacts and Plan Projections have explicit per-Artifact text, node,
  edge, attribute, metric, label, and warning limits. Any truncation or partial
  coverage is reported in the evidence payload.
- Plan Phase Pair consumes only one Inspection Session's Latest Run evidence.
  It adds no native command, persistence, filesystem access, network access, or
  cross-Run retention.
- The application has no arbitrary WebView shell command or inbound server.
  Its supervised Worker process and explicit S3-compatible discovery/reading
  are deliberate native process and network interfaces.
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
- The registered Paimon table provider implements `insert_into`. For every
  Query-enabled Session, DataFusion `SQLOptions` rejects DDL, DML and non-query
  statements; remote Paimon also rejects mutation at the injected Operator. Local
  Paimon still relies on the statement policy, so relaxing it touches the
  product's read-only guarantee.

These controls reduce accidental capability. They do not make the application
a sandbox for hostile files or hostile SQL.

## Known limitations

- Connection-based S3 remote file and contained Paimon/Iceberg/Delta/Hudi
  adapters, Object Revision guards, native multi-Window one-path ownership and
  delegated credential handoff have deterministic coverage. The recorded pinned
  Silo compatible subset covers remote Open/Query and restart paths; deterministic
  PK/DV/schema-evolution/ORC Query also passes. The vault's local synthetic native
  checks are separate and do not reaccept that remote matrix with the new backend.
  Signed native interaction, broader provider/adversarial coverage,
  signing/notarization and exact delivered-artifact acceptance still block a
  supported remote data-plane claim.
- The ETag-conditioned Object Revision tier is observational rather than
  cryptographic or provider-versioned. A hostile or
  nonconforming compatible service may defeat it by ignoring conditions or
  reusing all observed identity fields.
- Remote containment confines only the capabilities Prisena issues. It does
  not sandbox the server, network, TLS trust store, dependency code, DataFusion,
  or the native process.
- Explicit cleartext HTTP will expose object names, credentials/signatures, and
  data to network observers and modifiers. Continuous UI warnings reduce
  accidental use but do not make cleartext safe.
- Tauri Content Security Policy is currently disabled with `csp: null`.
- The build plan assembles a non-distribution `Prisena.app` with a verified
  set of selected Worker packages and phase-complete receipts. The delivered artifact is not yet
  Developer ID signed, entitled, notarized, Gatekeeper accepted or updated
  through a trusted channel. The arm64 application receipt does not prove an
  x86_64 application artifact.
- Query is an explicitly cancellable Worker Job with bounded queue, result
  rows/cells/encoded payload and source-specific read budgets. Its optional
  whole-Query execution timeout defaults to `null`; a long local scan can
  therefore continue until cancellation or another applicable budget stops
  it. There is no complete Worker RSS, disk-use or universal local scan-byte
  limit. A bounded WebView result does not bound DataFusion execution memory.
- Inline Preview and physical Introspect are cancellable Worker live-read Jobs
  with separate class capacity, source budgets and bounded results. They do
  not create a Query Run, but share neither a single global Query mutex nor a
  general native RSS limit. A physical Page request may still inspect many
  bounded headers under its accepted operation policy.
- The gRPC protocol fixes 64 KiB control messages, 256 KiB bulk messages,
  bounded concurrent buffers, and at most 64 MiB/4,096 chunks per transferred
  object. Query Run results also have a configurable finite encoded-payload
  limit (8 MiB by default). These scoped limits do not form one aggregate
  Host-plus-Workers-plus-WebView memory ceiling. Native delivered-result snapshots
  remain until owner teardown; retained Sessions, Runs, caches and rendered views
  can add memory even after corresponding Workbench references close.
- Twin Canvas can render two bounded Raw Artifacts or Projections at once. It
  does not increase IPC data, but WebView memory and rendering work remain
  dependent on both captured Artifacts.
- Worker policy defaults to one active Query slot and at most one unfinished
  Query per Session; other Sessions can queue within the configured finite
  queue rather than being rejected immediately. Settings may alter the active
  slot count within the admitted catalog range. Queued time and full execution
  time remain distinct from one RPC's timeout.
- The Worker enforces per-Session and per-process retained-byte limits and a
  process Session-count limit. Those are accounted retention, not measured
  RSS; reader/provider allocations, source caches, in-flight Jobs, delivered
  Runs and WebView copies may raise actual memory beyond the reported account.
- Workspace discovery count limits do not create an application-wide memory
  ceiling for retained names, display paths or rendered Explorer state. A
  directory listing
  is point-in-time discovery rather than a watched filesystem snapshot;
  activation must still revalidate the selected candidate.
- Workspace containment and revision checks are path-based and are not bound to
  one descriptor-relative open. A concurrent filesystem mutation between
  canonicalization or metadata checks and `read_dir` / file open—including the
  opens used for Page inventory and inline preview—can create a
  time-of-check/time-of-use race, including a possible Root-boundary escape.
  The application assumes a trusted local user who is not racing those paths.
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
  aggregate development Worker and take its other open Sessions with it. This is accepted, not a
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
  registries. At runtime, explicit S3-compatible Connections perform native
  network requests for discovery and Worker reads; no arbitrary network
  destination is granted through a WebView command.
- The selected application identifier is `app.prisena.desktop`. The vault does
  not require a developer signing identity. Distribution identity and notarization
  remain separate gates; changing the application identifier still requires an
  explicit settings/container migration.

## Safe use

- Run the application as a normal, unprivileged user.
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

The repository uses GitHub Issues for public development work but has no
published private vulnerability-reporting address or security process. Report
suspected vulnerabilities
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
- native acceptance of Query cancellation and the configured Job/transfer
  bounds, plus a decision on default whole-Query timeout and aggregate
  RSS/disk/local-scan limits that current scoped budgets do not provide;
- dependency and supply-chain scanning;
- hostile/corrupt Parquet tests and fuzzing strategy;
- Paimon support: no release may claim it unless the open-time containment
  gate exists; that gate is implemented and covered by adversarial fixtures,
  and the first slice it gates is now implemented end to end, but the symlink
  and denial-of-service limitations recorded above still apply to it;
- exact delivered `.app` inventory, required entitlements, Developer ID
  signing, notarization, Gatekeeper behavior and update integrity;
- if Connection/remote access is present: the complete deterministic protocol,
  credential, Object Revision, range, retry/cache/budget, Paimon closure,
  Session/query, and secret-sentinel matrix from #139;
- vault-native acceptance required by [ADR-0152](docs/decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md#acceptance-boundary):
  owner-Window secure credential/password entry; explicit public-key warnings;
  setup/unlock, protection changes, restart and recovery; multi-Window status;
  and no secrets in WebView commands/events or logs. Verify soft lock preserves
  issued Generations while blocking later acquisition, reset requires re-entry,
  and failed old-copy cleanup cannot report complete stronger protection;
- the vault storage and authority integration gates in
  [the vault contract](docs/CREDENTIAL_VAULT.md#acceptance-evidence), including the
  exact pinned engine/native source, authenticated schema and cleanup policy,
  interrupted publication, private-file ownership and failed-unlock preservation.
  The authority/settings contract integration tests were removed on 2026-09-26;
  restore or replace them before this gate can pass;
- signed native macOS acceptance of the integrated release candidate: native
  vault sheets and lifecycle, multiple Windows, Connection revocation, remote
  unavailability, and WKWebView secret/network absence. Local synthetic vault
  acceptance does not substitute for this remote/distribution matrix;
- re-establish and run a real S3-compatible integration lane (the digest-pinned
  Silo lane was removed on 2026-09-26) for the release candidate's assigned
  compatible subset, with hermetic cleanup and no silent skip/fallback;
- a separate clean macOS build and exact `.app`/archive inventory, signature,
  sentinel, dependency, resource, sidecar, and delivered-hash audit proving no
  Silo/client/image, test harness/binary, credential, fixture, data, or log is
  shipped;
- a private vulnerability-reporting channel;
- privacy and telemetry policy, even if the policy remains “no telemetry.”
