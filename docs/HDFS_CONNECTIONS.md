# HDFS Connections, mounts and activation

**Non-secret configuration and settings migration are implemented; HDFS access
and native acceptance remain pending.** Local V6 and portable V5 now preserve
explicit HDFS configuration beside S3. Restored/imported HDFS entries project
`unchecked` and display their protocol/configuration summary. Current access
commands refuse them before AWS credential input or S3 operations; there is no
HDFS editor, native keytab import, authentication Check, directory browsing or
application Parquet Open/Preview/SQL yet.

[ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)
owns the selected configuration/access contract; [ADR-0232](decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)
selects pure Rust client/authentication. ADR-0224/0225/0226 retain credential,
protection and source authority. The separate per-Job role in
[HDFS Reader](HDFS_READER.md) remains a qualification gate. The remaining access
flows below are selected requirements, not current behavior. This settings slice
adds no network grant; the [implementation plan](HDFS_IMPLEMENTATION_PLAN.md)
owns progress.

The [settings verification record](research/hdfs-settings-migration-verification-20261028.md)
binds the V6/V5 migration, native persisted display/restart and local Parquet
regression to their actual source and App/Worker pair. It enables no HDFS access.

## Configuration and durable identity

The current `ConnectionAccessV1` stores `access.protocol` and `access.config`;
`MountedRootScopeV1` similarly stores `root.protocol` and `root.config`.
`HdfsConnectionSettingsV1` validates through the pure `HdfsConnectionConfigV1`
leaf, and `HdfsMountedRootSettingsV1` through `HdfsMountedRootV1`. S3 retains its
own fields in its own variant. HDFS is a source protocol, not a Format Plugin.
The settings layer refuses a Mount/Connection protocol mismatch and an access
edit that changes an existing Connection's protocol. Existing S3-only mutation
inputs do not create or edit HDFS access; restoration/portable import can retain
its validated configuration.

The HDFS variant contains one explicit realm, an explicit client principal
(native keytab confirmation remains pending), 1–8 TCP KDC endpoints, one NN
endpoint with its exact service principal, and 1–64 DN mappings. Each mapping
associates the advertised endpoint with an explicit GSS connect endpoint/SPN.
Duplicate advertised endpoints and contradictory service associations are
refused; explicitly shared services are allowed. All principals belong to the
configured realm. No nameservice/defaultFS/HA, referral/SRV, `_HOST` instance
template, reverse lookup, implicit canonicalization or principal derivation is
admitted. The readonly preset is `aes256Sha2GssapiPrivacyV1`; it is configuration,
not evidence that a peer negotiated that policy or runs the controlled cohort.

Endpoints have explicit ports 1–65535 and an ASCII DNS host or numeric IP literal, at most 255 bytes; no URL userinfo, path, query, fragment or wildcard. Realm is 1–255 ASCII bytes. Require fully qualified, canonical principal text, at most 1024 UTF-8 bytes, without NUL/control; parsing must not silently change its service, instance or realm. Host-only bounded forward resolution freezes numeric endpoint/service associations for each Generation, including KDC access; readers perform no ambient resolution. This is logical authority, not a claim of per-address OS denial. Preserve typed spelling for display and reject ambiguous or oversized input before network work.

Use one read-only, versioned protection preset identifying ADR-0225's actual 20-only standard GSSAPI/auth-conf policy. Show that the qualified controlled Hadoop 3.5.0 DN cohort is required. A user checkbox or successful authentication does not attest a remote binary, token-key policy or full deployment cohort. No cleartext, legacy, automatic compatibility or advanced arbitrary Kerberos configuration option is provided.

Reuse application-registry ownership, settings OCC, native-generated IDs, atomic mirrors, indeterminate-commit refusal, staging/compensation, deferred vault cleanup and deletion tombstones. Access edits—including realm, KDC, NN/DN endpoint/SPN mapping, protection, client principal or Binding—create a Connection Revision and rebuild bound discovery Roots unchecked. Rename/order changes remain presentation-only. Existing Sessions retain their original Revision, Binding, mount relationship and source witness. A mount-path edit preserves Mount ID but replaces process-local Roots/generations/Entries/cursors across owning Windows; it never retargets a Session.

