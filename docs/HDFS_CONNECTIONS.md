# HDFS Connections, mounts and activation

**Selected contract, not implemented or natively accepted.** [ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md) records this recommended contract under standing owner delegation; no literal human enum/field answer is invented. [ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md), [ADR-0225](decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md) and [ADR-0226](decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md) retain credential, protection and source authority. Current application Connections, native credential input and remote transport remain S3. Actual credential-holding process confinement remains the separate integration handoff; this guide adds no process role or network grant. The [implementation plan](HDFS_IMPLEMENTATION_PLAN.md) owns progress.

## Configuration and durable identity

Add a protocol-qualified Connection access union containing the existing S3 configuration and a distinct `HdfsConnectionConfigV1`; likewise add `HdfsMountedRootV1 { absolutePath }` beside the preserved S3 mount variant. HDFS is a source protocol, not a new Format Plugin. Never interpret an S3 endpoint, bucket, region, addressing or HTTP transport field as HDFS configuration. Switching protocol creates another Connection rather than converting existing mounts or retained Sessions.

The HDFS variant contains one explicit realm, the confirmed client principal, 1–8 explicit TCP KDC endpoints, one NN TCP endpoint and its exact service principal, and 1–64 explicit DN mappings. Each mapping associates one exact advertised endpoint with its permitted connection endpoint and exact service principal. Permit several mappings to share one service only when explicitly configured; reject duplicate advertised endpoints and contradictory associations. All principals belong to the configured realm in this first cohort. No nameservice alias, defaultFS, HA/federation/observer routing, referrals, SRV lookup, `_HOST`, reverse lookup, implicit canonicalization or principal derivation is admitted.

Endpoints have explicit ports 1–65535 and an ASCII DNS host or numeric IP literal, at most 255 bytes; no URL userinfo, path, query, fragment or wildcard. Realm is 1–255 ASCII bytes. Require fully qualified, canonical principal text, at most 1024 UTF-8 bytes, without NUL/control; parsing must not silently change its service, instance or realm. Host-only bounded forward resolution freezes numeric endpoint/service associations for each Generation, including KDC access; readers perform no ambient resolution. This is logical authority, not a claim of per-address OS denial. Preserve typed spelling for display and reject ambiguous or oversized input before network work.

Use one read-only, versioned protection preset identifying ADR-0225's actual 20-only standard GSSAPI/auth-conf policy. Show that the qualified controlled Hadoop 3.5.0 DN cohort is required. A user checkbox or successful authentication does not attest a remote binary, token-key policy or full deployment cohort. No cleartext, legacy, automatic compatibility or advanced arbitrary Kerberos configuration option is provided.

Reuse application-registry ownership, settings OCC, native-generated IDs, atomic mirrors, indeterminate-commit refusal, staging/compensation, deferred vault cleanup and deletion tombstones. Access edits—including realm, KDC, NN/DN endpoint/SPN mapping, protection, client principal or Binding—create a Connection Revision and rebuild bound discovery Roots unchecked. Rename/order changes remain presentation-only. Existing Sessions retain their original Revision, Binding, mount relationship and source witness. A mount-path edit preserves Mount ID but replaces process-local Roots/generations/Entries/cursors across owning Windows; it never retargets a Session.

From the current local V5/portable V4 baseline, target local V6 and portable V5 with explicit protocol variants. If another accepted change allocates a version first, advance further with an explicit migration rather than reusing that version; coordinate actual numbers at implementation. Migrate existing local V5/portable V4 S3 records without losing their fields, identities, preferences or cleanup obligations. New portable import mints local identities and requires credential re-entry, as today. Preserve existing registry/count/8 MiB document limits. Normal local restore preserves an existing valid vault Binding and does not force keytab re-entry. Portable import has no such local credential authority and requires native re-entry. Both decode/validate without remote I/O or login and leave configurations unchecked; missing/locked bindings stay visible. Do not persist ticket caches, runtime Generations, DNS results, checks or opaque discovery references.

