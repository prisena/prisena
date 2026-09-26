# Historical S3 Remote Reading snapshot — 2026-09-26

This archive preserves the complete pre-consolidation contents of
[`docs/S3_REMOTE_READING.md`](../S3_REMOTE_READING.md). Superseded credential backends,
ownership, schema descriptions and dated acceptance claims remain historical.
Use the current contract for present behavior. Relative links are rebased
one directory up; original headings and prose below are unchanged.
Original file SHA-256:
`8a2c12549b99ebeefe326211582d004f4a8c9bebf7bedeb96f0c025db53bcfb9` (68583 bytes).

---

# Connection-based S3-compatible remote reading

> **Credential update:** [ADR-0152](../decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
> replaces Keychain/environment/profile resolution with native-entry SQLCipher
> vault credentials. Existing non-secret connections survive, credentials require
> re-entry. Historical Keychain signing failures below are not current vault
> requirements. See [current behavior and acceptance](../CREDENTIAL_VAULT.md).


> **Product boundary:** Current support is local Parquet. Other formats are
> under development and disabled by default under
> [ADR-0149](../decisions/0149-focus-the-default-product-on-parquet.md). The remote
> interfaces and historical format matrices below are development work and do
> not establish release-supported remote access.

- **Status:** Implemented development paths for guarded remote Parquet, ORC,
  Avro, CSV, Paimon, Iceberg, Delta, and Hudi, including core composition and
  deterministic authority/lifecycle matrices. On 2026-08-30 the exact pinned
  arm64 Silo lane passed signed discovery; Parquet, Paimon, Iceberg, Delta, and
  Hudi Open/Query/Open Latest; endpoint stop; and post-restart recovery, with
  no labelled container or volume left behind. On 2026-09-08 the expanded
  six-fixture Paimon local-Query matrix also passed before and after restart,
  with ownership-labelled cleanup verified. Broader provider/adversarial,
  native, signing, and final delivered-artifact acceptance remain open.
- **Date:** 2026-09-08
- **Scope:** named Connections, application-wide Mounted Root Specifications,
  zero-or-one local or remote path per native Window, direct native read-only
  S3 access, parity with every currently implemented file/table Session
  behavior, deterministic and Silo integration gates, and final-package
  exclusion.
- **Non-claim:** the implementation is not a release-supported remote
  capability, production-ready, or fully S3 compatible until every remaining
  acceptance gate passes.

This is the execution handoff for issue
[#140](https://github.com/prisena/prisena/issues/140). It assembles the
resolved map without reopening its product decisions. The linked Resolutions
remain normative for exact lifecycle, protocol, budgets, and adversarial cases;
this document fixes repository ownership, interface spelling, migration order,
and acceptance/rollback boundaries.

## Normative decision index

| Decision | Normative result |
| --- | --- |
| [#117](https://github.com/prisena/prisena/issues/117) and [ADR-0050](../decisions/0050-publish-structure-snapshots-at-one-validated-boundary.md), [ADR-0051](../decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md), [ADR-0052](../decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md) | Complete Open-time Structure Snapshot, zero-source-I/O structure navigation, Live Source Reads, atomic Session publication, and structural admission. Remote access consumes this contract; it does not redefine it. |
| [#128 Resolution](https://github.com/prisena/prisena/issues/128#issuecomment-5289319864) | Use the locked `object_store` S3 transport rather than adding an AWS SDK or custom S3 implementation. |
| [#129 Resolution](https://github.com/prisena/prisena/issues/129#issuecomment-5289676790) | Preserve range-native Parquet paths and install one revision guard across inspection and DataFusion. |
| [#130 Resolution](https://github.com/prisena/prisena/issues/130#issuecomment-5289191008) | Do not use unmodified Paimon S3 FileIO; inject a contained, revision-enforcing, read-only boundary. |
| [#131 Resolution](https://github.com/prisena/prisena/issues/131#issuecomment-5290436996) | Persist up to 256 current Connections plus Mounts and tombstones in a native settings document; keep secrets in Keychain and runtime state process-local. |
| [#132 Resolution](https://github.com/prisena/prisena/issues/132#issuecomment-5290848058) | Four explicit, non-fallback Credential Sources; native AppKit handoff; fresh non-refreshing Generations per lease; capability-owned authorization and revocation. It refines Connection Check to local construction only. |
| [#133 Resolution](https://github.com/prisena/prisena/issues/133#issuecomment-5296129686) | Connections is an Activity Bar peer; each native Window has zero or one path; configuration is inline; only static credential entry uses a native Sheet. This supersedes #127's earlier Explorer-only placement. |
| [#134 Resolution](https://github.com/prisena/prisena/issues/134#issuecomment-5296329565) | One concrete `prisena-core::remote_access` module and two format-native read seams; no universal storage/plugin interface or raw S3 client exposure. |
| [#135 Resolution](https://github.com/prisena/prisena/issues/135#issuecomment-5296644641) | Exact Object Revision uses non-null Version ID or an explicitly weaker ETag-conditioned observation and fails closed. |
| [#136 Resolution](https://github.com/prisena/prisena/issues/136#issuecomment-5296813489) | Remote Paimon uses a canonical prefix grammar and complete Validated Object Closure before query admission. |
| [#137 Resolution](https://github.com/prisena/prisena/issues/137#issuecomment-5297220579) | One frozen Remote Read Budget Policy, retry layer, request ledger, range cache, and aggregate admission policy. |
| [#138 Resolution](https://github.com/prisena/prisena/issues/138#issuecomment-5297377437) | Reuse the implemented Session/route/query interface, preserve every defined remote difference, and create private guarded DataFusion registrations. |
| [#139 Resolution](https://github.com/prisena/prisena/issues/139#issuecomment-5297944018) | Deterministic protocol tests are authoritative; one digest-pinned Silo service covers its compatible subset; native and final-package gates remain distinct. |

If wording conflicts, the later decision that explicitly refines the earlier
one wins. In particular, #132 refines Connection Check, #133 changes the
presentation/window model, #135 rejects a size/Last-Modified-only revision
tier, and #138 explicitly replaces #135's early Open-Latest/current-Connection
wording with the source Session's same still-live Connection Revision.

## Product boundary

The accepted first-slice design covers AWS Regional endpoints and explicit
custom S3-compatible endpoints. The current implementation supports direct
read-only Workspace discovery and standalone Parquet, ORC, Avro OCF, and
`csv-standard-v1` Targets with format-native retained structure, bounded
Preview/Introspect where applicable, Open Latest Revision, and the fixed
read-only DataFusion table `data`. Remote Paimon table inspection retains the
validated object closure plus Parquet/ORC/Avro child arenas and uses the same
Session seam for nested Preview, Query, and independent-target Open. The
deterministic injected-Operator matrix covers append-only, PK merge, deletion
vectors, schema evolution, and format children. The 2026-09-08 guarded HTTP and
Silo matrices additionally verify exact logical values, non-key filtering after
merge/deletion, aggregates and bounded retained results over six fixtures.
Broader provider/native behavior remains a cutover gate. Deterministic contained Hudi
recognizes `.hoodie/hoodie.properties` through opaque Workspace identities,
freezes positive Revisions and required negative absences, binds one completed
Instant, captures active Parquet bases once, and rebuilds exact COW/admitted-MOR
providers only after fresh-generation reacquisition. Its official-fixture
matrix covers update/delete/rollback/log-only/compacted semantics plus
late/missing/change/revocation/cancellation/endpoint-stop cases. The real Hudi
v6 COW Silo lane passes; native acceptance has not passed.

`prisena-iceberg` owns a narrow remote leaf seam, and core now composes it only
from a committed Mounted Root's exact `AccessLease`. One explicit metadata JSON
entry becomes an opaque staged Open; the format decoder discovers the exact
Manifest/data/delete closure once, native authority freezes positive Revisions
and required negative absences, and prepublication sealing revalidates without
reparsing. The deterministic core matrix covers opaque Workspace activation,
v1/v2, equality and position deletes, Parquet Preview/independent Target,
ORC/Avro physical children with Query gating, fresh-generation Query and Open
Latest, wrong binding, cancellation/drain, revocation, endpoint stop, and
change/missing/negative-late failures. The real all-Parquet Iceberg v2 Silo
lane passes; native WKWebView, signing/notarization, and shipping-artifact
gates remain open.

`prisena-delta` likewise owns a narrow caller-supplied ObjectStore seam. Core
recognizes only an opaque ordinary table directory with bounded `_delta_log`
evidence, runs a distinct backward-compatible `deltaOpen` budget, and adapts
one exact Mounted Root/AccessLease into the leaf's credential-free virtual
table root. Open freezes log/checkpoint/nested-sidecar/data/CDF/DV positive
Revisions plus required next-log and reader-probe absences without reading
complete Data/CDF payloads. The immutable Session retains the exact Bound
Version and Parquet children; Query and Open Latest reacquire a fresh
Generation for the same Connection Revision/Mount binding and rebuild the
exact `DeltaScanNext` provider with pre/per-read/post revision checks.

The deterministic injected-HTTP matrix covers current and historical Versions,
real DV and name-mapping queries, checkpoint/nested-sidecar/CDF admission,
opaque Workspace focus-versus-new-Revision behavior, Preview and independent
Target, wrong binding, mutation denial, changed/missing data or DV, late next
log, endpoint stop, revocation, and cancellation/drain. The real Delta V1 plus
DV Silo lane passes; native WKWebView, signing/notarization, and
shipping-artifact gates remain open.

It adds no write, catalog, generic cloud SDK, arbitrary object URL, full-object
staging fallback, persistent data cache, saved Session, cross-device settings
sync, default credential chain, invalid-certificate bypass, telemetry, or
claim of complete S3 compatibility. Silo is test infrastructure only.

## Final ownership and dependency direction

```text
native macOS Window / WebView
        |
        v
src-tauri safe command facade + AppKit/Keychain adapter
        |
        v
prisena-core
  application_settings ---- connection_registry / ConnectionAuthority
             |                         |
             |                         v
             |                    remote_access
             |                         |
             v                         v
       WindowDirectory -------- WindowWorkbench / Session composition
                                      |              |
                                      v              v
                       prisena-parquet/orc/avro/csv     table-format leaves
                                      \              /
                                       v            v
                                       prisena-query
```

| Module | Owned interface | Responsibility and exclusions |
| --- | --- | --- |
| `prisena-core::application_settings` | concrete `NativeSettings::{open, snapshot, apply}` | Own schema V1, migration, strict validation, optimistic concurrency, atomic mirror commit, startup recovery state, import/export/reset transitions, and OS lifetime lock. It stores no secret or runtime identity. Do not add a generic Settings Store trait while there is one concrete implementation. |
| `prisena-core::connection_registry` | `ConnectionAuthority::{snapshot, apply, check_current, acquire, revoke_previous}` plus typed non-secret intents | Own stable Connection/Mount identity, current Revisions, Credential Binding lifecycle, settings/Keychain transition ordering, Access Lease acquisition, cleanup/deletion tombstones, revocation gates, stale completion admission, restored Mount descriptors, and aggregate remote admission. It never exposes a credential or reusable S3 client. |
| `prisena-core::remote_access` | concrete `S3ConnectionClient`, `S3ObjectScope`, and `BoundS3Object` capabilities from #134 | Own `object_store` AWS transport, explicit provider adapter, SigV4, endpoint/addressing/system-TLS/HTTP/redirect policy, List/HEAD/observation, Object Revision guards, bounded ranges, retries, cache, scheduling, and `RemoteReadSummary`. It is S3-specific and shell-invisible. |
| `prisena-core::window_directory` | `WindowCoordinator` and caller-derived `WindowId` | Own native Window-to-Workbench routing, one Root key owner, focus-or-open/new-window disposition, and close. IPC derives the Window from the invoking `WebviewWindow.label()`; the renderer cannot select another Window by supplying an ID. |
| `prisena-core::WindowWorkbench` | the existing `Workbench` Session interface, scoped to one Window | Own zero/one runtime Root, Root generation/opaque discovery references, Sessions, Open Attempts, and final close for that Window. It composes local or remote adapters without widening format evidence. The process query gate and application registry remain shared. |
| `prisena-parquet` | immutable asynchronous Parquet random-read subject | Own footer/arena capture, Page inventory, Preview, Page Detail, Stored payload, and guarded `ParquetFileReaderFactory`. Real adapters are the authorized local file and core-owned `BoundS3Object`; it knows no Connection, endpoint, credential, or S3 key. |
| `prisena-paimon` | relative read-only table storage plus format-native staged/finalized capture | Own selected Snapshot/Schema, canonical-name/partition reconstruction, complete Validated Object Closure, terminal outcomes, File References, and query admission. Real adapters are local storage and the core-owned contained scope. It receives no raw client/bucket/endpoint/credential and exposes no output/delete/rename/commit capability. |
| `prisena-iceberg` | explicit metadata object/bytes, opaque remote selection, and caller-owned revision-aware read seam | Owns the Iceberg Bound Snapshot, exact positive/negative closure validation, immutable account, frozen static provider, provider-inventory cross-check, and pre/post-Query source audit. Core must supply the guarded store and operation lifecycle; the leaf receives no Access Lease, credential, bucket, catalog, list, or mutation authority. |
| `prisena-delta` | explicit virtual table URL/root plus caller-owned revision-aware ObjectStore | Owns current selection, exact Bound Version replay, bounded log/checkpoint/sidecar/DV evidence, data/CDF ObjectMeta inventory, native `DeltaScanNext`, and pre/post-Query audit. Core alone owns AccessLease, S3 transport, listing, credentials, and closure lifecycle. |
| `prisena-hudi` | caller-owned revision-aware ObjectStore plus exact completed-Instant arena | Owns Hudi Timeline/File-Slice/log evidence and exact provider construction. Core adapts only a lease-bound frozen closure into this seam; the module receives no credential, bucket, endpoint, raw object key, catalog, or mutation authority. |
| `prisena-query` | execute an already-registered DataFrame/SessionContext | Remains storage-agnostic and owns planning, full drain, immutable Run evidence, Results/Arrow bounds, and Plan Artifacts. It gains no S3, Connection, credential, retry, or cache dependency. |
| `src-tauri` | safe commands, native Window composition, native file/folder picker, AppKit Sheet, concrete Security.framework adapter | Resolves the application-config path and owner Window context, injects the concrete native dependency bundle, and forwards safe DTOs/intents. `ConnectionAuthority` owns when those dependencies run and how settings/Keychain effects compensate. The shell owns no transition ordering, provider fallback, object identity, containment, inspection, or query rule. |
| frontend | normalized safe registry/window/session projections and typed actions | Owns Activity selection, inline routes/drafts/notices, loading/error state, focus, and rendering. It receives no secret, provider, signed request, object key continuation, native handle, or byte range. |

`prisena-model` remains limited to shared evidence/value types and pure helpers.
Connection persistence and network clients do not move there. No new generic
storage crate is created.

## Durable settings schema V1

The shell supplies the Tauri application-config directory. ADR-0005 freezes
the bundle identifier as `app.prisena.desktop` and the Keychain generic-password
service as `app.prisena.connection-credential.v1`. Local implementation may use
the namespace, but distribution and real persistent Keychain items remain
blocked until control of `prisena.app` is registered and verified. Changing
either identifier later requires an explicit settings, Keychain, signing, and
application-container migration.

The native document uses one strict JSON envelope. Its discriminator
representation is part of V1, not an implementation detail.
Object unions use the adjacent `kind` field; scalar unions use the exact strings
shown below. Every object rejects unknown fields. This representative document
also fixes the JSON spelling of every field and variant:

```json
{
  "format": "prisena.application-settings",
  "schemaVersion": 1,
  "documentRevision": 30,
  "connections": [
    {
      "connectionId": "connection.analytics",
      "displayName": "Analytics",
      "presentationOrder": 0,
      "connectionRevision": "revision.analytics.1",
      "endpoint": {
        "kind": "custom",
        "baseUrl": "http://127.0.0.1:8333",
        "signingRegion": "us-east-1",
        "defaultBucketRegion": "us-east-1"
      },
      "addressing": "pathStyle",
      "transport": "httpCleartext",
      "credentialBinding": {
        "bindingId": "binding.analytics.1",
        "source": {
          "kind": "sharedStaticProfile",
          "profileName": "analytics"
        }
      }
    }
  ],
  "mountedRoots": [
    {
      "mountId": "mount.analytics.warehouse",
      "connectionId": "connection.analytics",
      "displayName": "Warehouse",
      "bucket": "warehouse",
      "prefix": "paimon/orders",
      "regionBinding": { "kind": "connectionDefault" }
    }
  ],
  "connectionDeletionTombstones": [],
  "credentialCleanupTombstones": []
}
```

The other exact union forms are
`{"kind":"awsRegional","region":"us-east-1"}`,
`{"kind":"keychainStatic"}`, `{"kind":"environmentOnly"}`,
`{"kind":"anonymous"}`, and
`{"kind":"fixed","region":"us-west-2"}`. `addressing` is exactly
`pathStyle` or `virtualHostedStyle`; `transport` is exactly
`httpsSystemTrust` or `httpCleartext`.

V1 applies these field rules before it publishes a snapshot:

- `presentationOrder` is an unsigned 32-bit sort key. Equal values are valid
  and sort by `ConnectionId`, so deleting or moving one record does not require
  dense renumbering.
- Connection and Mount display names are 1–256 UTF-8 bytes, contain no
  NUL/C0/DEL control, and are already trimmed. Profile names are similarly
  bounded to 1–128 bytes. Neither kind is Unicode-normalized or case-folded.
- Regions are 1–128 ASCII bytes from `[A-Za-z0-9._-]`.
- A custom `baseUrl` is at most 2,048 bytes and is an absolute HTTP(S) origin:
  it is already trimmed, has a host and optional port, no
  userinfo/query/fragment, and only the root path. Its scheme must agree with
  the selected Transport Security Policy.
- A path-style bucket is 1–255 ASCII bytes from `[A-Za-z0-9._-]`. A
  virtual-hosted bucket additionally uses the DNS-compatible 3–63-byte
  lowercase form, with alphanumeric label boundaries, no adjacent dots, and no
  IPv4-address spelling. This is a safe supported subset for S3-compatible
  services, not a claim to accept every provider-specific bucket spelling.
- A Mount prefix is canonical persisted input under #136: empty is valid;
  otherwise it is at most 1,024 UTF-8 bytes, has no leading or trailing `/`,
  empty/`.`/`..` segment, backslash, NUL/C0/DEL control, `://`, `%`, `?`, or
  `#`. The user-intent layer may remove one trailing slash before commit; the
  V1 reader never silently rewrites persisted text.

Connection IDs, Connection Revision IDs, current Credential Binding IDs, and
Mount IDs are unique within their typed collections. A Mounted Root must refer
to a current Connection. A deletion tombstone must not name a current
Connection. A cleanup tombstone may name either a current Connection or its
deletion tombstone, but its Binding ID cannot be current on any Connection.

A Connection Deletion Tombstone contains only the deleted `ConnectionId`. A
Credential Cleanup Tombstone is V1's Keychain-static cleanup obligation and
contains the owning `ConnectionId` plus the exact `keychainBindingId`; it
contains no Source configuration, Connection Revision, secret, retry state, or
native status. Its Connection reference must resolve either to a current
Connection or to that Connection's Deletion Tombstone. A cleanup Binding may
not be current on any Connection, and duplicate deletion IDs or cleanup Binding
IDs are invalid. Once the final cleanup tombstone for a deleted Connection is
gone, a separate durable reconciliation removes its deletion tombstone.
Every durable registry identity serialized by V1 is an opaque, non-user-
editable 1–128 byte ASCII string restricted to `[A-Za-z0-9._:-]`. The grammar
does not promise UUID/ULID semantics or permit a path, endpoint, display name,
or secret to become an identity.

`resolveAws` is a Window-local Mount task, not a durable region state: Apply
must first resolve it to `fixed`. The implemented task accepts only an exact
current AWS Regional Connection Revision and a validated bucket, issues one
bounded signed HeadBucket logical request through the existing discovery
transport, never follows redirects, and accepts only one valid
`x-amz-bucket-region` value. AWS may disclose that header on a denied
response, so the result proves only region evidence, never bucket access. The
inline Mount form rejects stale/late task results and persists only the
resolved `fixed` binding. Discovery without a per-bucket region on a
compatible endpoint uses `connectionDefault`. Endpoint input is normalized and
rejects userinfo, query, fragment, invalid scheme, and ambiguous authority.
Prefix and bucket validation follows #136 and the selected addressing mode.

The envelope limits and exact two-file commit/recovery protocol are #131's:
256 Connections, 32 Mounts per Connection, 1,024 total Mounts, 256 combined
tombstones, and 8 MiB serialized bytes. Files are
`application-settings.json`, `application-settings.backup.json`, and
`application-settings.lock`, with owner-only permissions and same-directory
temporary files. Primary and backup are committed mirrors, not history.

The document never contains an access-key identifier, secret, token, provider
output, environment value, profile contents/path, Keychain search attributes,
Root/Entry/Cursor/Session/File Reference/Revision/Run/Tab/Route/evidence/cache,
Bucket Discovery state, service token, check result, or request summary.

There is no pre-V1 settings migration. Two absent files mean first run. A
supported V1 document migrates only through explicit future schema migrations;
unsupported, damaged, recovery-required, second-process-lock, and
commit-indeterminate states fail closed exactly as #131 defines and perform no
automatic remote request or destructive Keychain cleanup.

## Native capability interfaces

Exact Rust syntax may use boxed futures for Rust 1.91, but these behavioral
interfaces are fixed:

```text
NativeSettings
  open(appConfigDirectory) -> StartupState
  snapshot() -> SettingsSnapshot
  apply(expectedDocumentRevision, SettingsMutation) -> MutationReceipt

ConnectionAuthority
  snapshot() -> safe registry projection
  apply(ConnectionChangeIntent, ownerNativeSheetContext) -> MutationReceipt
  check_current(ConnectionId, ConnectionRevision) -> local-only CheckOutcome
  acquire(ConnectionRevision, RegistryDerivedTarget) -> AccessLease
  revoke_previous(ConnectionId) -> RevocationOutcome

S3ConnectionClient
  discover_buckets(BucketDiscoveryRequest) -> BucketPage
  mount(bucket, regionBinding, prefix) -> S3ObjectScope

S3ObjectScope
  list_page(relativePrefix, privateContinuation, limit) -> ObjectPage
  observe(relativeKey) -> ObjectObservation
  bind(ObjectObservation) -> BoundS3Object

BoundS3Object
  descriptor() -> immutable locator/length/ObjectRevision
  read_range(purpose, range) -> bounded bytes
  read_ranges(purpose, ranges) -> all-or-nothing bounded bytes
  read_small(metadataPurpose) -> budgeted complete metadata bytes

WindowCoordinator
  new_window() -> WindowId
  open_root(RootIntent, focusOrOpen | newWindow) -> OpenRootOutcome
  close_path() -> ClosePathOutcome
  close_window() -> CloseWindowOutcome
```

`AccessLease`, `S3ObjectScope`, and `BoundS3Object` are opaque,
non-serializable native capabilities. Revision, expiry, and revocation checks
happen before cache lookup, dispatch, and result/evidence admission. A Session
retains the lease and bound handles from Open and never consults the mutable
Mount or current Connection again.

`NativeSettings::apply` is an internal persistence primitive, not a shell
workflow. `ConnectionAuthority::apply` is the deep mutation entry point: for a
static intent it owns Sheet presentation, Binding allocation, Keychain staging,
settings OCC/commit/publication, compensation, tombstones, and deferred
cleanup. `src-tauri` injects the one concrete macOS dependency bundle; no
generic production Settings Store or Credential Vault trait is introduced.
Pure transition/effect planning, private failpoints, and explicit test
constructors provide test seams without exposing those stages to callers.

## Tauri commands and safe payloads

Existing Session/format commands keep their Session-ID and optional
walk-minted File-Reference shape. Their return/error envelopes gain the safe
remote projections selected by #138; no parallel remote command family is
created.

The new or changed command surface is:

| Command | Safe request and result |
| --- | --- |
| `get_connection_registry` | No input. Returns settings availability, `documentRevision`, current Connections, Mounts, tombstone counts, and sanitized availability. |
| `apply_connection_mutation` | `expectedDocumentRevision` plus a discriminated non-secret durable mutation: create, edit access, rename, delete, or create/edit/forget Mount. Static create/edit selects only `credentialSource: { kind: "keychainStatic" }`; the command derives the owner Window, supplies its native presenter to `ConnectionAuthority::apply_with_native_static_handoff`, and returns only the safe outcome. The authority, not the command facade, owns the Sheet/Keychain/settings sequence; no secret appears in request/result. |
| `revoke_previous_connection_revisions` | Current Connection ID/Revision and request ID. Advances only process-local prior-Revision revocation gates, writes no settings history, and returns bounded affected Session/operation counts. |
| `check_connection` | Exact Connection ID/Revision and request ID. Returns configuration/source/signer/transport construction only, with `proof: localConstructionOnly`; no network request. |
| `discover_buckets` | Exact Connection ID/Revision, Window task/request ID, optional prefix/region filter, page size, and opaque Prisena cursor. Returns bounded safe candidates, next opaque cursor, counts, and capability state. |
| `resolve_aws_bucket_region` | Exact AWS Regional Connection ID/Revision, Window task/request ID, and bucket. Returns only the validated region, HeadBucket-region-header proof, and bounded summary; no endpoint, credential, redirect target, or durable `resolveAws` state crosses IPC. |
| `check_mounted_root` | Mount ID plus exact current Connection Revision, Window task/request ID, and when bound the Root generation. Performs only the selected bucket-scoped operation and reports what it proves. |
| `open_mounted_root` | Mount ID plus `focusOrOpen` or `newWindow`. Bucket, prefix, endpoint, and credential cannot be supplied here; native code resolves the committed Mount and derives the caller Window. |
| `new_workbench_window` | No user-selected Window ID. Creates one blank native Window with fresh Window-owned state. |
| `close_workspace_path` | No Root ID supplied by another Window. Releases only the caller Window's Root/discovery state and preserves Tabs/Sessions/evidence. |
| `close_workbench_window` | Closes only the caller Window after inline/native-owned dirty-task handling, then releases its Root/Tabs/Sessions. Connections and Mounts remain. |
| `export_connection_settings` / `import_connection_settings` | Native picker-owned file exchange of #131's credential-free portable desired configuration. Import uses expected document revision, mints every local identity, and requires later credential rebind. |
| `recover_connection_registry` / `reset_application_settings` | Explicit recovery/reset intents; no arbitrary path, silent reset, or automatic remote I/O. |

`pick_local_workspace_root`, local Root listing/activation, and every Session
command become caller-Window-scoped internally. During migration, the old
single-window command names may remain as shallow aliases, but they must call
the same Window coordinator and are removed before acceptance. No payload may
contain a trusted `windowId`, endpoint override, object URL, raw key, provider,
credential, Version ID/ETag, signed header/query, byte offset, or range.

All remote-capable Session operations use #138's bounded typed error envelope:
`code`, `operation`, opaque `scope`, `availabilityEffect`, `nextAction`, optional
sanitized `RemoteReadSummary`, and `safeMessage`. Raw error chains stay native.

## Window and frontend state migration

Production does not render several native Windows inside one WebView. Native
`AppRuntime` holds the application registry, Window directory, and shared query
gate; each WebView receives only its own Window projection plus the shared safe
Connection/Mount projection.

```text
AppRuntime {
  NativeSettings
  ConnectionAuthority
  RemoteReadAdmission
  WindowDirectory<WindowId, WindowWorkbench>
  processQueryGate
}

WindowPresentationState {
  activeActivity: explorer | connections
  workspaceRoot: null | WindowRootBinding
  panes / tabs / activeTab / sessions
  explorerUi
  connectionsUi: { route, selectedConnection, draft, task, focusMemory }
}
```

The browser-only prototype may simulate several Windows in one DOM to test the
state model; it must mark them as mock evidence. Production uses native
WebviewWindows, prefixes DOM IDs within each renderer as usual, and derives
authority from the invoking native Window.

State transitions are fixed:

1. Selecting Connections changes only the current Window's Primary Sidebar
   Activity. It never creates an Editor Tab or changes the active Target Tab.
   Connections is not a seventh movable Tool View: while selected, the shell
   uses it as the effective Primary Sidebar projection and temporarily
   suppresses that region's Tool projections without mutating requested Tool
   visibility, placement, active View, size, or Panel Alignment. Returning to
   Explorer restores the prior Tool Dock projection.
2. A Window owns zero or one local-directory or mounted-remote Root. Its
   Explorer never lists several paths.
3. Opening an unowned Root binds a truly blank Window (no Root, Tabs, Sessions,
   or dirty task); otherwise it opens a new Window. Opening an already-owned
   Root focuses its owner. Duplicate ownership is not created in V1.
4. Closing a path releases discovery but preserves that Window's Tabs,
   Sessions, and evidence. Such a Window is not blank for automatic reuse.
5. Forgetting a Mount removes the application-wide specification, unbinds any
   matching runtime Root, and preserves Tabs/evidence. It never deletes the
   Connection.
6. Closing a Window releases only that Window's Root, Tabs, Sessions, drafts,
   and tasks. It does not delete a Connection or Mount.
7. A Mount edit retains `MountId` but replaces its owner Window's Root ID,
   generation, entries, cursors, and discovery state with a fresh unchecked
   binding. A Connection access edit does this for every Mount using it while
   old Sessions retain their old Revision lease.
8. Connection deletion durably removes its Mounts, revokes every Revision,
   unbinds matching Roots in all Windows, cancels/rejects matching Window tasks,
   and leaves Tabs/retained evidence visible. Late native Sheet/discovery/read
   completions cannot recreate the deleted ID.
9. Exact Target focus-or-open deduplicates only inside the owning Window.
   Window switching never steals a Tab from another Window.

Connection forms, checks, delete confirmation, discovery, manual Mount, and
errors are inline sidebar/detail routes or compact notices. No WebView
`dialog`, scrim, covering page, or modal focus trap is introduced. The sole
exception is the owner-Window-modal AppKit secure credential Sheet. A native
handoff completion carries owner Window, task ID, expected settings revision,
Connection subject, and draft identity; cancellation/deletion/close/replacement
rejects it.

## Session, format, and query composition

Remote Open enters the same `Workbench` boundary as local Open:

1. resolve an opaque Root/Entry or Session-derived Latest/separate-target
   intent through the caller Window;
2. acquire one Access Lease for the exact Connection Revision;
3. observe/bind the required object identities and assemble the Target Revision;
4. capture and finally validate the complete #117 Structure Snapshot through
   the local or remote format adapter;
5. atomically publish the Session, retained arenas, Retained Account, bound
   handles, Live Read Availability, and Open `RemoteReadSummary`; or publish
   nothing.

After publication, all structure routes page retained native arenas and perform
zero remote requests. Preview, Page Detail, query, and separate-target Open are
Live Source Reads using the bound Session capability. Exact remote route,
Open-Latest, separate-target, typed failure, and DataFusion behavior is #138;
Object Revision behavior is #135; Paimon closure is #136; work budgets are
#137. Implementations must reference those tests rather than duplicate a
weaker rule here.

Open Latest Revision creates a new Session using the source Session's same
still-live Connection Revision, with a fresh lease/Generation, and observes
the latest target through that Revision. It never silently adopts current
Connection settings. Reopen from current Root is the explicit route to current
Connection configuration. A separate Paimon data-file Target uses the exact
walk-minted member Object Revision and publishes an independent Session.

Every Run creates a fresh DataFusion `SessionContext`. Remote Parquet registers
only a private guarded store/reader that resolves the Session's one bound
subject. Remote Paimon registers only the already-pinned provider over the
complete Validated Object Closure and injected read-only FileIO. Unknown/latest/
external locations and every write operation fail closed. `prisena-query`
receives only the ready context/DataFrame.

## Manifest and lockfile plan

All dependency changes are direct, reviewable, and inherited through the root
lockfile:

- add workspace `object_store = "0.13.2"` and enable only its maintained `aws`
  feature in `prisena-core`; never call `from_env()` and never register raw
  `AmazonS3` with DataFusion;
- use the exact source-specific `reqsign-aws-core 3.1.0` provider components
  only if required for the named Shared Static Profile/environment readers,
  behind a Prisena-owned `object_store::CredentialProvider`; do not add the
  Reqsign signer/default chain/HTTP client or `aws-sdk-s3`; the wrapper supplies
  the exact profile name and standard shared-file locations itself and ignores
  `AWS_PROFILE`, `AWS_SHARED_CREDENTIALS_FILE`, and `AWS_CONFIG_FILE`;
- add `quick-xml` directly in the same `0.39` cohort selected by
  `object_store 0.13.2`'s AWS feature for bounded streaming ListBuckets XML
  rather than writing a parser; if another existing dependency retains the
  locked `0.41` cohort, review both entries explicitly rather than silently
  parsing with an unrelated copy;
- add direct audited macOS dependencies for the actually called AppKit,
  Foundation, Security.framework, and zeroization APIs; the current resolved
  cohorts are `objc2 0.6.4`, `objc2-app-kit`/`objc2-foundation 0.3.2`,
  `security-framework 3.7.0` with its `OSX_10_15` API feature, and
  `zeroize 1.9.0`;
- keep `object_store`/provider/XML dependencies in `prisena-core`, native
  Sheet/Security dependencies in `src-tauri`, and format traits in their owning
  format crates;
- pin `paimon` and `paimon-datafusion` together to community revision
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` until its public caller-owned
  Operator and catalog-free resolved-Table interfaces ship in a release. Do
  not vendor the source, enable `storage-s3`, or accept a moving branch/tag;
  and
- keep Silo controller/client/image, test-only generators, and fixture
  dependencies outside normal/build application dependency edges.

The lockfile review must account for the entire Reqsign cohort change and prove
that no second AWS signer/client, OpenDAL S3 service, credential-process/SSO/
IMDS path, or unexpected runtime executable was introduced.

## Implementation and cutover order

Use vertical red-green slices. A later phase cannot relax an earlier failure
or shipping gate.

1. **Freeze prerequisites.** Keep ADR-0005's `app.prisena.desktop` application
   identifier and `app.prisena.connection-credential.v1` Keychain service,
   preserve the ownership/distribution gate, and add the security contract and
   test fixture sentinels. No credential or network runtime behavior changes.
2. **Settings and authority without network.** Implement schema V1, lock,
   atomic mirrors/recovery, pure mutations, concrete Keychain adapter, AppKit
   Sheet, four explicit Sources, Generations/leases/revocation, and secret-
   absence tests. Do not expose remote UI yet.
3. **Window ownership with local adapter only.** Split application registry
   from per-native-Window Workbench state, migrate local picker/Root/Tab/Session
   routing to caller Window identity, add Connections Activity shell, and pass
   all existing local gates plus multi-Window Browser/native tests.
4. **Guarded transport tracer.** Add `remote_access`, deterministic HTTP
   fixtures, one static custom-HTTP Connection, one manual Mount, one guarded
   remote Parquet Open, and retained Overview. No discovery, cache, Paimon, or
   query shortcut is added ahead of this slice.
5. **Complete remote Parquet.** Add all retained structure capture, range/cache/
   retry/ledger behavior, every Preview/Page Detail/Stored-payload route, exact
   Open Latest/fresh/close semantics, and a guarded read-only query.
6. **Discovery and recovery surfaces.** Add ListBuckets/legacy snapshot,
   Root Check, AWS region resolution, manual fallback in every state, settings
   import/export/recovery/reset, and continuous HTTP/status projections.
7. **Remote Paimon.** Land/pin the narrow FileIO injection, canonical closure,
   retained Paimon structure, nested/separate Parquet, append/PK/DV/schema-
   evolution/ORC query behavior, and independent write rejection. Withhold this
   capability if any access bypass exists. The append-only/Parquet-backed
   vertical slice and deterministic format matrix are implemented; broader
   provider/native coverage remains required.
8. **Full failure and concurrency matrix.** Complete #135–#138 adversaries,
   stale/cancel/delete/revoke/expiry gates, aggregate admission, progress,
   multi-Window focus/accessibility, and safe evidence/error projections.
9. **External/native/release gates.** Run the exact pinned Silo job, optional
   provider smoke, signed macOS Keychain/Sheet/WKWebView acceptance, then the
   clean-job final artifact audit. Only after all required lanes pass may docs
   describe the tested remote capability as implemented.

Phases 1 through 3 are implemented and composed in the native shell: settings
startup, strict V1 validation, mirrored commit/recovery, typed mutations,
Connection authority, four explicit Credential Sources, native AppKit/Keychain
handoff and cleanup, safe Tauri commands, and caller-derived per-Window
Workbench ownership have contract tests. Connections is a peer Activity with
inline configuration, and committed Mounts can bind a remote Root to one
caller-derived native Window.

Phase 4 is implemented as a native-only guarded transport boundary. The concrete
`remote_access` module contains the locked `object_store 0.13.2` AWS data plane,
explicit credential provider, endpoint/addressing/HTTP policy, redirects-off
and ambient-proxy-off connector, revision observation, contained Object scope,
per-range Version-ID or `If-Match` enforcement, exact response-identity checks,
retry ownership, revocation checks, aggregate operation ledgers, concurrency,
and transfer-buffer admission. Safe Session/Run evidence labels the guard tier
and includes only a twelve-hex SHA-256 Revision fingerprint; the raw Version ID
or ETag never crosses the native boundary.

Phase 5 is implemented through the ordinary Workspace Root and Session seams.
The Parquet
leaf captures the complete admitted Overview/Schema/Row Group/Column Chunk/Page
arena from guarded ranges; core publishes the existing Parquet Session shape,
serves Preview and Page Detail through guarded live reads, preserves Stored
payload as retained evidence, and registers only a private identity-checking
DataFusion reader factory. A shared process-local cache uses at-most-1-MiB
aligned revision-keyed blocks, the frozen 128-MiB/4,096 process and
32-MiB/1,024 per-Connection-Revision limits, exact-miss single flight, LRU
eviction, and authorization checks before lookup and return. Deterministic
unit and loopback tests include a real checked-in Parquet file, cache
single-flight/revocation, complete structure, live reads, monotonic
invalidation, exact-Revision fresh-lease Open Latest, and Query. A focused
provider test additionally proves reacquisition resolves a new profile
Generation without changing the retained Connection Revision. Safe
`SourceAccess` and per-operation `RemoteReadSummary` projections are retained
on successful Open, Preview, Page Detail, and Run evidence. The immutable Run
Result context rail keeps the exact Connection, Connection Revision, guard
strength, request/byte summary, and persistent cleartext-HTTP warning visible.
Remote-capable
Open, Open Latest, Preview, Page Detail, and Query failures cross Tauri as the
bounded #138 envelope; definitive live-read failures remain monotonic while
retained structure stays readable.

Phase 6's bounded ListBuckets/legacy snapshot, manual Mount, Root Check,
AWS HeadBucket region resolution, explicit settings recovery, credential-free
native-picker import/export, destructive reset with inline confirmation,
remote lazy listing, continuous cleartext-HTTP warning, and caller-Window Root
composition are also implemented. Region resolution has an independent
30-second, one-logical-request/three-attempt/192-KiB envelope, accepts bounded
region evidence on an AWS denial without claiming access, rejects redirect
fallback, and converts only to a durable fixed region. The deterministic
unit/loopback suites and the digest-pinned Silo
round-trip/endpoint-stop/restart lane pass as of 2026-08-16. The full current
regression passes 516 frontend tests across 53 files with 3,007 assertions,
304 Rust tests with two external Silo tests and one real Keychain round trip
intentionally ignored in the ordinary workspace lane, the production frontend
build, rustfmt, and
workspace all-target Clippy with warnings denied. A focused 1280×720 Browser
Mock recheck keeps Connections as a peer Activity, configuration inline with no
Web dialog, drafts and Editor Tabs stable across Activity switches, roving
keyboard navigation intact, root geometry unoverflowed, and the console clean;
it remains presentation evidence rather than native WKWebView acceptance.
The owner manually confirmed the same focused interaction on 2026-08-17 in a
freshly rebuilt debug
macOS bundle whose identifier is `app.prisena.desktop`: the native Activity Bar
exposes Explorer and Connections as peer tabs, Connections opens the inline
New Connection route without a Web dialog, an unsaved non-secret draft survives
Explorer/Connections switches, and native Up/Down roving focus returns to the
same draft. File > New Window creates a second real native Window with an
independent blank Activity state; the Window menu exposes both native Windows,
switching back restores the first Window's draft, and closing the blank Window
returns to that first state. Two selected local fixture paths additionally stay
one-per-Window, and selecting an already owned path focuses its existing Window
without duplicating or replacing either path. This is a narrow current-bundle
WKWebView/window-isolation smoke, not the still-required remote-Mount owner
matrix, signed Keychain Sheet, progress/cancellation, or distribution
acceptance gate.
The same native Silo-backed path then exposed a production-only Query white
screen. Web Inspector and a sub-second production-bundle Browser loop both
captured CodeMirror rejecting every extension because the linked worktree and
main checkout supplied separate module identities for CodeMirror state. The
first state-only repair made Query render, but owner review correctly found
that syntax highlighting and automatic completion were still absent. The
minimal final Vite contract deduplicates `@codemirror/state`,
`@codemirror/view`, and `@codemirror/language`: removing view or language makes
both presentation probes red, while autocomplete itself need not be deduped.
The configuration regression test, complete frontend suite, production build,
and production Browser Query loop pass with 58 highlighted tokens, eight
automatic candidates after sequential `SEL`, and no new chunk error. The owner
then confirmed syntax colors and completion hints in the freshly rebuilt native
bundle.

Before that rebuild, the owner confirmed one successful real remote Query/Run
with five retained result rows. After the exact Silo endpoint stopped, retained
Overview/Schema/Row-Group structure and the prior immutable Run remained
readable, while new Query, Open Latest, and Path Check operations failed
explicitly without a white screen, successful Run, or evidence rewrite. This
closes the focused endpoint-stop behavior. The pinned automated Silo lane now
passes restart recovery; the final visual run did not recreate the already-cleaned
test Connection solely to repeat that automated case.

The explicit real-Keychain gate currently reproduces `SecItemAdd` →
`MissingEntitlement`: the debug bundle is linker ad-hoc signed, has no valid
code-signing identity, TeamIdentifier, or entitlements, and its Info.plist is
not signature-bound. No Keychain item or Connection settings commit is left
behind. Prisena does not fall back to the legacy Keychain or remove
`kSecUseDataProtectionKeychain`. Native mutation failures now cross Tauri as
stable safe codes; the Connections Activity refreshes the unchanged registry
without clearing the failure, exposes a focused `role=alert`, and specifically
explains that a signed application identity is required. The machine has zero
valid code-signing identities, so actual persistent-static acceptance remains
blocked rather than simulated.

Phase 8 is partially implemented. Production monotonic time, full jitter, and
waits are owned behind one private `remote_access` seam.
Deterministic tests inject literal time/jitter, prove retryable requests use
exactly three signed attempts and two accounted retries, distinguish the
50-millisecond transient and 1-second throttling full-jitter bases, and prove
400/401/403/404/409/412/416/501 definitive responses dispatch once without
waiting. The selected 408/429/500/502/503/504 status classes and
`SlowDown`/`InternalError`/`RequestTimeout` service codes each separately pass
through that one three-attempt layer. Direct list-control responses honor both delta-seconds and HTTP-date
`Retry-After`, choose the greater of server delay and full jitter, cap accepted
server delay at 5 seconds, and reject malformed values without using real test
sleeps. Bucket Discovery and ListObjects retain at most 64 KiB of sanitized
error body and stop reading at that ceiling even when a peer never completes
its response. The ledger still charges every byte in an already-delivered
transport chunk, including bytes beyond that diagnostic retention ceiling;
failed remote-read summaries now mark range/source/wire byte limits.
ListBuckets now always requests 500 service candidates, locally pages
that bounded response before following its native token, caps tokens at 1,024
bytes and chains at 20 service pages, and rejects XML beyond 32 levels, 200,000
events, or 255-byte candidate names. ListObjects independently permits 64
service pages and caps continuation state at 4 KiB. The shell cursor registry
enforces four cursors per Connection Revision, 256 process-wide, five-minute
idle expiry, fifteen-minute chain expiry, and owner-Window/filter/task binding.
Direct object HEAD now uses the same signer, connector, admission, retry, and
ledger boundary as ranges: it preserves `Retry-After`, accounts any body the
HTTP service exposes up to 64 KiB without waiting for EOF, maps definitive
statuses without relying on a HEAD body, and performs the final Version ID or
`If-Match` witness itself. Guarded GET now also owns its signed request and
response boundary directly: it requires an exact `206`, matching
`Content-Length`/`Content-Range`, identity encoding, and the retained Version
ID or `If-Match` witness; rejects redirects and ignored ranges before body
admission; bounds and accounts retry bodies; preserves `Retry-After`; and
charges every success-body chunk before rejecting an extra byte. One range
attempt timeout covers both response headers and the incomplete response body;
timeout and oversize terminals release every buffer/capture permit without
cache admission. Open capture reserves the exact aligned range before dispatch,
so a failed high-water admission sends no GET and every successful or failed
reservation rolls back.
A generated 100,000-Page Parquet fixture passes both
the format-native range-count gate and the complete guarded remote Open under
the 8,192-request envelope by decoding Page headers from bounded blocks.
Stable-Connection scheduling across live Revisions, active/pending limits,
buffer waits, cache-leader cancellation, process/revision byte and entry LRU
limits, and Open
buffer high-water accounting also have deterministic coverage. One external
HTTP-seam fairness case fills all eight active slots with Query-purpose reads,
queues Bucket Discovery, then queues later reads and proves the first released
slot dispatches Discovery before those later reads. A separate external
transport matrix freezes the safe precedence of range/protocol/redirect/
identity/authentication/retry diagnostics, including retry and throttling
ledger counts, without retaining the raw diagnostic. Both limited and
evidence-only ledger counters now fail closed at checked integer overflow and
retain their prior value rather than wrapping. A full
Open-to-DataFusion Query contract now freezes smaller test-only aggregate
limits and proves logical-request, admitted-source-byte, wire-body-byte, and
operation-deadline exhaustion, plus a terminal transport failure, all return
the bounded Query envelope with the exact limiting axis, retain Open-time
structure, drain any pending cache flight, and publish no successful or partial
Run evidence. Revision replacement and revocation cover the other two required
Query failure axes through the same public Session command.
The public remote Workspace/Workbench path also pauses the post-probe object
request at a loopback HTTP boundary, accepts `cancel_open_attempt`, drops the
pending transport future, retains terminal cancel progress, publishes no
Session, and then opens the same candidate cleanly on an explicit retry.
The adversarial body/parser lane additionally rejects unknown XML text nodes
over 4 KiB and multiple document roots. Chunked ListBuckets and ListObjects
responses that fill the exact 8 MiB success-body ceiling and then expose one
more byte now fail explicitly rather than publishing a truncated success; the
Bucket Discovery terminal ledger counts that observed byte. An isolated
public-seam integration process fills all 32 process HTTP slots plus all 64
pending slots across four Connections, rejects the sixty-fifth pending item
before dispatch, drains all admitted work, and proves a clean subsequent
request. The guarded range lane separately accepts exactly 8 MiB, rejects one
additional byte before dispatch, and observes no full-object fallback. Its
ETag-conditioned fallback also rejects a response whose ETag matches while
either the observed total size or Last-Modified witness has changed. A GET or
final HEAD that omits the identity required by an already-bound Revision is
`revisionGuardUnsupported`, distinct from an incomplete initial observation
and from positive `objectChanged` evidence.
The frontend now tracks that same correlation-only attempt with a fixed 250 ms
pull interval, admits snapshots and cancel results only for the current
`openRequestId`, and stops after a terminal or stale task. An empty Editor shows
the exact native phase, units, bounded remote counters, bytes, cache hits, and
elapsed time; an existing Editor remains mounted beneath a compact inline
status row. Both paths expose cancellation without a WebView dialog and invent
neither completion percentage nor ETA.

The implemented Paimon closure freezes positive Object Revisions and negative
absence observations, rejects post-Open unknown objects and every mutation
method, gives each Query a fresh aggregate budget, and preserves retained
structure on typed replacement failure. Deterministic tests and the
digest-pinned Silo lane cover Workspace recognition, Open, nested Preview,
Query, endpoint stop, and restart. The still-open phase-8 work is the wider
provider/adversarial matrix and signed native WKWebView
progress/cancellation acceptance. The focused current-bundle
Activity smoke above does not replace that full native interaction check, and
none of these gates are inferred from the passing Parquet or Silo lanes.

The 2026-09-08 local-Query follow-up shares reference-writer row expectations
between the deterministic HTTP and real Silo lanes for `append_only`, `pk_mor`,
`pk_dv`, `showcase_pk_dv`, `schema_evo` and `orc_append`. Twenty-eight SQL cases
check complete logical rows, aggregates, PK overwrite/delete predicates,
non-empty DV semantics, additive-schema nulls, exact Run Target Bindings and
full execution when only two result rows are retained. The HTTP lane purges its
test cache before each Query and observes bounded GETs for actual data files;
each Query still runs inside the local DataFusion context.

Both lanes reject INSERT/DELETE/UPDATE/CREATE and then requery unchanged
logical values. The HTTP lane also rejects a replaced data Object Revision
without hiding retained structure. Silo queries both the original and Open
Latest Sessions and repeats the whole matrix after service restart. The
controller's endpoint-unavailable probe and labelled-resource cleanup pass.
These are development acceptance results; the remaining signed native,
provider-specific and shipping gates still apply. Commands and gate results
are recorded in [the implementation plan](../PAIMON_REMOTE_QUERY_PLAN.md).

The subsequent 2026-09-08 Preview report exposed a separate command boundary:
the new Logical Paimon Preview still rejected remote Sessions, although Query
and physical-file Preview were implemented. ADR-0114 extends table, Partition
and Bucket logical Preview through the same frozen closure with a fresh
`LiveRead` budget. The reader remains local, preserves complete merge splits
and creates no Run. Its typed native command returns the normal row window
plus safe Remote Read Summary, or the existing remote failure envelope.
The deterministic matrix now covers seven tables including
`partitioned_buckets`, exact layout populations, paging, object-change
invalidation, and a Preview budget failure that leaves Query available.
The updated Silo lane also exercises those Preview scopes; this follow-up's
fresh gate status is recorded in ADR-0114 rather than inferred from the earlier
Query-only Silo pass.
Real-service diagnosis additionally fixed AWS URI encoding in the shared
object HEAD/range-GET URL builder. Partition delimiters such as `=` must be
encoded before the existing S3 signer consumes the URL, or a valid read can
be rejected as a signature/permission failure. The same real partitioned table
then opened with Query enabled and completed both local SQL and logical
Preview through the guarded public Workbench seam. Credential, containment,
conditional-read and read-only policies were unchanged.

The same day's large-table Open fix restores ADR-0052's source-read semantics:
remote Paimon counts actual Operator buffers, including provider planning,
instead of charging complete data-object lengths returned by Stat. The
512 MiB common limit is unchanged. The real minute-table Open, physical-file
Preview and local SQL pass; its whole-table logical Preview still reaches the
separate 256 MiB Live Read allowance. See the
[source-accounting evidence](../research/remote-paimon-open-source-accounting.md)
for the regression and measured counter boundaries.

The Iceberg leaf seam independently freezes and remeasures its caller-supplied
positive Object Revisions and negative absence observations, reads only
metadata and Manifest artifacts during Open, rejects post-Open unknown objects
and every mutation, and validates its exact static provider before and after
Query. The additive `operations.icebergOpen` policy field and
`icebergOpen` summary vocabulary reserve a distinct aggregate budget axis while
remaining backward-compatible with existing V2 policy JSON. Core remote
authority, cancellation/drain, Session/Open-Latest/member/Query lifecycle, and
fresh-Generation composition now pass their deterministic contract.

Delta uses the same closed authority shape without sharing Iceberg's format
types. The additive `operations.deltaOpen` policy field and `deltaOpen` summary
literal are backward-compatible with Remote Read V2 JSON. Core owns bounded
log listing and positive/negative closure accounting; the leaf owns exact
Version semantics and never receives a catalog or default credential chain.

The remote slice is still not release-accepted. Remote Paimon's guarded local
Query path and six-fixture deterministic/Silo matrix are implemented; Iceberg,
Delta, and Hudi deterministic plus compatible Silo paths pass. Broader provider
coverage, #135–#138 adversarial matrix, signed native
Keychain/Sheet/multi-Window/WKWebView acceptance, provider-specific AWS smoke,
and signed/notarized final artifact gate remain open. The current local `.app`
passes the artifact
allowlist, dependency, executable, dynamic-library, and test-marker scans, then
correctly fails at distribution-signature verification. The supported product
claim therefore remains local-only.

The existing local path remains available throughout. No migration creates a
remote Connection automatically, persists a local path, restores Tabs, or
performs startup I/O.

For the current bring-up phase, the Connection form defaults to
`environmentOnly` and presents `sharedStaticProfile` immediately after it.
Environment resolution accepts only the access-key identifier, secret, and
optional session token fields from the Prisena process. Profile resolution
reads only the exact selected static profile from `~/.aws/credentials` and
`~/.aws/config`, bounded to 1 MiB each, and ignores ambient profile/path
selectors. Both are reread for every Check or new lease and neither is copied
into the Application Settings Document. The standard files remain plaintext
user-managed input and are not described as equivalent to signed Keychain
storage. `keychainStatic` remains visible but explicitly says that a signed
macOS application identity is required.

## Compatibility and failure behavior

| Event | Required behavior |
| --- | --- |
| No settings files | First run with empty registry; local inspection works and no Keychain/network operation runs. |
| Unsupported/corrupt/recovery-required settings | Preserve bytes, expose explicit settings state, disable Connection mutation/remote access, and keep local inspection usable. Never reset silently. |
| Second process holds settings lock | That process may inspect local files; Connections/restored remote access and settings mutation are unavailable. |
| Commit indeterminate | Freeze later settings writes and every remote I/O, including old Sessions, until disk reload and revocation reconciliation. Retained evidence/local reads remain. |
| Missing/locked/expired credential | Keep Connection/Mount visible; new lease/request fails with typed safe status; never fall back or delete the Binding. An already-acquired unexpired lease may survive later device lock. |
| Connection rename/edit | Rename is presentation-only. Access edit creates a Revision and rebuilds Roots unchecked; old Sessions remain on old leases until explicit prior-Revision revoke/delete/final close. |
| Revoke/delete | Reject new dispatch and late completion. Delete persists deny-all and cleanup obligations, removes Mounts/unbinds Roots, and preserves Tabs/evidence. |
| Endpoint/permission/timeout/throttle | Fail only the operation when transient; same-Revision UI Retry starts one new bounded operation. No evidence or successful Run is partially published. |
| Object changed/missing/version unavailable | Apply #135/#138's scope-specific monotonic Live Read unavailability, retain structure/prior committed evidence, and offer Open Latest or reopen-current-Root rather than silently refreshing. |
| Range/condition ignored or full body returned | Fail `rangeUnsupported`/guard error before body admission when headers prove the violation; charge every byte in each already-delivered body chunk while retaining at most the bounded diagnostic prefix. Never stage a full data object as fallback. |
| Paimon incomplete/rejected/conflicting closure | Retain permitted terminal structure evidence, mint no invalid File Reference, and disable whole-table query. Never return partial rows. |
| Iceberg closure or core composition gate fails | Do not admit a remote Iceberg Session. Keep local Iceberg and the already admitted remote formats available; never bypass the guarded transport, widen the leaf store, or infer core/Silo/native acceptance from fake-store tests. |
| Delta closure or exact-provider gate fails | Publish no remote Delta Session or successful Run. Retain an already-open Session's structure, latch unsafe Live Reads, and require Open Latest through a fresh exact binding; never fall back to ListingTable or scan unadmitted Parquet paths. |
| Silo unavailable | Required integration lane fails; application/runtime never starts an alternative service. |
| Remote Paimon dependency/gate fails | Disable remote Paimon admission while retaining remote Parquet and local Paimon. Do not use `storage-s3`, widen credentials, or weaken containment. |

The observational ETag tier cannot detect a malicious/nonconforming service
that ignores conditions or reuses ETag, size, and time. ETag is always labeled
an opaque entity tag, not a content digest. HTTP remains explicitly supported
when selected and continuously warned; invalid certificates and signed redirect
downgrade/cross-origin replay remain forbidden.

## Verification and repository paths

Implementation should place tests and controllers at these owned boundaries:

```text
crates/prisena-core/tests/remote_access_contract.rs
crates/prisena-core/tests/connection_registry_contract.rs
crates/prisena-core/tests/remote_workbench_contract.rs
crates/prisena-core/tests/silo_remote_discovery.rs       # ignored/explicit lane
crates/prisena-core/tests/support/paimon_query_cases.rs  # shared test-only row oracles
crates/prisena-parquet/tests/random_read_contract.rs
crates/prisena-paimon/tests/readonly_storage_contract.rs
crates/prisena-iceberg/src/remote.rs                 # leaf seam/unit matrix
crates/prisena-delta/src/remote.rs                   # caller-owned store seam
src-tauri/tests/connection_ipc_contract.rs
tests/connections-activity.test.tsx
tests/multi-window-workspace.test.tsx
tests/remote-session-parity.test.tsx
tests/silo/pin.toml
scripts/ci/run-silo-integration.sh
scripts/ci/audit-release-artifact.sh
```

Names may be split mechanically when a file becomes unwieldy, but ownership
must not move. Tests use public interfaces and independent literal protocol/
evidence expectations; they do not mock private format/core helpers.

Required commands/lane outcomes after implementation:

```text
cargo test --workspace --locked
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
bun run test:frontend
bun run build
scripts/ci/run-silo-integration.sh
bun run prisena:build
scripts/ci/audit-release-artifact.sh <exact delivered artifact(s)>
```

The deterministic matrix, exact Silo pin/lifecycle, native acceptance, optional
AWS boundary, and artifact rejection list are #139 and
[`docs/research/silo-integration-and-shipping-gate.md`](../research/silo-integration-and-shipping-gate.md).
The Silo lane is required for remote changes and release candidates; it is not
part of ordinary tests. Browser Mock proves presentation only.

The final package is built in a clean macOS job which never receives Silo,
Docker, integration credentials/data/cache, or fixture material. It inventories
every `.app`/archive member and dependency, validates signatures, scans exact
sentinels/pins, and compares the audited/delivered hash. Any unknown executable,
resource, marker, unreadable archive, audit error, or hash mismatch blocks
delivery. Test source may remain in the repository but cannot be a normal/build
dependency, Tauri resource, sidecar, or release input.

## Rollback points

1. **Before schema V1 publication:** remove the dormant modules/UI route; no
   durable state exists.
2. **After schema V1 but before remote I/O:** an older binary ignores the
   application-settings files. Preserve those files and Keychain items; never
   downgrade, reinterpret, or delete them automatically.
3. **After Window migration:** retain the Window directory and local adapter
   even if remote access is disabled; reverting to one global Workbench would
   cross ownership boundaries and is not a safe feature toggle.
4. **After remote Parquet tracer:** disable admission/visibility of remote
   Connection/Mount intents at the composition root while leaving settings
   intact. Do not bypass guards to keep the feature visible.
5. **After remote Paimon:** disable its recognition/admission as one feature if
   its dependency or closure gate regresses; keep remote Parquet, local Paimon,
   settings, and retained evidence intact.
6. **After any security/revision regression:** revoke remote admission for the
   affected Connection capability and retain local functionality/evidence.
   Never roll back by enabling raw `AmazonS3`, Paimon `storage-s3`, unconditioned
   reads, full-object staging, broader credentials, or a different Silo pin.
7. **Release candidate failure:** do not ship the remote claim. Preserve the
   source/test evidence for repair, but exclude every test artifact from the
   candidate as usual.

Settings format, Keychain namespace, one-path-per-Window ownership, Object
Revision semantics, and Session parity are hard-to-reverse decisions; changes
to them require a new ADR rather than an emergency compatibility shim.

## Execution handoff

Implementation can start when the four accompanying ADRs and documentation
amendments are accepted. Start with phase 1 and the first failing public-
interface tracer test. Do not implement production remote access inside issue
#140, do not create a PR from the throwaway interaction prototype, and do not
claim completion until every required lane above passes on the final candidate.