The native writer now uses local V6 and portable V5. Strict legacy V5/V4 S3
records are wrapped without losing their fields, local IDs, valid Bindings,
preferences or cleanup obligations. Reading migrates in memory and leaves the
original mirror unchanged; the next explicit durable mutation writes V6.
Portable export omits local authority and runtime metadata; import mints fresh
local identities and requires credential re-entry. Existing registry/count/8MiB
bounds remain. Both restore and import decode/validate without login or remote
I/O. Unknown/future input is preserved in the existing unsupported/damaged states.
No ticket/cache, Generation, DNS/check result or opaque discovery reference is
persisted. [Application Settings](APPLICATION_SETTINGS.md) owns these rules.

These two non-secret union values use the spelling exercised by the Rust
settings tests. They are not a complete local document or authentication proof:

```json
{
  "protocol": "hdfs",
  "config": {
    "schemaVersion": 1,
    "realm": "EXAMPLE.COM",
    "clientPrincipal": "user@EXAMPLE.COM",
    "kdcEndpoints": [{ "host": "would-contact.invalid", "port": 88 }],
    "nameNode": {
      "endpoint": { "host": "nn.invalid", "port": 8020 },
      "servicePrincipal": "nn/explicit@EXAMPLE.COM"
    },
    "dataNodeMappings": [{
      "advertisedEndpoint": { "host": "dn.invalid", "port": 9866 },
      "connectEndpoint": { "host": "dn.invalid", "port": 9868 },
      "servicePrincipal": "dn/explicit@EXAMPLE.COM"
    }],
    "protection": "aes256Sha2GssapiPrivacyV1"
  }
}
```

```json
{
  "protocol": "hdfs",
  "config": { "absolutePath": "/warehouse/%2e%2e/orders" }
}
```

The path is literal: `%2e%2e` is a component name and is not decoded to `..`.

[ADR-0230](decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md) selects the server-side meaning of the existing mapping: each exact NN-advertised stock endpoint maps explicitly to the independently configured GSS connect endpoint and complete SPN. Preserve stock NameNode advertisement; do not probe ports, derive a port arithmetically, infer GSS capability or retry the ordinary endpoint. Access-affecting mapping edits create the existing new Revision/Generation. Application access and server qualification remain separate from the implemented settings variants; [Controlled DataNode](HDFS_CONTROLLED_DATANODE.md) owns the server requirements.

## Native credential input — pending

Keep `vaultStatic` with a strict versioned HDFS-keytab secret envelope and type-check it against the Connection protocol; preserve AWS envelope compatibility. Native import selects a regular no-follow file, bounds the read and complete versioned secret envelope within the vault's existing 64 KiB payload and 2 KiB metadata ceilings (encoding overhead cannot increase the raw allowance), and confirms one explicit client principal actually present with the admitted key role/length. The configured client must match the committed native Binding metadata before acquisition; imported or renderer-supplied metadata alone grants no authorization. The native operation stages an owned copy, not a live file binding. Reject an unsupported or wrong-principal file without selecting another entry.

No keytab bytes, import path, password, cache locator or runtime service credentials enter WebView DTOs, settings, export, logs or retained evidence. Return only bounded safe committed principal/source status. Replacement uses a new Binding/Revision with existing OCC and cleanup; stale/canceled native sheets cannot commit. Preserve visible vault protection warnings. Vault lock stops later acquisition while already-issued valid work follows the accepted lifecycle. No default cache, environment/profile, password or silent refresh fallback is offered.

## Checks, mounts and discovery — pending

Save validates the configuration and completes any requested native credential transaction; successful network Check is not a prerequisite. Keep S3's existing `localConstructionOnly` proof separate. An explicit HDFS Connection Check acquires a fresh Host operation/Generation, performs bounded explicit KDC acquisition and an actual mutual NN GSSAPI/auth-conf handshake with admitted metadata, then closes/joins its work. No directory/listing or DN/body read is part of Connection Check. Return an explicitly typed authentication/protection proof and separate operation failure, never a generic ready claim for the cluster; root-list permission cannot prevent mounting an allowed descendant.

An explicit Mounted Root Check resolves only its committed path, confirms directory kind and attempts one bounded immediate-child listing page under the exact Revision. It proves that limited observation/list operation at that time; it does not prove full traversal, all-file permission, closure, Parquet readability or DN compatibility. Mount/open/browse is explicit access; startup and selecting a saved Connection are not. One path remains owned by one Window under existing focus/new-Window rules; close/forget releases discovery while retained Tabs remain independent.

Apply ADR-0226's literal absolute path containment, 4096-byte/depth-128/component-255 ceilings and symlink/reserved-namespace refusal. Its discovery policy owns 4096-status native batches, at-most-500 public pages, funded retained remainder, one-consumption cursors and all traversal/cache/count/byte/deadline ceilings. Partial coverage is labelled; a directory is never a SQL table.

