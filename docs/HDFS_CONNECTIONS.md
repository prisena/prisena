# HDFS Connections, mounts and activation

## Connections on the remote development selection

With `build-configs/loopback-development.json`, open **Connections** from the
Activity Bar. Create an HDFS Connection with a display name, a SIMPLE user name
and an explicit NameNode host and port. **Advanced HDFS settings** holds the
minimum protection and address choices, the optional DataNode allowlist and
endpoint overrides. Choose **Add Path** to save an absolute HDFS directory
on that Connection. The Connections panel can edit and delete either record.
Saving, loading and recovering settings perform no remote I/O.

## Check and browse HDFS

**Check Connection** contacts the configured NameNode through a separate
Storage Session. The result shows the observed authentication and protection.
A SIMPLE NameNode reports no protection and carries an **Unencrypted link**
warning. A Check observes the NameNode. The DataNode is shown as unobserved.
If the link falls below the configured minimum, the Check shows the observed
protection and refuses the candidate. Other refusals and cancellation also
retain the current session. A successful Check replaces it and allows work on
the old session to drain. Each Connection allows four Check sign-ins in a
rolling 60-second window.

**Check Path** verifies the saved directory and reads one listing response
under the listing envelope. Its result applies to that settings revision.
**Open in This Window** replaces the window's Explorer Root with the mounted
directory. Use **Connect** to list it, then expand and refresh directories
explicitly. Explorer shows NameNode-reported coverage and
limits each traversal to 10,000 inspected and 5,000 visible entries. A minimum
protection refusal pauses browsing with `TrustChanged`. A NameNode that requires
Kerberos pauses browsing with `Unauthorized`. HDFS file opening is tracked in
[#1089](https://github.com/prisena/prisena/issues/1089).

An access edit durably saves a new Connection Revision. Explorer retains the
old rows until a browsing gesture binds the Root to the new Revision. A
NameNode call already in flight can finish on the old session under its
original deadline. Editing a mounted path assigns its directory a new Root ID
and keeps the saved Mount ID. Forgetting the active mounted path removes it
from Explorer. Deleting a Connection revokes its sessions, including earlier
revisions that are draining.

## Configuration and durable identity

[HDFS V2 fields and bounds](ARCHITECTURE.md#hdfs-connection-configuration-v2)
are shared with the stock-cluster Driver. The development editor creates
SIMPLE Connections with one NameNode. The local settings reader can retain
Kerberos and multiple NameNodes from valid V2 records. Those combinations
remain unavailable in this selection.

Saved V1 HDFS Connections show **Update required**. Open **Update to HDFS V2**,
confirm the NameNode and enter a SIMPLE user. The explicit save keeps the
Connection ID and creates a new Revision and anonymous Binding. Existing
Mount IDs and literal paths are kept. Their settings can be edited under the
new Revision after the commit. A change to V2 access settings creates a new
Revision. Renaming keeps the current Revision. The V1 protection preset and
controlled DataNode mappings stay in the V1 record until it is replaced.
S3, SFTP and FTPS records and their saved paths remain visible. Their
protocol-specific setup returns with their Drivers.

**Compatibility across builds.** The local document uses schema 9 while any
V2 Connection exists. Earlier Prisena builds preserve a schema 9 document,
report it as unsupported and refuse every local Job with
`localSettingsUnavailable`. Development builds on different branches share the
production settings directory on the same account. The next durable deletion
of the last V2 record writes schema 8. The portable V7 exchange carries legacy
records. Exporting a document with any V2 Connection requires a newer portable
version.
[Application Settings](APPLICATION_SETTINGS.md#local-document-and-storage)

## Paused implementation

The rest of this page records the earlier `remote-storage-development` branch.
The current direction comes from [ADR-0297](decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
[ADR-0298](decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)
and [ADR-0299](decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md).

NN application responses use [ADR-0250](decisions/0250-bound-namenode-application-receive-records.md)'s fixed 1 MiB receive profile, advertised before use and prepaid from the original account. DN and handshake/send bounds and all total budgets remain unchanged; the [NN source record](research/hdfs-nn-application-receive-profile-20261102.md) separates component evidence from paired native qualification.

**HDFS configuration/path editing, native keytab/vault input and opt-in
Connection Check, Mounted Root Check and manual browsing are implemented on the opt-in path; full native acceptance remains pending.** Local V6 and
portable V5 preserve explicit HDFS configuration beside S3. Restored/imported
HDFS entries project `unchecked`. Create or Edit Access submits only non-secret
configuration and opens the owner-window native keytab flow; every edit requires
a fresh import/Binding/Revision. Mount create/edit writes the literal configured
path without access. With `PRISENA_STORAGE_BROWSER=1`, an explicit Connection
Check acquires Host credentials and checks NN mutual GSS/auth-conf. Without
explicit protocol opt-in, Check remains refused before credential input. WP-L
retires the old Explorer fallback and preserves this boundary. HD-6 adds typed Root Check and
explicit/manual browsing; application Parquet Open/Preview/SQL remain disabled.

The [2026-11-02 scoped native record](research/hdfs-connection-check-native-verification-20261102.md)
observes positive import, Check, restart/replacement and authentication-pause
recovery on the user's explicitly confirmed public Default key mode, with its
weak-protection warning visible. It also records the appearance/settings
Revision fix, its native recheck, and the legacy refusal/quiet-window comparison.
The separate [Master password record](research/hdfs-connection-check-master-native-verification-20261102.md)
observes import, lock/cancel/unlock, restart, server-side refusals and explicit
recovery, and the 12-per-minute Connection Check budget at `2d5e68a9`.
The full vault and presentation matrices remain pending; these records do not
complete C1/WP-H2 or qualify HD-6 browsing or Reader access.

[ADR-0227](decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)
owns the selected configuration/access contract; [ADR-0232](decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)
selects pure Rust client/authentication. ADR-0224/0225/0226 retain credential,
protection and source authority. The separate per-Job role in
[HDFS Reader](HDFS_READER.md) remains a qualification gate. The remaining access
flows below distinguish implemented input/settings, Checks and opt-in browsing
from pending native qualification and reading. The [implementation plan](HDFS_IMPLEMENTATION_PLAN.md)
owns progress and role-specific native acceptance.

The [settings verification record](research/hdfs-settings-migration-verification-20261028.md)
binds the V6/V5 migration, native persisted display/restart and local Parquet
regression to their actual source and App/Worker pair. It enables no HDFS access.
The [native input verification record](research/hdfs-native-keytab-editor-verification-20261028.md)
records passing automated checks, actual canceled vault setup and presentation
observations. Positive native import/replacement/vault-read/restart acceptance
was pending at that checkpoint; the scoped Default key observations above are
later evidence; the separate Master record above adds its own finite cohort. On 2026-10-29
the owner explicitly requested formal integration
of the completed source increments, including this input slice. The
[formal integration record](research/hdfs-foundation-formal-integration-20261029.md)
records all ten source PRs merged into main at `ce4297de`, the native HDFS form
display and the local Parquet/SQL regression. This later authorization supersedes
the earlier requirement to retain a Draft PR; positive native keytab/vault
acceptance was unrun at that historical source. HDFS
Check/browse/Open/Preview/SQL were disabled; HD-3 now connects the opt-in Check.

The internal Host acquisition composition now retains original
Connection/Binding/Revision and native vault-read holds through the actual
blocking read, with a fixed-capacity supervisor and aggregate-paid controller.
HD-3 connects it only to an explicit opt-in Connection Check. Under [ADR-0245](decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
D-H2 its process qualification is finite: `DriverTaskQualification::selected`
binds the build-time pins, the measured Layouts and the Host's closed
current-thread `HdfsHostRuntime` (no caller-supplied builder or callback), the
ledger-baseline tests are unit tests, and the residual risks are written in
[HDFS accounting](HDFS_ACCOUNTING.md). The first eligible Check lazily starts
the one process driver on a dedicated thread, continuously driving the closed
runtime. Before native unlock, a Check waiter reserves one of the original
aggregate's 32 queue slots and the Rust future/request byte quote, before
boxing/polling the future; it retains payment through unlock, runtime startup
and registry queueing, until the synchronous handoff to operation admission.
Routing borrows the registry configuration rather than cloning it across an
unlock wait. After unlock, the original Window and Revision are checked again
and the separate 15 s network operation starts. Window close cancels its original work; terminal process exit stops
admission and actually joins the driver and thread, retaining ownership through
vault drain. Additional Rust routing owners are aggregate-paid; OS thread and
runtime internals remain D-H2's accounting/RSS residual. A Check's native reply
retains a separate original operation payment for its DTO through Tauri
serialization; the payment never enters the wire. Bounded DNS, Root
composition is supplied by HD-6; native qualification remains a separate gate.

HD-5 supplies the browsing Runtime, connected by HD-6: Check and discovery share the private native
vault/NN-only AS/TGS path and its sole budget debit/record. Browsing reads the
Host snapshot, refuses AuthPaused before vault IO and waits to the original
`retry_at` for an unproven in-flight acquisition, with an earlier settlement
notification and the waiter's own deadline. HD-6 shares the continuously driven
closed runtime and joins discovery work before teardown; numeric endpoints
remain required until HD-9.
Native credential and application acceptance remain required.
See [the source verification record](research/hdfs-host-owned-acquisition-verification-20261029.md).

## Historical configuration and durable identity

The current `ConnectionAccessV1` stores `access.protocol` and `access.config`;
`MountedRootScopeV1` similarly stores `root.protocol` and `root.config`.
`HdfsConnectionSettingsV1` validates through the pure `HdfsConnectionConfigV1`
leaf, and `HdfsMountedRootSettingsV1` through `HdfsMountedRootV1`. S3 retains its
own fields in its own variant. HDFS is a source protocol, not a Format Plugin.
The settings layer refuses a Mount/Connection protocol mismatch and an access
edit that changes an existing Connection's protocol. Explicit Rust-owned
`CreateHdfsConnection` / `ReplaceHdfsConnectionAccess` and HDFS mount intents
now support the inline editor; S3 intents retain their own semantics. Forms
freeze their document/Connection revisions and identities with the draft. A
changed basis disables inputs/save, preserves the draft and asks for explicit
close/reopen; submissions never combine old fields with newer live expectations.

The HDFS variant contains one explicit realm, an explicit client principal
(confirmed by native keytab import), 1–8 TCP KDC endpoints, one NN
endpoint with its exact service principal, and 1–64 DN mappings. Each mapping
associates the advertised endpoint with an explicit GSS connect endpoint/SPN.
Duplicate advertised endpoints and contradictory service associations are
refused; explicitly shared services are allowed. All principals belong to the
configured realm. No nameservice/defaultFS/HA, referral/SRV, `_HOST` instance
template, reverse lookup, implicit canonicalization or principal derivation is
admitted. The readonly preset is `aes256Sha2GssapiPrivacyV1`; it is configuration,
not evidence that a peer negotiated that policy or runs the controlled cohort.

Endpoints have explicit ports 1–65535 and an ASCII DNS host or numeric IP literal, at most 255 bytes; no URL userinfo, path, query, fragment or wildcard. Realm is 1–255 ASCII bytes. Require fully qualified, canonical principal text, at most 1024 UTF-8 bytes, without NUL/control; parsing must not silently change its service, instance or realm. Host-only bounded forward resolution freezes numeric endpoint/service associations for each Generation, including KDC access; readers perform no ambient resolution. This is logical authority, not a claim of per-address OS denial. Preserve typed spelling for display and reject ambiguous or oversized input before network work. ADR-0245 D-H6 fixes the resolution bounds and D-H7 the KDC order ([below](#kdc-budget-failover-and-host-names--decided-2026-10-31)).

Use one read-only, versioned protection preset identifying ADR-0225's actual 20-only standard GSSAPI/auth-conf policy. Show that the qualified controlled Hadoop 3.5.0 DN cohort is required. A user checkbox or successful authentication does not attest a remote binary, token-key policy or full deployment cohort. No cleartext, legacy, automatic compatibility or advanced arbitrary Kerberos configuration option is provided. A deployment needs an operator-installed controlled Hadoop 3.5.0 DataNode cohort, whose restart and rolling upgrade are not qualified (ADR-0245 D-H14; [Controlled DataNode](HDFS_CONTROLLED_DATANODE.md)).

Reuse application-registry ownership, settings OCC, native-generated IDs, atomic mirrors, indeterminate-commit refusal, staging/compensation, deferred vault cleanup and deletion tombstones. Access edits—including realm, KDC, NN/DN endpoint/SPN mapping, protection, client principal or Binding—create a Connection Revision and rebuild bound discovery Roots unchecked. Rename/order changes remain presentation-only. Existing Sessions retain their original Revision, Binding, mount relationship and source witness. A mount-path edit preserves Mount ID but replaces process-local Roots/generations/Entries/cursors across owning Windows; it never retargets a Session.

**Browser rebinding after an edit — implemented on the opt-in path; native qualification pending.** The owner selected the recommended rule for decision gate D4 of the [storage browser execution plan](research/storage-browser-execution-plan-20261029.md#2-决策门), in one correctable choice covering D1–D8; S3 and HDFS share it. When the user has activated a Root in this process, an access or Mount edit retires that Root's old browse generation: no new slice starts, old Entries and cursors are refused, and in-flight work finishes under its original cleanup rules. The rebuilt unchecked Root enters `Rebinding(AwaitingActivation)`. It keeps the old projection, labelled as configuration changed, and makes no KDC or NN access until the next browse gesture within that Root activates the new generation through fresh native authorization ([design §5](research/storage-browser-complete-design-20261029.md#registry变化到browser-root的明确迁移)). Rebinding never moves a Session or Run to the new Revision and is separate from explicit revocation; forgetting or deleting the Mount ends its observation instead. WP7 and HD-6 implement this rule. HD-6 also synchronously fences each actual Mount scope change, including A→B→A; successful display-name or unrelated appearance edits do not change that scope. Native qualification remains separately recorded.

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

## Native credential input — implemented, scoped native evidence recorded

`vaultStatic` now stores a distinct PSHK version 1 envelope: a 13-byte header,
canonical client principal (1–1024 UTF-8 bytes) and complete admitted keytab
(2–46080 bytes). The maximum envelope is 47117 bytes, below the unchanged
64 KiB payload limit. AWS PSKC v1/v2 and the 2 KiB metadata ceiling remain
unchanged. The native flow confirms the complete selectable/scrollable client
principal and opens a same-owner file picker. Raw bytes and encoded copies use
zeroizing owners; the selected path never reaches the WebView. These are source
properties, not claims of native interaction, cancellation or byte-erasure
acceptance. The two records linked above cover their listed native actions;
unlisted vault and input failure scenarios remain unqualified.

Import failures use fixed safe categories for an unreadable file, unsupported
file kind or size, a file changed during import, or rejected keytab admission.
The inline recovery message states the relevant requirement without returning
the selected path, principal, key material or provider error chain.

The implementation preserves the selected contract: Native import selects a regular no-follow file, bounds the read and complete versioned secret envelope within the vault's existing 64 KiB payload and 2 KiB metadata ceilings (encoding overhead cannot increase the raw allowance), and confirms one explicit client principal actually present with the admitted key role/length. The configured client must match the committed native Binding metadata before acquisition; imported or renderer-supplied metadata alone grants no authorization. The native operation stages an owned copy, not a live file binding. Reject an unsupported or wrong-principal file without selecting another entry.

No keytab bytes, import path, password, cache locator or runtime service credentials enter WebView DTOs, settings, export, logs or retained evidence. Return only bounded safe committed principal/source status. Replacement uses a new Binding/Revision with existing OCC and cleanup; stale/canceled native sheets cannot commit. Preserve visible vault protection warnings. Vault lock stops later acquisition while already-issued valid work follows the accepted lifecycle. No default cache, environment/profile, password or silent refresh fallback is offered.

<a id="mount-configuration-and-opt-in-connection-check-implemented-discovery-pending"></a>

## Mount configuration, Checks and opt-in manual browsing

Save validates configuration and, for HDFS access create/replace, requires a native credential transaction; it does not run a network Check. HDFS mount create/update validates a literal path and writes settings without acquiring credentials or performing network I/O. HD-6 implements Mounted Root Check and manual browsing on the opt-in path; native qualification remains pending. Keep S3's existing `localConstructionOnly` proof separate. An explicit opt-in HDFS Connection Check acquires a fresh Host operation/Generation, performs bounded explicit KDC acquisition and an actual mutual NN GSSAPI/auth-conf handshake with admitted metadata, then closes its transport and drains original vault work before publication. No directory/listing or DN/body read is part of Connection Check. Its Rust-owned `HdfsConnectionCheckResponse` echoes the Connection and Revision, elapsed and observed times, and either HD-1's fixed failure class/reason or non-secret protocol facts: the answering KDC's one-based configured ordinal, realm, client, NN SPN, actual protection-key enctype/length, acceptor-subkey presence, selected auth-conf, verified AP-REP and ticket expiry. Acceptor subkeys are optional as clarified by the research note's 2026-11-01 T-N1 erratum; actual protection still requires enctype 20 and 32 bytes. The UI labels this as an observation of NN authentication/protection only, never cluster readiness. Check status is process-local and supplies no credential or source authority.

The opt-in Mounted Root Check resolves only its committed path, confirms directory kind with basic `getFileInfo` (the Host-only call of ADR-0245 D-H3) and attempts one bounded immediate-child listing page under the exact Revision. It proves that limited observation/list operation at that time; it does not prove full traversal, all-file permission, closure, Parquet readability or DN compatibility. Root Check and Open Root retain the original native Mount scope from before any vault-unlock wait; an intervening path edit, including changing it away and back, refuses before keytab acquisition or KDC/NN activity. Historical Root Check presentation also expires on newer Connection registry change events even when refreshes skip an intermediate path. Mount/open/browse is explicit access; startup and selecting a saved Connection are not. One path remains owned by one Window under existing focus/new-Window rules; close/forget releases discovery while retained Tabs remain independent.

After a directory reaches its coverage limit, a native explicit Refresh can
start another original-Binding Slice through CR-6's preserved retry origin.
Each such Slice acquires fresh credentials and starts with an empty NN listing
marker. Retained browsing position is unchanged; cached interest and automatic
work do not receive this privilege. The
[behavior verification](research/hdfs-explicit-refresh-origin-verification-20261103.md)
keeps application/Driver tests separate from paired native acceptance.

Apply ADR-0226's literal absolute path containment, 4096-byte/depth-128/component-255 ceilings and symlink/reserved-namespace refusal. Its discovery policy owns 4096-status native batches, at-most-500 public pages, funded retained remainder, one-consumption cursors and all traversal/cache/count/byte/deadline ceilings; the storage browser uses it under the [browser discovery requirements](HDFS_REMOTE_READING.md#storage-browser-discovery--pending). Partial coverage is labelled; a directory is never a SQL table.

**Legacy and opt-in paths (ADR-0245 D-H11).** HDFS Connections and Mounts remain savable and editable, with native keytab import. HD-3 enables Connection Check and HD-6 adds Root Check/Open Root under `PRISENA_STORAGE_BROWSER=1`; its scoped native records are linked above, while full acceptance remains pending. Legacy Check retains `unsupportedConnectionProtocol`, forced unchecked presentation and a disabled Check button. In opt-in mode the button is enabled and a current-Revision result is displayed; `AuthPaused` shows account-lockout risk, the once-per-60 s explicit Check limit and the Host's next allowed time, with no automatic retry. Legacy Root opening and Root Check remain refused. Opt-in browsing is `ExplicitAndManualOnly`, uses fresh credentials per Slice and displays NameNode-reported coverage. Files expose no Open or Open Copy action; HD-15 owns file activation. HD-6's native qualification remains open; the role-specific Stage C1 acceptance remains D-H1's gate. Browser Mock specimens at `?storageBrowser=mock&hdfsCheck=success|authPaused|dnsNotImplemented|enctypePolicy` exercise presentation only.

## KDC budget, failover and host names — decided 2026-10-31

[ADR-0245](decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) D-H5 to D-H7, decided under the owner's 2026-10-31 delegation, set how the Host acquires Kerberos credentials for every HDFS operation. HD-1 implemented the budget, `AuthPaused` and KDC failover in the Host acquisition layer; HD-3 now calls them from opt-in Connection Check (HD-5 supplies its internal browsing Runtime; HD-6 connects it to the application). HD-7 adds calibration after WP-H2's native acceptance; optional HD-9 adds host-name resolution, which is not implemented. The Host now uses that acquisition path for opt-in Connection/Root Checks and manual browsing: it tries the configured KDCs in order (D-H7), refuses a host-name KDC or NameNode endpoint with `DnsNotImplemented`, and allows at most 73 KDC exchanges within its 15 s deadline.

**One budget per Binding (D-H5).** The budget lives in the Host acquisition layer (`hdfs_access`) and covers every HDFS operation: Connection Check, Mounted Root Check, browsing slices, Activation and preparation observations, and reading-Job preparation. The browser scheduler queries it instead of debiting acquisitions itself; request rate and fairness keep the scheduler's existing `admit_rate` path with `authentication=false`, as SFTP does. Per Binding and 60 s window: at most 12 foreground (`ForegroundDirect`) acquisitions and at most 1 automatic acquisition, counted within the 12; background work never takes the last one. Until a Binding records a success in the current window, at most one acquisition is in flight; the snapshot reports `retry_at` at that acquisition's deadline. Native browsing
queues before vault/channel admission and wakes as soon as it settles: success
admits the next acquisition, authentication refusal ends waiters with AuthPaused,
and the waiter's own deadline reports Deadline rather than Authorization. A
private preparation hold also covers the interval before debit; it spends no
attempt. An acquisition cancelled after its complete preauthentication request was sent keeps the slot until its original deadline (at most 15 s), so at most one possibly failed preauthentication per 15 s goes unrecorded (D8, adopted under the owner's 2026-10-31 delegation and revisable by measurement). The scheduler gets a read-only snapshot; only the acquisition path debits and records. For HDFS these decided values replace D8's generic 4 acquisitions per Binding per 60 s; SFTP and FTPS keep their own connection-attempt budgets, and 4 per minute stays the fallback if native acceptance meets KDC-side alerts. Today the browser core would debit one acquisition per HDFS slice against that generic budget (the implemented D8 value, adopted 2026-10-31 and revisable by measurement), but no HDFS slice runs outside tests.

| Failure class | Examples | Effect |
| --- | --- | --- |
| Authentication | PREAUTH_FAILED, C_PRINCIPAL_UNKNOWN, CLIENT_REVOKED, KEY_EXPIRED; an AS-REP that does not decrypt with the configured key | The Binding enters `AuthPaused`: no automatic attempt and no acquisition from browsing gestures, only an explicit Connection Check at most once per 60 s. Success or a new keytab (a new Binding) clears it. |
| Environment or policy | KRB_AP_ERR_SKEW, ETYPE_NOSUPP, an enctype other than 20 | Automatic attempts pause; explicit attempts still count against the budget. |
| Network | Connection failure or timeout, EOF before any byte | Switch KDCs (D-H7), then back off exponentially from the floor: min(floor × 2^(n−1), max(floor, 30 min)), as in ADR-0240 item 10. |

Calibration follows in HD-7: `BudgetedWhileActivated` with floors of 300 s for visible and 900 s for expanded directories, no background-class calibration, a budgeted recheck every 900 s after a permission pause, and the HDFS Driver's automatic interval corrected to this budget. That Driver currently derives its automatic spacing from the 1 s request window (1 s ÷ 4 = 250 ms), a defect HD-7 fixes; it has no effect while no HDFS Driver runs outside tests.

Native NN protection, wrong-credential, revocation and network errors keep their
exact per-Slice categories. They do not feed the synthetic Binding pause/backoff
or consume jitter entropy: D-H5's Binding state is controlled by KDC outcomes,
with no automatic native browsing under current D3. Directory permission pause
remains separate. Host/KDC clocks map to Protocol or OperationExpired; unsupported
protection/key configuration maps to UnsupportedPath or CredentialUnavailable,
not a claim that trust changed. The Runtime constructor preserves native
`DnsNotImplemented` for HD-6's numeric-only explanation; the frozen Browser
contract uses UnsupportedPath, not EndpointUnavailable, and gains no enum here.

**KDC order (D-H7).** The Host tries the configured KDCs in order and moves to the next only after a connection failure, a connection timeout or an EOF before any byte. Once any KDC reply arrives, KRB-ERROR or AS/TGS-REP, it does not switch. All attempts stay within the operation's deadline and its 73-exchange limit, and the native Check result records which KDC answered (`answered_kdc_endpoint_ordinal()`, a one-based configured ordinal; HD-3 carries it through its generated wire and UI).

**Host names (D-H6).** The Host resolves configured names with the standard library's `getaddrinfo` (`ToSocketAddrs`) on an application-wide pool of 2 blocking threads. Each query's deadline is min(5 s, the operation's remaining time); a full pool refuses with `EndpointUnavailable`; a stuck query keeps its slot and payment, counted as quarantined, until its thread returns. At most 8 addresses per name are frozen for the operation or Generation, and the next is tried only after a connection failure. The Reader does no DNS and accepts only Host-frozen numeric tuples. No dependency is added. HD-9 does not block WP-H2; until it lands, the UI states that only numeric addresses are supported. Settings already accept and keep DNS spellings; only network operations refuse them.

**Disclosure.** Once Check and browsing are enabled, each Check and each browsing slice sends one AS-REQ that KDC operators can observe, and the NameNode audit log records the principal's `getfileinfo` and `listStatus` calls; on the HD-8 fixture, Hadoop 3.5.0 logs basic `getFileInfo` as `cmd=getfileinfo` and `getListing` as `cmd=listStatus`. With HD-9, Host name resolution exposes cluster host names to the system resolver.

## Recognition, activation and recovery — pending

Use selected declarations for `.parquet`/`.pq` extension hints; do not probe DN bytes in Host discovery. An eligible, admitted producer must actually verify its format during authoritative Open. Add a generic explicit **Open As** intent for an opaque regular-file Entry, including an extensionless one. Native code validates Root/generation/Entry, selected producer, standalone shape and protocol applicability; a renderer-supplied path or hint grants no authority. Existing candidate-only activation does not implement this intent. Versioned protocol applicability must derive from described and admitted native source capabilities, so a current local/S3-only adapter cannot become HDFS-capable merely because it declares `remote`.

Before ordinary focus-or-open reuses a retained Session, obtain a fresh bounded native Activation Observation under the Root's exact Access Lease and compare its actual witness to the original Session witness, requiring the same Connection Revision and original Binding as well as content. Equal content under different access configuration cannot retarget or reuse the old Session. Its full block vector stays native; the WebView receives only opaque correlation/projection. A mismatch never focuses old evidence as current; authoritative Open obtains its own binding. Focusing an already-open Tab merely displays retained evidence and causes no activation/network read. Opening latest is explicit and cannot adopt mutable Connection settings for an old Session.

| Condition | Presentation and recovery |
| --- | --- |
| Missing/locked credential | Preserve settings; offer native import/unlock. No fallback. |
| Expired Generation or KDC/endpoint timeout | Fail bounded work; explicit retry creates fresh same-Revision authorization. No mid-Job refresh. |
| Authentication refusal | Under ADR-0245 D-H5 (implemented by HD-1 and reached by the opt-in Check in HD-3) the Binding enters `AuthPaused`; show the lockout risk and the once-per-60 s Check limit. A successful Check or a new keytab (new Binding) clears it. |
| Permission refusal | Show a sanitized operation-scoped failure; allow an explicitly configured descendant, never infer access to all descendants. |
| Unsupported cohort/protection/path or over-limit | Explain the precise unsupported requirement; no downgrade or truncated-success substitute. |
| Revoked/deleted authority | Fence new work/late output and reconcile cleanup; retain delivered evidence. |
| Observed drift/confirmed loss | Disable retained revision's Live Source Reads; explicit latest creates a new observation/Session. Timeout/credential failure alone is not drift. |
| Worker loss | Follow epoch/reap rules; retained delivered Runs remain separate; retry never silently replays old work. |

**Automatic browser discovery — decided 2026-10-29, not implemented.** The owner, who is also the HDFS owner, selected the recommended rule for decision gate D3 ([design §5](research/storage-browser-complete-design-20261029.md#5-观察操作和协议会话分开)) in the same choice as D4. A user's activation of a Root consents to new, budgeted discovery operations for its observed scope. Each acquires fresh authorization from the original Binding; it is a new operation, not a retry, so failed work still follows the explicit retry above. KDC unreachability or timeout backs off like other network failures. Preauthentication failure, key-version mismatch or an unknown principal pauses automatic discovery for that Binding with no further automatic attempt, since repeated failures may trigger account lockout (inferred, unverified). An NN permission refusal pauses automatic discovery of that scope and keeps its stale projection. Each Binding has a KDC acquisition budget that bounds automatic acquisitions; ADR-0245 D-H5 selects its values and the calibration cadence and extends the authentication pause to browsing gestures ([KDC budget](#kdc-budget-failover-and-host-names--decided-2026-10-31)). HD-7 enables automatic discovery with them after [WP-H2](research/storage-browser-execution-plan-20261029.md#4-工作包卡片) passes native acceptance; until then HDFS browsing, once enabled, performs only explicit operations and manual refresh.

Under the browser contract, also pending implementation, a WebView document reload retires that document's browser leases and is not restoration ([design §9](research/storage-browser-complete-design-20261029.md#9-ipc-交付与慢前端)). A Root the user activated earlier in this process stays activated, and the replacement document may observe it again as continued user-started browsing under the rule above. A Root restored only from settings or import stays unchecked (the browser's `NotActivated`); neither a reload nor a registry event acquires credentials or contacts the KDC or NN for it.

Extend the existing inline Connections flow with a protocol choice, bounded DN row editor, native credential action and protocol-specific mounted-path form. Rust owns generated wire types and validators; static copy uses i18n. Require keyboard/focus, system/light/dark and minimum-window checks plus actual native credential/check/list/Open tests. A throwaway interaction prototype is useful only if the bounded mapping editor proves unclear; a Browser Mock never qualifies HDFS integration.

Mounted Root Specification and Mount ID denote typed remote scopes, and Activation Observation uses the source protocol’s actual native witness. The HTTP Transport Security Policy remains scoped to S3; HDFS uses its distinct fixed protection preset.

## Historical source basis and remaining gaps

The following list records the historical source at
`da5a1cb68a4666b5a332293837ec455d6a6ffc75`. Its S3-only settings/line references
are not the current implementation. Current V6/V5 storage and guards live in
`application_settings.rs`, `hdfs_settings.rs`, `connection_registry.rs` and the
native Connection/remote adapters; the inline UI edits non-secret HDFS configuration and mounted paths. Native
keytab/vault input, Checks and opt-in manual browsing are implemented. The scoped
native records above cover HD-3 only; HD-6 native qualification, file Open and
activation witnesses remain unfinished. This document itself adds no native acceptance evidence.

- `crates/prisena-core/src/application_settings.rs:32,745–823`: then-current V5/V4 versions, strict S3-only durable variants and limits.
- `crates/prisena-core/src/connection_registry.rs:96–155,1300–1327`: safe projections and `LocalConstructionOnly`; original-Binding/lifecycle rules in the S3 guide's credentials section.
- `src-tauri/src/macos_hdfs_keytab_picker.rs`: implemented native-only principal confirmation and bounded keytab import; the later scoped positive native observations are linked above.
- `src/components/connections/ConnectionsSidebar.tsx:613–763`: existing inline S3 forms.
- `src/api/nativeInspectorApi.ts:1059–1128`: candidate-only producer selection and current Session liveness shortcut, requiring explicit Open As and fresh witness validation.
- `docs/PLUGINS.md` Recognition section and `crates/prisena-format-plugin-host/src/recognition.rs:80–105`: declaration-owned extensions and current S3-only remote recognition.
- `docs/HDFS_REMOTE_READING.md`: selected source, path, endpoint, listing, counter, failure and publication contract; ADR-0224/0225 retain credential/protection authority.