## Native credential input

Keep `vaultStatic` with a strict versioned HDFS-keytab secret envelope and type-check it against the Connection protocol; preserve AWS envelope compatibility. Native import selects a regular no-follow file, bounds the read and complete versioned secret envelope within the vault's existing 64 KiB payload and 2 KiB metadata ceilings (encoding overhead cannot increase the raw allowance), and confirms one explicit client principal actually present with the admitted key role/length. The configured client must match the committed native Binding metadata before acquisition; imported or renderer-supplied metadata alone grants no authorization. The native operation stages an owned copy, not a live file binding. Reject an unsupported or wrong-principal file without selecting another entry.

No keytab bytes, import path, password, cache locator or runtime service credentials enter WebView DTOs, settings, export, logs or retained evidence. Return only bounded safe committed principal/source status. Replacement uses a new Binding/Revision with existing OCC and cleanup; stale/canceled native sheets cannot commit. Preserve visible vault protection warnings. Vault lock stops later acquisition while already-issued valid work follows the accepted lifecycle. No default cache, environment/profile, password or silent refresh fallback is offered.

## Checks, mounts and discovery

Save validates the configuration and completes any requested native credential transaction; successful network Check is not a prerequisite. Keep S3's existing `localConstructionOnly` proof separate. An explicit HDFS Connection Check acquires a fresh Host operation/Generation, performs bounded explicit KDC acquisition and an actual mutual NN GSSAPI/auth-conf handshake with admitted metadata, then closes/joins its work. No directory/listing or DN/body read is part of Connection Check. Return an explicitly typed authentication/protection proof and separate operation failure, never a generic ready claim for the cluster; root-list permission cannot prevent mounting an allowed descendant.

An explicit Mounted Root Check resolves only its committed path, confirms directory kind and attempts one bounded immediate-child listing page under the exact Revision. It proves that limited observation/list operation at that time; it does not prove full traversal, all-file permission, closure, Parquet readability or DN compatibility. Mount/open/browse is explicit access; startup and selecting a saved Connection are not. One path remains owned by one Window under existing focus/new-Window rules; close/forget releases discovery while retained Tabs remain independent.

Apply ADR-0226's literal absolute path containment, 4096-byte/depth-128/component-255 ceilings and symlink/reserved-namespace refusal. Its discovery policy owns 4096-status native batches, at-most-500 public pages, funded retained remainder, one-consumption cursors and all traversal/cache/count/byte/deadline ceilings. Partial coverage is labelled; a directory is never a SQL table.

## Recognition, activation and recovery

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

## Source basis and implementation gaps

These facts bind commit `da5a1cb68a4666b5a332293837ec455d6a6ffc75`; the listed application files are unchanged from the inspected prior HDFS baseline. They describe existing S3 behavior and missing HDFS work, not implemented future behavior.

- `crates/prisena-core/src/application_settings.rs:32,745–823`: current V5/V4 versions, strict S3-only durable variants and limits.
- `crates/prisena-core/src/connection_registry.rs:96–155,1300–1327`: safe projections and `LocalConstructionOnly`; original-Binding/lifecycle rules in the S3 guide's credentials section.
- `src-tauri/src/macos_credential_sheet.rs:1–110`: native-only AWS sheet, requiring a new bounded keytab importer.
- `src/components/connections/ConnectionsSidebar.tsx:613–763`: existing inline S3 forms.
- `src/api/nativeInspectorApi.ts:1059–1128`: candidate-only producer selection and current Session liveness shortcut, requiring explicit Open As and fresh witness validation.
- `docs/PLUGINS.md` Recognition section and `crates/prisena-format-plugin-host/src/recognition.rs:80–105`: declaration-owned extensions and current S3-only remote recognition.
- `docs/HDFS_REMOTE_READING.md`: selected source, path, endpoint, listing, counter, failure and publication contract; ADR-0224/0225 retain credential/protection authority.
