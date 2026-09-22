# ADR-0053: Persist Connections and issue native access capabilities

- **Status:** Accepted; settings, authority, native static credentials, and
  remote capability issuance are Tauri-composed; native/release gates pending
- **Date:** 2026-08-15
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0019 for non-secret Connection metadata,
  Mounted Root Specifications, and cleanup/revocation state only
- **Preserves:** process-local Roots, Sessions, Tabs, Runs, routes, evidence,
  layout, theme, and opaque runtime references; ADR-0019 still defers their
  persistence
- **Normative detail:** [#131](https://github.com/prisena/prisena/issues/131#issuecomment-5290436996),
  [#132](https://github.com/prisena/prisena/issues/132#issuecomment-5290848058),
  and [the implementation specification](../S3_REMOTE_READING.md)

## Context

Remote access needs reusable service configuration, but a Connection is not a
Workspace Root or an Inspection Session. Static credentials must survive a
restart without entering JSON, WebView state, logs, or an ad hoc frontend
store. Connection edits, old live Sessions, crash recovery, credential cleanup,
and deletion also need identities that a mutable settings object cannot supply.

ADR-0019 correctly rejected casual Workspace persistence. It anticipated one
versioned native settings document, but did not decide which configuration was
safe to persist or how authorization survives edits and crashes.

> Storage/source policy superseded on 2026-09-22 by
> [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md):
> user-controlled SQLCipher vault and explicit public-default-key mode replace
> Keychain/environment/profile credentials. Original decision history follows;
> its native input and Binding/Revision lifecycle contracts remain applicable.

## Decision

Persist only application-wide, non-secret Connection configuration, Mounted
Root Specifications, Connection deletion tombstones, and Credential cleanup
tombstones in one strict, versioned native Application Settings Document.
`prisena-core::application_settings` owns schema, migration, validation,
optimistic concurrency, atomic mirrored commit, startup recovery, and the
lifetime file lock. Do not introduce `localStorage`, a Tauri store plugin,
SQLite, an append journal, or a generic production settings/vault trait.

Keep every static Credential Secret in one non-synchronizing, device-local,
when-unlocked macOS Data Protection Keychain item addressed only by an opaque
Credential Binding ID. Static entry uses an explicit owner-Window AppKit Sheet;
secret fields never cross the WebView/Tauri DTO boundary. Environment-only,
one named Shared Static Profile, and anonymous are the other explicit Sources.
No Source falls through to another or to a default AWS provider chain.

Schema V1 keeps deletion and external-secret cleanup deliberately separate. A
Connection Deletion Tombstone contains only its deleted `ConnectionId`. A
Credential Cleanup Tombstone contains the owning `ConnectionId` and one
`keychainBindingId`; V1 creates it only for a superseded Keychain-static item.
The Connection reference resolves to either a current Connection or its
Deletion Tombstone, the Binding cannot be current elsewhere, and both identity
sets reject duplicates. This avoids copying Source configuration or Revision
state into cleanup records while retaining enough durable association to remove
the deletion tombstone only after its final cleanup obligation is gone.
V1 serializes every durable registry identity as an opaque, native-generated
1–128 byte ASCII string using only `[A-Za-z0-9._:-]`; this bounds identity
fields without freezing a UUID/ULID generation scheme or admitting paths and
user-editable labels as identities.

V1 also freezes its union representation: typed object choices use an adjacent
`kind` field (`awsRegional`/`custom`, the four Credential Source kinds, and
`fixed`/`connectionDefault`), while Addressing and Transport use their exact
camel-case scalar values. The implementation specification owns the complete
field spellings and byte/grammar limits. Records and union variants reject
unknown fields; endpoint schemes must agree with Transport; Mounts resolve a
current Connection before addressing-specific bucket validation. Presentation
orders need not be dense or unique and use `ConnectionId` as their stable
tie-break. These rules make a committed V1 snapshot deterministic without
mistaking the parser for full S3-provider compatibility.

`prisena-core::connection_registry` owns a `ConnectionAuthority`. It turns
typed non-secret intents into durable transitions and issues opaque
non-serializable Access Leases for registry-derived targets. Each lease binds
one immutable Connection Revision, Credential Binding and independently
resolved Credential Generation, endpoint/transport policy, target scope, and
revocation gate. A Connection Check performs local construction only. Mounted
Root Check and optional Bucket Discovery are separate remote operations.

An access-affecting edit creates a new Connection Revision. Existing Sessions
remain on the old Revision until final close, explicit process-local prior-
Revision revocation, or durable Connection deletion. Deletion establishes
deny-all before asynchronous Keychain cleanup; late results are rejected and
retained evidence remains visible.

`ConnectionAuthority::apply(change_intent, owner_native_sheet_context)` is the
single deep mutation workflow. For static credentials it hides Sheet
presentation, Binding allocation, Keychain staging, settings OCC/commit and
publication, compensation, tombstones, and cleanup scheduling. `src-tauri`
derives the owner Window and injects the one concrete macOS dependency bundle;
it does not orchestrate those stages. `NativeSettings::apply` remains an
internal persistence primitive. Pure transition/effect planning, private
failpoints, and explicit test constructors provide the test seam without a
generic production Settings Store or Credential Vault trait.

## Consequences

The WebView can manage up to 256 current Connections and their Mounts without
receiving a secret or native provider. A restart restores configuration as
unchecked and performs no network request or credential prompt. Missing,
locked, corrupt, unsupported, second-process, and commit-indeterminate states
remain explicit and fail closed while local inspection stays available where
safe.

The settings and Keychain stores cannot commit atomically together. Fresh
Binding staging, durable cleanup obligations, deletion tombstones, startup
reconciliation, and deferred cleanup make the cross-store transition
recoverable without pretending it is one transaction.

An older application binary does not understand schema V1. Rollback preserves
the settings files and Keychain items rather than deleting, downgrading, or
silently resetting them. ADR-0005 freezes `app.prisena.desktop` as the
application identifier and `app.prisena.connection-credential.v1` as the
Keychain service; changing either requires an explicit migration. Distribution
and real persistent Keychain items remain blocked until control of
`prisena.app` is registered and verified.

## Rejected alternatives

- plaintext or application-encrypted secrets in JSON;
- WebView secret fields or a generic Tauri input dialog;
- a default/ambient AWS credential chain with SSO, process, ECS, or IMDS
  fallback;
- mutating one committed static Keychain item in place;
- letting Connection edit rebind old Sessions; and
- persisting Roots, Sessions, Tabs, evidence, discovery results, or service
  continuation tokens together with Connection configuration.

## Implementation and acceptance

The `application_settings` foundation now performs owner-only bounded
startup and strictly parses, validates, and retains the complete non-secret V1
Connection, Mounted Root, and tombstone record shapes. Its public contract tests
cover all union forms, unknown-field rejection, identity/reference conflicts,
field grammars, the collection limits, startup mirrors, and lock/filesystem
guards. One cleanup-reconciliation mutation now proves exact document-revision
concurrency, no-op stability, revision exhaustion, independently durable
same-directory candidates, backup-then-primary replacement, and fail-closed
handling on either side of the commit point. Explicit recovery restores the
backup's same committed revision, rejects a changed primary, and quarantines an
unreadable primary before replacement. It is opened once during Tauri startup;
the settings module itself exposes no remote transport, while its authority
issues the native-only leases consumed by the guarded S3 module. Typed create/presentation/access/delete
Connection mutations and create/update/forget Mount mutations now validate and
publish through the same atomic document boundary, including deletion and
Keychain cleanup tombstones. `ConnectionAuthority` now owns native
random Connection/Revision/Binding/Mount identity allocation, stable sorted
safe projections, exact document and Connection revision checks, and the
non-secret mutation entry point. Restored Connections remain unchecked and no
projection triggers source or network work. A Keychain-static create/edit
intent now invokes the owner-Window AppKit handoff, stages a fresh exact
Keychain binding before settings commit, compensates known pre-commit failure,
and defers superseded binding cleanup until the final lease drains. The
authority also implements
the exact anonymous, environment-only, and named shared-static-profile Source
boundary. Every local-construction Check and new Access Lease resolves a fresh
zeroizing Credential Generation; the environment and profile implementations
inject no HTTP/command/default-chain capabilities and never fall back. An
opaque non-serializable lease binds its exact Connection Revision and
registry-derived target to a process-local revocation gate. Existing leases
survive edits until explicit prior-Revision revocation, while deletion revokes
all known generations and late completions fail admission.

The Tauri façade now exposes safe registry projection, non-secret mutation,
local-construction Check, and prior-Revision revocation commands; command
schemas reject secret fields before native handoff. Required acceptance still includes the
remaining crash points and transitions,
locked/missing/expiry, environment/profile mutation isolation,
edit/delete/revoke races, late completion rejection, final-lease cleanup,
corrupt-settings no-delete behavior, native Sheet ownership/focus, and secret
sentinel absence from every serializable, log, debug, error, IPC, DOM, and
artifact surface.