## Recognition, activation and recovery — pending

Use selected declarations for `.parquet`/`.pq` extension hints; do not probe DN bytes in Host discovery. An eligible, admitted producer must actually verify its format during authoritative Open. Add a generic explicit **Open As** intent for an opaque regular-file Entry, including an extensionless one. Native code validates Root/generation/Entry, selected producer, standalone shape and protocol applicability; a renderer-supplied path or hint grants no authority. Existing candidate-only activation does not implement this intent. Versioned protocol applicability must derive from described and admitted native source capabilities, so a current local/S3-only adapter cannot become HDFS-capable merely because it declares `remote`.

Before ordinary focus-or-open reuses a retained Session, obtain a fresh bounded native Activation Observation under the Root's exact Access Lease and compare its actual witness to the original Session witness, requiring the same Connection Revision and original Binding as well as content. Equal content under different access configuration cannot retarget or reuse the old Session. Its full block vector stays native; the WebView receives only opaque correlation/projection. A mismatch never focuses old evidence as current; authoritative Open obtains its own binding. Focusing an already-open Tab merely displays retained evidence and causes no activation/network read. Opening latest is explicit and cannot adopt mutable Connection settings for an old Session.

| Condition | Presentation and recovery |
| --- | --- |
| Missing/locked credential | Preserve settings; offer native import/unlock. No fallback. |
| Expired Generation or KDC/endpoint timeout | Fail bounded work; explicit retry creates fresh same-Revision authorization. No mid-Job refresh. |
| Permission refusal | Show a sanitized operation-scoped failure; allow an explicitly configured descendant, never infer access to all descendants. |
| Unsupported cohort/protection/path or over-limit | Explain the precise unsupported requirement; no downgrade or truncated-success substitute. |
| Revoked/deleted authority | Fence new work/late output and reconcile cleanup; retain delivered evidence. |
| Observed drift/confirmed loss | Disable retained revision's Live Source Reads; explicit latest creates a new observation/Session. Timeout/credential failure alone is not drift. |
| Worker loss | Follow epoch/reap rules; retained delivered Runs remain separate; retry never silently replays old work. |

Extend the existing inline Connections flow with a protocol choice, bounded DN row editor, native credential action and protocol-specific mounted-path form. Rust owns generated wire types and validators; static copy uses i18n. Require keyboard/focus, system/light/dark and minimum-window checks plus actual native credential/check/list/Open tests. A throwaway interaction prototype is useful only if the bounded mapping editor proves unclear; a Browser Mock never qualifies HDFS integration.

Mounted Root Specification and Mount ID denote typed remote scopes, and Activation Observation uses the source protocol’s actual native witness. The HTTP Transport Security Policy remains scoped to S3; HDFS uses its distinct fixed protection preset.

## Historical source basis and remaining gaps

The following list records the historical source at
`da5a1cb68a4666b5a332293837ec455d6a6ffc75`. Its S3-only settings/line references
are not the current implementation. Current V6/V5 storage and guards live in
`application_settings.rs`, `hdfs_settings.rs`, `connection_registry.rs` and the
native Connection/remote adapters; the inline UI displays saved HDFS metadata
without enabling access. Native keytab/check/list/Open and activation remain
unfinished, and this document adds no native acceptance evidence.

- `crates/prisena-core/src/application_settings.rs:32,745–823`: then-current V5/V4 versions, strict S3-only durable variants and limits.
- `crates/prisena-core/src/connection_registry.rs:96–155,1300–1327`: safe projections and `LocalConstructionOnly`; original-Binding/lifecycle rules in the S3 guide's credentials section.
- `src-tauri/src/macos_credential_sheet.rs:1–110`: native-only AWS sheet, requiring a new bounded keytab importer.
- `src/components/connections/ConnectionsSidebar.tsx:613–763`: existing inline S3 forms.
- `src/api/nativeInspectorApi.ts:1059–1128`: candidate-only producer selection and current Session liveness shortcut, requiring explicit Open As and fresh witness validation.
- `docs/PLUGINS.md` Recognition section and `crates/prisena-format-plugin-host/src/recognition.rs:80–105`: declaration-owned extensions and current S3-only remote recognition.
- `docs/HDFS_REMOTE_READING.md`: selected source, path, endpoint, listing, counter, failure and publication contract; ADR-0224/0225 retain credential/protection authority.
