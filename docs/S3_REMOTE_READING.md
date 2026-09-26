# Connection-based S3-compatible remote reading

This is the current remote authority and data-access contract as of 2026-09-26.
The supported product remains **local Parquet**. Remote Connections, discovery
and guarded Worker readers are implemented development paths; other formats
require explicit development builds. Remote release, broader provider behavior
and distribution are not accepted by the local Parquet SDK work.

Current credentials are `vaultStatic` and `anonymous`, governed by
[ADR-0152](decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
and [Credential Vault](CREDENTIAL_VAULT.md). Local settings are V5 and portable
settings are V4. Historical Keychain/environment/profile contracts, the original
core-owned transport, implementation phases and dated Silo/native reports are
preserved in the [pre-consolidation archive](research/s3-remote-reading-pre-contract-consolidation-20260926.md).
They are not proof of the present vault-plus-Worker composition.

## Decision authority and scope

The original remote map fixes the following retained constraints. Later decisions
explicitly replace its credential backend and move execution into Workers:

| Decision | Retained contract |
| --- | --- |
| [ADR-0050](decisions/0050-publish-structure-snapshots-at-one-validated-boundary.md), [ADR-0051](decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md), [ADR-0052](decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md) | Complete required capture, final validation and atomic Open publication; structure navigation reads retained evidence. |
| [#128](https://github.com/prisena/prisena/issues/128), [#129](https://github.com/prisena/prisena/issues/129) | Reuse the locked S3/object-store dependencies and range-native Parquet interfaces; one revision guard covers inspection and Query. |
| [#130](https://github.com/prisena/prisena/issues/130), [#136](https://github.com/prisena/prisena/issues/136) | Paimon uses a caller-owned contained read-only boundary and a complete validated object closure, never default S3 FileIO or credentials. |
| [#131](https://github.com/prisena/prisena/issues/131) | Strict native non-secret registry, bounds, atomic mirrors, OCC, recovery and tombstone obligations; vault storage supersedes its Keychain choice. |
| [#132](https://github.com/prisena/prisena/issues/132) | Exact Binding/Revision, fresh non-refreshing Generations, native secret handoff, staged commit/compensation and explicit revocation; ADR-0152 replaces the former four-source roster. |
| [#133](https://github.com/prisena/prisena/issues/133) | Inline Connections Activity, native secure sheets and one path per owning Window. |
| [#135](https://github.com/prisena/prisena/issues/135), [#138](https://github.com/prisena/prisena/issues/138) | Version/conditioned Object Revision, preserved Session semantics, and Open Latest through the original still-live Connection Revision. |
| [#137](https://github.com/prisena/prisena/issues/137) | Frozen remote read budgets, bounded requests, source/wire accounting and explicit transport/caching policy. Current enforcement and historical differences are distinguished below. |
| [#139](https://github.com/prisena/prisena/issues/139) | Deterministic protocol evidence, a pinned Silo subset and separate native/final-package gates. |
| [ADR-0140](decisions/0140-delegate-session-source-authority-to-format-workers.md), [native interface](FORMAT_PLUGIN_NATIVE_INTERFACE.md) | Host owns discovery and source authority; Worker owns body reads, format evidence, Jobs and Session lifetime. |

The scope is AWS Regional endpoints and explicitly configured S3-compatible
origins, read-only discovery, selected standalone file targets and contained table
targets. It adds no general cloud SDK, arbitrary object URL, default credential
chain, full-data-object staging fallback, persistent data cache, saved Session,
catalog, write SQL, cross-device sync or claim of complete S3 compatibility.

## Current ownership

```text
owner Window / React Workbench
  -> Tauri safe commands and native secure sheets
  -> application-wide ConnectionAuthority + NativeSettings + credential vault
  -> engine-free Host discovery and opaque Window/source/Session bindings
  -> delegated source + fresh Job credential over private gRPC
  -> selected plugin Worker runtime
  -> format-owned source binding / revision guard / read budget
  -> format leaf, Query provider and immutable result
```

| Owner | Responsibility |
| --- | --- |
| `prisena-core::application_settings` | V5 non-secret records, strict validation, durable OCC/mirrors, migration/recovery and portable V4 exchange. |
| `prisena-core::connection_registry` | Connection/Mount identity, current and retained Revisions, vault Binding lifecycle, leases, staging/compensation, revocation and cleanup/deletion obligations. |
| `prisena-credential-vault` + Tauri native adapter | Encrypted records, process-wide protection and native secret/setup/unlock sheets. Neither plaintext nor master key enters WebView state. |
| `prisena-core::remote_discovery` | Engine-free signed bucket discovery, region resolution, Mounted Root check and bounded directory/recognition listings. It reads no object bodies and holds no range cache. |
| Native Host / Window directory | Caller-derived owner, zero/one Root, opaque discovery/source/Session references, generic Jobs, fresh credential correlation and Worker fences. |
| `prisena-default-worker::remote_store` | Private S3 transport bootstrap with explicit credentials, endpoint/addressing policy, system TLS, redirects/proxies disabled and no ambient resolver. |
| Worker `*_source.rs` and matching adapters | Authorized object scope, revision witnesses, format closure, bounded reads, operation policy, cancellation/revocation admission and format-native Session publication. |
| Format leaves and `prisena-query` | Format-specific evidence and ready providers; no application registry, credential vault, default resolver or unbounded raw-client authority. |
| Frontend | Safe projections, inline drafts, request correlation, progress/errors and navigation; no secret, reusable client, signed request or raw continuation token. |

Each selected complete Parquet plugin has an independent application-wide
Worker. The three non-shipping verification plugins are local-file contributions;
their existence does not establish remote support. Other development formats
retain the aggregate Worker. Shared frontend rendering is not isolation, and
package verification or delegated source checks are not an OS sandbox.

## Durable Connection and Mount records

[Application Settings](APPLICATION_SETTINGS.md) owns local V5 storage and
portable V4 migration/commit rules. The local discriminator is
`prisena.application-settings`; every full object rejects unknown fields. This
representative current document fixes credential and tombstone field spelling:

```json
{
  "format": "prisena.application-settings",
  "schemaVersion": 5,
  "documentRevision": 30,
  "connections": [
    {
      "connectionId": "connection.analytics",
      "displayName": "Analytics",
      "presentationOrder": 0,
      "connectionRevision": "revision.analytics.1",
      "endpoint": {
        "kind": "custom",
        "baseUrl": "https://storage.example.test",
        "signingRegion": "us-east-1",
        "defaultBucketRegion": "us-east-1"
      },
      "addressing": "pathStyle",
      "transport": "httpsSystemTrust",
      "credentialBinding": {
        "bindingId": "binding.analytics.1",
        "source": { "kind": "vaultStatic" }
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

The other current union forms are
`{"kind":"awsRegional","region":"us-east-1"}`,
`{"kind":"anonymous"}` and `{"kind":"fixed","region":"us-west-2"}`.
Addressing is `pathStyle` or `virtualHostedStyle`; transport is
`httpsSystemTrust` or explicitly warned `httpCleartext`. Vault material is stored
separately, keyed by the opaque Binding, not embedded in this document.

Validation precedes snapshot publication:

- Registry IDs are opaque 1–128 byte ASCII strings from `[A-Za-z0-9._:-]`.
  They are not user paths, URLs, display names or secrets.
- `presentationOrder` is unsigned 32-bit; ties sort by Connection ID without
  requiring dense renumbering.
- Connection/Mount display names are already trimmed, 1–256 UTF-8 bytes and
  contain no NUL/C0/DEL control. They are not normalized or case-folded.
- Regions are 1–128 ASCII bytes from `[A-Za-z0-9._-]`.
- Custom endpoint `baseUrl` is a trimmed absolute HTTP(S) origin of at most
  2048 bytes, with host/optional port and only a root path. No userinfo, query,
  fragment or scheme disagreement with transport is admitted.
- A path-style bucket is 1–255 ASCII bytes from `[A-Za-z0-9._-]`, excluding `.`
  and `..`. Virtual-hosted buckets additionally require the 3–63-byte lowercase
  DNS-compatible subset, alphanumeric label boundaries and no IPv4 spelling.
- A Mount prefix may be empty; otherwise it is at most 1024 UTF-8 bytes with no
  leading/trailing slash, empty/`.`/`..` segment, backslash, control, `://`, `%`,
  `?` or `#`. Intent normalization may remove one trailing slash before commit;
  the durable reader never silently rewrites stored text.
- Connection IDs, current Revision IDs, current Binding IDs and Mount IDs are
  unique in their typed collections. Every Mount references a current Connection.

A Connection deletion tombstone contains only `connectionId` and cannot name a
current Connection. A credential cleanup tombstone contains `connectionId` and
`vaultBindingId`; it references a current Connection or its deletion tombstone,
never a current Binding or a duplicate cleanup Binding. It stores no secret,
Source configuration, Revision, retry state or native status. Final-lease cleanup
removes the obsolete vault Binding; after its last cleanup obligation, a separate
durable reconciliation retires the deletion tombstone. These records must not be
repurposed to delete retired Keychain items.

Bounds are 256 current Connections, 32 Mounts per Connection, 1024 total Mounts,
256 combined tombstones and 8 MiB serialized settings. Owner-only primary/backup
mirrors and lifetime lock remain at fixed native children; unsupported, damaged,
recovery-required, second-process and indeterminate states preserve data and fail
closed. Startup/restoration performs no remote I/O. Local inspection remains
available when the registry cannot be used.

Legacy local settings preserve non-secret configuration, mint missing vault
Bindings for retired sources and require credential re-entry. They never read,
migrate or delete actual Keychain items or external AWS files. Portable import
contains desired non-secret configuration only, mints all local identities and
requires new credential binding. Settings reset and vault reset are different
explicit operations; neither is a recovery fallback for damaged data.

## Credentials, leases and revocation

ConnectionAuthority validates the exact document/Connection revision and
non-secret draft before any native credential effect. A vault-static create/edit
uses an owner-Window native secure sheet, allocates a new Binding, stages the
vault record, commits settings with OCC and compensates failed transitions.
The authority owns ordering, deferred cleanup and late-completion rejection;
the shell supplies native presentation and safe DTOs.

Current sources are exactly vault-static and anonymous. Saved credentials are
access key, secret key, optional token and expiry. Each acquisition returns a
fresh zeroizing, non-refreshing Generation. There is no environment, profile,
IMDS, STS, command-provider, HTTP-provider or default-chain fallback. Connection
Check proves local configuration/source/signer/transport construction only; it
is not a network, bucket-permission or successful-Open check.

A Session retains the exact source location, Connection Revision, Credential
Binding and Mount relationship accepted at Open. It never consults a later
mutable Connection or Mount to retarget reads. Each remote reading Job reserves
execution capacity before requesting fresh credentials through that retained
binding. Epoch, Job, source reference, Connection Revision and readiness nonce
correlate request/supply. Late, expired, duplicate, reordered or revoked supplies
cannot authorize work.

The native registry reserves a retained Binding before releasing its application
mutex for vault I/O. This delays cleanup without blocking revocation; a completion
after revocation is rejected. Vault lock denies subsequent acquisition but does
not cancel work that already acquired credentials, revoke its Revision or recall
copied bytes. Password/mode changes and reset follow the same rule. Worker polling
never opens an unlock prompt; explicit native entry points can present an
owner-Window sheet before submission. See the vault guide for protection modes.

Rename is presentation-only. Access edits create a new Connection Revision and
rebuild related Roots unchecked; existing Sessions remain on their old retained
binding until release or explicit revoke/delete. Revocation immediately fences
Host dispatch and late read results. Workers acknowledge only after installing
the exact Revision's read fence; missing acknowledgement within the control
deadline fails that Worker epoch. Retained zero-source-I/O evidence can remain
readable. No fence claims to recall a sent service request or copied secret.

Deletion persists deny/cleanup obligations, removes Mounts, unbinds matching
Roots and rejects late sheet/discovery/read completions across Windows. It leaves
Tabs and already-delivered evidence visible, without preserving live access.

## Window, command and discovery contract

Commands derive the caller's Window from the trusted native label. Renderers
cannot choose another Window, change endpoint/bucket/prefix through an Open
command, supply a credential, raw service token or arbitrary object URL/range.
Non-secret Connection edits may contain their validated configuration; later
operations resolve it only from committed native identities.

| Command group | Required safe behavior |
| --- | --- |
| `get_connection_registry` | Safe availability, document revision, current Connection/Mount projections and bounded cleanup status. |
| `apply_connection_mutation` | Typed non-secret intent plus expected revision; `credentialSource: { kind: "vaultStatic" }` requests native secret handoff, never embeds the secret. |
| `check_connection` | Exact Connection/Revision/request identity and local-construction proof. |
| `revoke_previous_connection_revisions` | Exact current Connection Revision; explicit prior-Revision fences, no durable settings history. |
| `discover_buckets` | Bounded candidates under exact Connection Revision and owner/task/filter-correlated opaque cursor. Discovery permission is optional; manual Mount remains possible. |
| `resolve_aws_bucket_region` | AWS Regional Connection plus validated bucket; bounded HeadBucket region evidence without following redirects or claiming bucket access. Only a validated fixed region is later persisted. |
| `check_mounted_root` | Exact committed Mount and current Connection Revision; reports the selected bucket check, not object/prefix readability. |
| `open_mounted_root` | Mount ID and focus/new-Window intent only; native code resolves authority and path ownership. |
| `export_connection_settings` / `import_connection_settings` | Native-picker-owned credential-free portable V4 exchange; expected revision, fresh local identities and later credential binding. |
| `recover_connection_registry` / `reset_application_settings` | Explicit typed actions, no renderer-selected storage path or silent reset. |

Each owning Window has zero or one local or remote path. Opening an already-owned
Root focuses that owner. An unowned Root reuses a truly blank Window or creates a
new one. Closing a path releases discovery while preserving Tabs/Sessions;
forgetting a Mount removes its specification and bound Roots without deleting the
Connection. A Mount edit preserves Mount ID but replaces Root ID/generation,
entries, cursors and discovery state. Closing a Window releases only its own
work and drafts. Target focus-or-open deduplicates inside its owner, never steals
a Tab from another Window. There is no process-wide single-Query gate.

Connections is a peer Activity, with inline forms, checks, discovery, paths and
errors. Switching it temporarily projects Connections into Primary Sidebar
without mutating requested Tool layout or active editor work. Secret/setup/unlock
input uses native secure sheets; ordinary configuration does not add a WebView
modal dialog. A sheet completion must still match owner, task, expected settings
revision, Connection subject and draft identity.

The current engine-free discovery implementation is
[`remote_discovery.rs`](../crates/prisena-core/src/remote_discovery.rs), with
policy version 3: page size 1..=500, response acceptance at most 8 MiB, native
continuation token at most 2048 bytes, object key at most 1024 bytes, 10000 parsed
bucket candidates and 20000 parsed list items. Connect timeout is 10 s, each
request attempt 30 s and a logical request has at most three attempts. The
current retry loop handles transport failure, throttling and server error with
bounded attempts; it does not implement the archived jitter/Retry-After controller.
Host summaries report cache counters as zero because this Host holds no cache.

These are response/protocol acceptance bounds, not proof of a peak allocation
ceiling: the current discovery client collects a response before testing its
body length. Earlier streaming-parser/transport evidence belongs to its archived
implementation. Restoring or extending stronger guarantees requires current-path
implementation and tests, not reusing that old result.

## Object Revision and Session publication

The required guard admits an observed object identity rather than relying only
on size/Last-Modified. Current Worker bindings require a bounded strong ETag and
valid modified-time witness, retain a nonempty non-`null` Version ID when offered,
and compare returned ETag, size, time and retained version. Reads carry the bound
version and `If-Match` through the guarded store. Raw version/ETag values are
native-only; display identities are safe fingerprints, not authority.

An ETag is opaque, not a content digest. The conditioned observational tier cannot
prove safety against a malicious/nonconforming service that reuses witnesses or
ignores conditions. Unknown/missing guard support fails closed; a changed object
does not silently become the Session's new Revision. Range reads must match the
admitted range and exact expected length; there is no full-object data staging
fallback. TLS uses system trust, invalid-certificate bypass is forbidden, HTTP
requires explicit warned selection, and signed redirect/downgrade replay is denied.

Remote Open follows the common Worker Job and attachment boundary:

1. Resolve an opaque source intent under the owner and freeze the selected producer.
2. Retain exact Connection/Binding/Mount authority, acquire fresh Job credentials
   after capacity admission and observe the required object identities.
3. Capture the format-native structure and required positive/negative closure
   under frozen Open/read budgets; perform final witness/provider checks.
4. Publish one Worker Session only after complete validation, then atomically
   attach its bounded decoded result to the still-live Host owner.

Failed/canceled capture publishes no Session. Afterwards retained structure,
Outline and Quick Look projection issue no remote request. Preview, explicit
physical detail, Query and source-derived Open are live reads under the bound
source and current read fences. A detected invalidation retains previous evidence
and prevents unsafe live continuation; it never publishes partial successful Run
evidence or disguises a source failure as Worker availability.

Open Latest creates a new Session through the source Session's same still-live
Connection Revision and Mount binding with a fresh Generation. It cannot reuse
the old Generation or adopt current Connection settings. Opening from the current
Root is the explicit route to a current Connection configuration. A table-child
independent Open uses a walk-minted File Reference and exact member identity,
subject to standalone capability selection, never a renderer path.

## Format-owned object closure

| Target | Selected authority and retained closure |
| --- | --- |
| Parquet | One bound object and range-native retained footer/schema/Row Group/Column Chunk/Page arena; guarded live Preview, physical detail and private Query reader. |
| ORC, Avro, CSV | Selected file adapters retain their own structures and use matching Worker source guards; no Parquet DTO substitution. |
| Paimon | Latest `main` Snapshot/Schema, canonical relative names and complete validated object closure, including provider-reported live-read paths and admitted Parquet/ORC/Avro members. Unknown objects and mutations fail closed. |
| Iceberg | Explicit metadata JSON authority and one exact Bound Snapshot; metadata/Manifest/data/delete positive revisions, required absences, immutable account and exact static provider validation. No catalog or latest-file guessing. |
| Delta | Bounded `_delta_log` recognition, exact Bound Version and log/checkpoint/sidecar/data/CDF/DV inventory with required next-log/reader-probe absences; native exact `DeltaScanNext` provider. |
| Hudi | Bounded `.hoodie` recognition and one admitted completed Instant, Timeline/File-Slice/log closure and exact COW/admitted-MOR provider. |

Positive revisions and required negative observations are frozen before Query
admission. An unknown post-Open path or a formerly absent required object becoming
present cannot extend the closure silently. Format leaves receive caller-owned,
revision-aware read seams without credentials, catalog/default chain or mutation
operations. Provider enumeration and pre/per-read/post validation remain
format-specific; no universal Snapshot/Manifest/File-Slice DTO is introduced.

Paimon uses no Paimon-owned cloud FileIO, REST environment or catalog. Its pinned
provider's own decoding/resource behavior remains an explicit audit boundary;
open-time containment is required for any future support claim. Logical Preview
uses its fresh Live Read allowance and retains merge/delete/schema semantics;
physical member rows remain file evidence. Paimon source accounting charges actual
read buffers rather than charging whole object lengths returned by Stat.

Every Query constructs a fresh local DataFusion execution context/provider over
the already accepted binding. It is not remote compute. Unknown/latest/external
locations and all writes fail closed; `prisena-query` receives a ready context,
not Connection or S3 authority. Source errors and budget exhaustion publish no
successful/partial Run. Result rows and batch summaries remain independently
bounded by the accepted Job policy.

## Remote read budgets and current enforcement

[`RemoteReadBudgetPolicy`](../crates/prisena-model/src/remote_read_budget.rs)
retains schema/policy V2. These declared defaults are separate from Host discovery
policy V3 and from the Job scheduler/result settings. Format adapters validate
requested policies and refuse values wider than their default policy. They freeze
operation limits and combine them with capture/deadline constraints.

| Operation axis | Deadline | Logical requests / HTTP attempts | Source / wire bytes | Unique objects | List pages / items |
| --- | ---: | ---: | ---: | ---: | ---: |
| `parquetOpen` | 60 s | 8192 / 12288 | 512 / 768 MiB | 2048 | 64 / 32768 |
| `paimonOpen`, `icebergOpen`, `deltaOpen`, `hudiOpen` | 300 s | 20000 / 30000 | 2 / 3 GiB | 2048 | 64 / 32768 |
| `liveRead` | 60 s | 2048 / 3072 | 256 / 384 MiB | 2048 | Not declared |
| `query` | 300 s | 20000 / 30000 | 2 / 3 GiB | 2048 | Not declared |
| `physicalDetail` | 5 s | 64 / 96 | 4 / 8 MiB | 1 | Not declared |

The declared transport policy has 5 s connect, 15 s control-attempt, 30 s
range-attempt and 15 s retry-window limits, at most three attempts, 8 MiB maximum
range and 64 KiB diagnostic retention. Its transport/cache fields retain these
bounds: client/process active attempts 8/32; pending attempts 16/64; buffers
64/128 MiB; blocks at most 1 MiB; process cache 128 MiB/4096 entries and revision
cache 32 MiB/1024 entries. Contradictory, zero, overflow-incompatible or unsupported
policies are rejected; list pages/items must be declared together.

Do not confuse those declared policy fields with verified implementation of every
old transport mechanism. The current Worker bootstrap disables object-store
retries (`max_retries: 0`), redirects, ambient proxies and content decompression.
Format `JobReadBudget` enforces the effective request limit as the smaller of
logical requests and HTTP attempts and admitted source bytes as the smaller of
source/wire allowance, plus range, operation deadline and read-attempt/completion
fences. A range timeout covers fetching metadata and its remaining body time;
returned range/length and Revision must agree before publication.

That conservative admitted-read budget is not an independently measured ledger
of every on-the-wire byte. Current format source bindings do not re-establish the
archived shared process/revision block cache, single-flight/LRU controller or
aggregate transport semaphore proof merely by retaining their policy fields.
A selected budget axis is determined by its adapter operation mapping; a field
name does not prove every UI action uses a distinct axis. Release acceptance must
verify current enforcement, actual response buffering, retries, closure limits
and source/wire accounting through the final package. No application-global
remote memory ceiling follows from these declarations or per-plugin Job limits.

The original strict cache/retry/accounting requirements and adversarial results
remain in the archive and linked decisions. They may guide restoration/verification
but cannot be relabelled as current-path measurements or weakened silently to make
a remote release gate pass.

## Failures, persistence and teardown

| Event | Required outcome |
| --- | --- |
| Missing settings files | Empty registry; ordinary local inspection works without vault/network setup. |
| Unsupported/damaged/recovery-required settings or second-process lock | Preserve files, disable affected settings/remote authority and keep local inspection available. |
| Indeterminate durable commit | Freeze later writes and affected remote authority until disk reload/reconciliation; keep retained evidence. |
| Missing/locked/expired credential | Preserve Connection/Mount and expose safe status. No fallback or automatic Binding deletion. Already-issued unexpired authority follows the non-disruptive vault rule. |
| Rename/access edit | Preserve presentation-only rename semantics; access changes mint Revision and unchecked Root bindings while old Sessions remain exact-bound. |
| Revoke/delete | Fence new reads and late completions; persist cleanup obligations, unbind Roots and retain delivered evidence. Missing Worker acknowledgement fails its epoch. |
| Endpoint/permission/timeout/throttle | Typed bounded operation failure; an explicit same-Revision retry starts new bounded work, never partial success. |
| Missing/changed/unsupported Object Revision or invalid range | Reject unsafe live continuation, preserve prior evidence and require an explicit fresh source operation. No unconditioned/full-object fallback. |
| Rejected/incomplete/conflicting table closure | Do not grant a provider or member reference outside the accepted closure; a format may retain its defined terminal structure, but not publish partial table rows as success. |
| Worker loss | Fence its live Jobs/Session handles. Delivered Runs remain readable; Retry creates a new epoch without replay. |
| Silo or final-package gate failure | Fail the required test/release lane. Never start an alternative runtime service or change the pin silently. |

Remote error/status projections are bounded and sanitized; no raw error chain,
credential, signed header/query or native continuation leaks into a WebView.
Safe counters disclose their operation/scope and unavailable values honestly.
Closing the last live owner/reference removes its authority and asks for bounded
background release. Already-delivered snapshots follow the Host owner lifetime;
this is not persistent source caching or saved Session history.

## Current verification and historical evidence

Current code/test owners include:

- [Native settings](../crates/prisena-core/src/application_settings.rs),
  [Connection authority](../crates/prisena-core/src/connection_registry.rs),
  [Host discovery](../crates/prisena-core/src/remote_discovery.rs) and
  [migration tests](../crates/prisena-core/tests/settings_migration_contract.rs).
- [Worker S3 bootstrap](../crates/prisena-default-worker/src/remote_store.rs),
  [Parquet source guard](../crates/prisena-default-worker/src/parquet_source.rs),
  each table's `*_source.rs`/adapter and independent format-leaf contracts.
- [Worker Silo lane](../crates/prisena-default-worker/tests/silo_workers.rs),
  [discovery Silo lane](../crates/prisena-core/tests/silo_remote_discovery.rs),
  [pinned service](../tests/silo/pin.toml) and
  [controller](../scripts/ci/run-silo-integration.sh).

Remote changes require deterministic source/protocol/lifetime tests, appropriate
locked Rust/frontend/format gates, the explicit pinned Silo lane, current native
interaction checks and the exact delivered-artifact audit for a release claim.
Serialize Cargo commands that build different feature sets into a shared target
so their named Worker executables cannot overwrite each other's test candidates.
Browser Mock demonstrates presentation only, and package/RPC acceptance is not
native WKWebView acceptance.

The archive retains the 2026-08-30 Silo discovery/format/stop/restart matrix, the
2026-09-08 Paimon Query/Preview follow-ups, earlier local debug-bundle interactions
and retired Keychain signing failures. Those tests describe their original
credential backend, transport and artifact. The later
[SDK report](research/parquet-plugin-sdk-acceptance-20260926.md) explicitly excludes
remote Silo/release acceptance. Vault integration has separate native evidence in
its guide. Neither result combines automatically into acceptance of the current
vault + selected plugin + provider remote workflow.

The final-package gate remains separate: build in a clean macOS job without
Silo/Docker/integration credentials or fixture data, inspect every delivered
member/dependency, verify applicable signatures and artifact identity, and reject
unknown executables/resources, test sentinels, unreadable members or hash mismatch.
The [Silo and shipping gate](research/silo-integration-and-shipping-gate.md) records
that policy. Signing, notarization and wider provider-specific behavior remain
open; this document does not grant a release claim.

## Rollback and exclusions

Preserve settings mirrors, vault databases and exact user outputs. Disable the
affected remote admission or revert source with compatible rebuilt receipts;
never downgrade/reinterpret settings, restore retired credential sources or revert
the per-Window ownership model as a feature switch. An affected table gate must
not be bypassed with raw stores, catalog/default credentials, ListingTable,
unadmitted Parquet paths or full-object staging. Preserve unaffected local work
and already-delivered evidence. Settings/vault formats, authority, closure and
revision changes require their own recorded decision.

The user remains trusted and local. Path-based local containment is not race-free
filesystem confinement; remote capability checks do not sandbox a server,
network, dependency or copied credential. No persistent cache, automatic refresh,
external compute, write capability, telemetry, saved Workspace or global transport
resource guarantee is added by this contract. [Security Policy](../SECURITY.md)
records broader release and threat-model boundaries.
