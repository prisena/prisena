# Credential vault

The remote development selection enables **Credential protection** in
Connections. The macOS Host owns one process-wide Vault under the
application settings directory, after acquiring the Settings owner. It checks
an existing Vault at startup before enabling Storage Sessions. A fresh profile
opens the private Vault directory on its first protection status read or
management request and retains the file ownership lock for its lifetime.
Vault work holds the Settings owner through each storage operation. Losing
that owner during settings recovery closes the Vault and its Storage Sessions.
Native AppKit sheets receive passwords and confirmations for the requesting
Workbench Window. The WebView sends an action and receives protection state,
mode and cleanup status. Old copies left by a protection change and pending
keytab revocations are reported separately. Successful and failed storage
mutations publish the current non-secret status so other open Connections
views can refresh.

Set up with a master password, which requires unlocking after restart or
manual lock. Lock closes idle connections and gates new Storage Session
operations. Admitted Jobs finish under their original authority.
Choosing the public default key requires a separate native
confirmation. The warning remains visible because any holder of the database
can decrypt it using that key. Management includes changing protection,
retrying old-copy cleanup and archiving the old encrypted database on reset.
The Vault keeps the existing format and staged replacement rules.
[ADR-0152](decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md) ·
[Storage contracts](../crates/prisena-credential-vault/README.md)

The approved source selection uses published `rusqlite =0.40.2` and the
immutable `prisena/rusqlite` patch at `c78cf9e6`. It builds SQLCipher 4.19.0
and OpenSSL 3.6.3 from their pinned sources. This restores protection controls
and local storage for the later credential entry and access stages.
[Source approval](https://github.com/prisena/prisena/issues/1092#issuecomment-7061787575) ·
[Local acceptance](LOCAL_ACCEPTANCE.md#credential-vault-development-smoke)

## HDFS keytabs

The Host validates the Kerberos save request before asking for Vault setup or
unlock. The invoking Workbench Window confirms the exact client and chooses
the keytab in a macOS file picker. The Host checks the complete file for that
principal and admits supported AES keys at its highest key version. It stores
an encrypted copy under a fresh Binding. The WebView receives configuration
and status.
Replacement and deletion revoke the previous Binding through committed Settings.
If the save prompted for an unlock, the Vault retries earlier cleanup after
the save attempt settles and publishes the final status to other Windows.
[HDFS Connections](HDFS_CONNECTIONS.md) ·
[Native acceptance](LOCAL_ACCEPTANCE.md#native-hdfs-keytab-import)

## S3 static credentials

The S3 Connection form accepts non-secret settings in the WebView. A
Workbench's native sheet collects the access key, secret access key, optional
session token and optional RFC 3339 expiry after the Settings intent is
validated. The Vault can read saved PSKC v1 records and writes the existing
PSKC v2 format. It stages a new Binding before the Settings commit and
retires a superseded row after both Settings mirrors release it.

Each S3 browsing operation borrows one credential from the exact saved
Binding and Revision. Session Lock fences fresh borrowing, and an issued
credential can serve its original operation until expiry or revocation.
A credential replacement or Connection deletion revokes the associated
Storage Sessions. The native sheet and Vault share the same owner and
publication fences as the other Connection actions.
[S3 browsing](STORAGE_BROWSER.md#s3-on-the-remote-development-selection)

> The protocol workflows and earlier acceptance sections below are historical
> records from `remote-storage-development`.

Prisena stores saved connection credentials in one local SQLCipher vault shared
by all application windows. The default is a user-chosen master password. Saving
credentials no longer depends on an Apple developer identity or Keychain
entitlements. Application signing, notarization and operating-system installation
trust remain separate concerns. The credential interface and current delivery
scope are macOS only.

ADR-0152 supersedes the earlier Keychain, environment-variable and AWS Profile
credential-storage choices. Historical Keychain acceptance failures do not
describe the new vault backend.

## HDFS native keytab input — implemented, scoped native evidence recorded

[ADR-0232](decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md) replaces the client/MIT implementation direction with pure Rust authentication. Native keytab/vault input, original Binding, Host-only acquisition and the service-only Reader policy below survive unchanged. The pure contract leaf enables no secret or network resolver; the native core uses the separate authentication leaf for strict keytab admission and HD-3 opt-in Connection Check.

Local V6 / portable V5 now preserves validated non-secret HDFS configuration.
Restoring a valid local Binding does not re-import its credential; portable
import creates fresh local identities and requires later native re-entry.
Restored HDFS remains unchecked. HD-3's explicit opt-in Connection Check uses
the Host HDFS acquisition path; it never enters AWS acquisition or S3 access.
HDFS create/replace now opens an owner-window
principal confirmation and file picker, then stages a distinct PSHK version 1
envelope in the existing vault transaction. It contains a 13-byte header, the
canonical configured principal (1–1024 UTF-8 bytes) and the complete keytab
(2–46080 bytes), at most 47117 bytes in the unchanged 64 KiB ceiling. The native
reader uses a stable regular no-follow descriptor and bounded complete read/EOF
with pre/post metadata checks. Strict admission requires the unique type-20,
32-byte key at the highest actual matching KVNO; it never selects another
principal or an older key. Raw and encoded owners are zeroizing; no byte-erasure
promise follows. Every access replacement requires fresh import/Binding/Revision.
With `PRISENA_STORAGE_BROWSER=1`, Connection Check performs real KDC acquisition
and a mutual NameNode GSSAPI/auth-conf handshake; legacy Check and application
readers remain disabled. The [Default key record](research/hdfs-connection-check-native-verification-20261102.md)
and separate [Master password record](research/hdfs-connection-check-master-native-verification-20261102.md)
bind native input, locking and recovery observations to their actual cohorts.
They do not complete the full vault matrix, C1/WP-H2 or Reader acceptance. HD-6 adds
Root Check and explicit/manual browsing with fresh per-operation acquisition.
Their scope owners synchronously fence Mount/access edits; configuration restore
never grants activation, and document replacement retains only an original native
activation owner. This adds no credential source or WebView secret.

[ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md), accepted through the owner's direct reply on 2026-10-27, preserves [ADR-0221](decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md) clauses 1–2: native bounded keytab-copy import into the vault, explicit principal and exact Binding/Connection Revision, existing payload/metadata limits and AWS compatibility. Its import location is not a live source; external-cache/password login remains outside scope. Existing SQLCipher/rusqlite, protection and storage policies remain unchanged.

For each reading Job or Host access operation, the selected route uses the original Binding for Host-owned explicit KDC and MEMORY-keytab/TGT acquisition. [ADR-0228](decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and [HDFS Reader](HDFS_READER.md) select an unimplemented single-Job Reader role in the same Worker binary as the private recipient of finite exact NN/DN service credentials and frozen validity. Supply follows actual endpoint confinement and role Hello, and binds source/Job/Revision/Binding, both Format Worker and Reader epochs, current readiness, Generation and every client/service/validity member. The set contains secret session keys; the Format Worker receives only bounded ranges and Host-correlated completion, never HDFS tickets/keys/block tokens. A Host-only operation keeps its original Access Lease correlation. No Reader keytab/TGT/KDC/default identity acquisition, WebView secret or persisted runtime credential set/TGT/cache is granted. New or renewed sets require another Generation; no silent refresh or fallback is permitted.

Vault lock stops later acquisition without recalling already issued material. Connection edits do not retarget retained Sessions; cancellation/revocation reject late supply and preserve retained evidence. Reader cleanup stops/joins payload and final-control work and retires native owners; successful publication additionally needs Host-confirmed actual Reader exit/reap/copy cleanup and an exact final receipt. Returned value aliases remain funded after reap. Cleanup makes no per-ticket server-cancellation or byte-erasure promise. Issuer expiry and local validity remain distinct. Service credentials carry no cryptographic Job/path restriction, and separate block-token checks do not automatically bind their owner to the GSS peer.

Current access resolvers and Worker material still implement AWS static/anonymous for S3. Native input additionally supports HDFS keytab import; explicit opt-in Connection/Root Checks and manual browsing acquire fresh HDFS credentials on the Host. AWS PSKC v1/v2 stay separate from PSHK; S3 resolution never decodes an HDFS secret. The [finite GSSAPI prototype](research/hdfs-service-ticket-gss-verification-20261027.md) used synthetic keytabs outside the application and does not qualify its process-global file-backed configuration for production. Immutable per-owner configuration, all GSS paths, private transport, actual expiry/drain and source/account/native gates remain in the [HDFS plan](HDFS_IMPLEMENTATION_PLAN.md). The controlled DN cohort requires operator installation and shared-client qualification; [ADR-0225](decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md) selects the narrow20-only algorithm policy, while its coherent qualification remains open. [ADR-0226](decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md) selects source authority/validation and finite budgets; source qualification remains open. [HDFS Connections](HDFS_CONNECTIONS.md) and ADR-0227 select safe native keytab/principal/configuration flows; scoped native interaction and Check evidence is linked above, while list/activation integration and its qualification remain open. Reader confinement/transport/aggregate funding and [Host acquisition](https://github.com/prisena/prisena/issues/814) require actual qualification; the existing S3 network profile does not prove Reader no-KDC behavior. The input/settings slice alone enables no runtime acquisition or data access; HD-3 adds Connection Check, without directory or file access.

The internal Host acquisition composition now retains original
Connection/Binding/Revision and native vault-read holds through the actual
blocking read, with a fixed-capacity supervisor and aggregate-paid controller.
HD-3 connects explicit opt-in Connection Check; HD-6 adds Root Check and manual
Root browsing on the same closed runtime. Bounded DNS remains unavailable; the opaque process qualification has no caller
constructor. The scoped native records above do not qualify application browsing
or the Reader role.
See [the source verification record](research/hdfs-host-owned-acquisition-verification-20261029.md).

## SFTP native credential input — implemented, native acceptance pending

[ADR-0240](decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
implements the owner's D6 decision on the opt-in Storage Browser path
(`PRISENA_STORAGE_BROWSER=1`): an SFTP Connection is always `vaultStatic`, and
its secret is a password or an OpenSSH private key with an optional passphrase.
No ssh-agent, `~/.ssh/config`, default key, system Keychain item or environment
variable is read. Create or replace opens owner-Window native sheets that name
the validated server first (`Server: host:port`) and then the user, labelled
as coming from the Connection's settings and escaped: a secure password field,
or a confirmation sheet, a native file picker and an optional passphrase
sheet. The key file is read once through the existing no-follow
standalone-file policy (regular, 64 B (D8 value) to 16 KiB, metadata
unchanged before, during and after the bounded read) and must be UTF-8. The
WP10a Driver's admission runs before staging: Ed25519 and ECDSA only,
bcrypt-pbkdf at most 128 rounds, a protected key trial-decrypted so a wrong
passphrase is refused before the vault. Fixed safe codes report
failures; no path, key text, passphrase or provider error reaches the WebView.

The vault stores a distinct **PSSH version 1** envelope: the magic `PSSH`,
version 1, a kind byte (1 password, 2 private key), the secret length and the
passphrase length as big-endian `u32` (`u32::MAX` when absent), then the secret
and passphrase bytes. The largest envelope is 14 + 16384 + 4096 = 20494 bytes,
within the unchanged 64 KiB payload limit. Reading checks the envelope against
the configured method; PSKC (S3) and PSHK (HDFS) decoders refuse it and the
PSSH decoder refuses theirs. Every SFTP access edit stages a new Binding.
Owners are zeroizing; no byte-erasure promise follows.

Each SFTP Browser operation acquires its material from the original Binding
(recommended default, adopted 2026-10-31): the registry checks the exact
Connection, Revision, Binding and host-key trust epoch under its lock, then
reads the vault outside it, never opening an unlock sheet. Nothing is retained
for a Mount's lifetime, so while the vault is locked every new SFTP operation,
gestures included, is refused as unavailable credentials until unlock; material
already issued to an operation finishes it. This differs from S3, whose
gestures reuse the mounted AccessLease Generation. The SFTP Connection Check
only decodes the envelope and admits a key's header (`localConstructionOnly`).
Host-key trust records are non-secret settings, not vault records
([SFTP Connections](SFTP_CONNECTIONS.md#host-key-trust)).

## FTPS native password input — implemented, native acceptance pending

[ADR-0241](decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
implements the owner's D7 decision on the opt-in Storage Browser path
(`PRISENA_STORAGE_BROWSER=1`): an FTPS Connection is always `vaultStatic`,
its secret is one password, and there is no anonymous profile and no
plaintext FTP. No system Keychain item or environment variable is read.
Create or replace opens one owner-Window native sheet that names the
validated server (`Server: host:port`) and TLS mode first, then the user,
labelled as coming from the Connection's settings and escaped, with one
secure field read and cleared inside the sheet's completion. A password
holding CR, LF or NUL, which no FTP control line can carry, is refused before
the vault with the fixed code `ftpsPasswordUnrepresentable`; no password byte
or provider error reaches the WebView.

The vault stores a distinct **PFTP version 1** envelope: the magic `PFTP`,
version 1, the password length as a big-endian `u32`, then the password's
UTF-8 bytes (1–4096). The largest envelope is 9 + 4096 = 4105 bytes, within
the unchanged 64 KiB payload limit. PSKC (S3), PSHK (HDFS) and PSSH (SFTP)
decoders refuse it and the PFTP decoder refuses theirs. The user name is
non-secret settings state, combined with the decoded password only at
acquisition. Every FTPS access edit stages a new Binding. Owners are
zeroizing; no byte-erasure promise follows.

Each FTPS Browser operation with a trusted certificate acquires its password
from the original Binding (recommended default, as for SFTP): the registry
checks the exact Connection, Revision, Binding and certificate trust epoch
under its lock, then reads the vault outside it, never opening an unlock
sheet, and returns the pin of that epoch with the password. Nothing is
retained for a Mount's lifetime, so while the vault is locked every new
pinned FTPS operation, gestures included, is refused as unavailable
credentials until unlock; a password already issued to an operation finishes
it. A first contact (no certificate trusted yet) reads no password at all
(WP11b review P2-6): the registry checks the same Binding and trust facts
without touching the vault, and Check Path or Open asks to unlock the vault
only once a certificate is trusted, so a locked vault or a missing password
never hides the server's certificate. The FTPS Connection Check only decodes the envelope
(`localConstructionOnly`). Certificate trust records are non-secret settings,
not vault records ([FTPS Connections](FTPS_CONNECTIONS.md#certificate-trust)).

## SFTP/FTPS Open Copy credential use — implemented, native acceptance pending

The remote development selection uses the SFTP Open Copy profile through
Host Storage Access. FTPS capture remains in its own stage.
[SFTP workflow](SFTP_CONNECTIONS.md#opening-files)

On the opt-in Storage Browser path, Open Copy
([ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md);
[SFTP](SFTP_CONNECTIONS.md#opening-files) and
[FTPS](FTPS_CONNECTIONS.md#opening-files) Connections) reads the vault at most
once per copy:

- **Trust first.** The Host revalidates the accepted copy authority before
  anything else. A Connection without a confirmed host key or certificate, or
  with one awaiting review, refuses the copy without reading the vault or
  showing a sheet.
- **Explicit gesture.** Unlike browsing, which never prompts, Open Copy may
  present the owner Window's native **Unlock credentials** sheet when the
  vault is locked. This happens before
  any copy slot is reserved, and the sheet belongs to the pending Opening:
  closing or canceling the Opening or its Window dismisses it. Canceling the
  sheet ends the Opening as `vaultCanceled` ("Vault unlock was canceled. No
  copy was made. Unlock the vault and try Open Copy again."), with no
  connection attempt; an unusable vault ends it as `credentialUnavailable`.
- **One acquisition, one connection.** The copy then acquires the original
  Binding's material once: the registry checks the exact Connection,
  Revision, Binding and trust epoch under its lock and reads the vault
  outside it. The material serves the copy's one sign-in and is not retained
  for the Mount or the copy.
- **Lock.** Locking the vault stops later acquisitions only: a copy that has
  acquired its material finishes and opens. A published copy needs no
  credential, so its Preview, Page detail, Page bytes and SQL keep working
  while the vault is locked, with no sheet. **Copy Again** is a new copy and
  acquires again, so it asks to unlock a locked vault.
- **Boundary.** The Format Worker receives only the copy's read-only
  descriptor and non-secret provenance; no SFTP/FTPS secret, pin or user name
  reaches the Worker or the WebView.

Unit and in-process command tests cover these rules; the native sheet,
cancellation and lock behavior are steps of the owner's
[Open Copy acceptance](LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending),
which has not been run.

## Using saved credentials

Create or edit a Connection and select **Saved credential · local vault**. Save
opens an owner-window native secure sheet for the access key, secret key and
optional session token and expiry. Master-password setup and unlock also use
native secure sheets. Secret values never become WebView form state, command
arguments or event payloads. Anonymous connections remain available and need no
stored credentials.

The first saved-credential operation offers master-password setup. A new password
must contain at least 12 characters, fit within 1,024 UTF-8 bytes and match its
confirmation. Use a long, unique passphrase. Prisena does not provide server-side
password recovery. Ordinary local-file inspection does not require vault setup
or unlock.

Connections keeps a compact protection summary visible on every page. Expand
**Protection settings** in place for locking, password changes, switching modes
and reset. Setup/unlock or the next required recovery action stays directly
available. Weak protection and unfinished-cleanup warnings remain visible even
when the settings are collapsed; secret entry still uses the native secure sheet.

Connection details keep Check and Edit Access visible; Rename, Revoke Previous
Revisions and Delete live in **Connection actions**. Each saved path keeps its
Open action visible, with Check/Edit/Forget in **Mounted path actions**. Refresh
and portable settings share **Connections actions**. Technical Revision details
are collapsed by default. These are presentation changes, not new windows or
changes to credential/task lifetime.

The protection states provide the following operations:

| State | Meaning and available actions |
| --- | --- |
| Vault not set up | Set up protection; master password is the default. |
| Master password · protected, unlocked | Change password, use the public default key, or lock new credential use. |
| Master password · protected, locked | Unlock or explicitly reset the vault. |
| Default key · weak protection | Enable a master password or reset the vault. No security lock is offered. |
| Protection change · cleanup required | An old copy remains; complete cleanup before claiming the protection change is complete. Unlock first if necessary. |
| Protection status unavailable | Preserve the existing files and investigate the failure; do not silently create another vault over them. |

The compact macOS presentation was rechecked on 2026-09-22: 36 focused
Connections/vault/event tests and the production build pass. Light/dark
1280 × 720 Browser Mock checks cover persistent weak-mode warnings, menus,
inline path edit/forget confirmation, Escape focus return and sidebar overflow.
A rebuilt isolated macOS application additionally verifies the collapsed status,
inline protection disclosure, connection menu keyboard navigation and focus on
the destination heading. Credential storage and task semantics are unchanged.

## Skipping the master password

The native setup sheet offers **Skip: use default key**, followed by a separate
risk confirmation. This selects a fixed key published with the source code, the
same across installations. No machine-specific key file needs to survive a
reinstall. The credential database and its selection metadata still need to be
preserved; reinstalling cannot recover deleted database files.

This mode is SQLCipher ciphertext, **not plaintext**, but it does not protect
against theft of the database. Anyone who obtains the credential database can
use the public key to decrypt and steal its credentials. Connections continuously
labels the mode **Default key · weak protection** and displays that warning.
The application never falls back to this mode after a wrong password, damaged
file or failed unlock.

## Locking and changing protection

An unlocked master-password vault remains available for the current process
until manual lock or exit. There is no inactivity timer. Restart requires the
master password again when a new operation needs saved credentials. Public-key
mode opens automatically.

Locking stops subsequent credential acquisition. It does not interrupt already
running tasks, revoke their Connection Revisions, recall credentials already
issued to a Worker or promise that all existing credential bytes are erased.
Password changes, mode changes and reset follow the same non-disruptive rule.
Tasks that have not acquired credentials yet must obey the current vault state.

The opt-in Storage Browser (`PRISENA_STORAGE_BROWSER=1`) applies D2's
**FreshPerOperation only to S3 background calibration**. Each calibration
Slice obtains an AccessLease from its original Binding. Explicit expansion,
paging and refresh keep the valid mounted Generation handed over by WP7;
Open and independent Session/Run source admission keep their existing paths.
Lock therefore pauses later background acquisition, with CredentialUnavailable
in Status, retained rows and unchanged forward coverage. It does not prevent
explicit browsing through an already issued, valid mount lease. A new/rebound
mount still requires its own foreground acquisition.

Background resolution never opens an unlock sheet. A native vault-change hint
rereads protection state and wakes eligible calibration after unlock; bounded
retry can recover if a hint is missed. Denied locked resolutions do not consume
successful-acquisition quota. Background uses at most three of the adopted
four Binding slots per minute; one remains for foreground acquisition, and
quota-delayed continuations retain their original queue age and ownership.
None of this renews a running Slice, recalls issued material or retroactively
invalidates a dispatched S3 result at vault lock/natural expiry. Later dispatches
still require a live Generation; revoke, owner release and operation deadlines
retain their independent fences.

Legacy remains the default and retains its mounted-root S3 Generation.
Anonymous S3 operations do not need stored secrets. Independent Session/Run
Bindings and their credential policy are unchanged. See the
[S3 guide](S3_REMOTE_READING.md#opt-in-storage-browser-window-refresh-wp9) for
window limits and recovery. This is implemented library/native wiring, with
[owner application smoke still pending](LOCAL_ACCEPTANCE.md#storage-browser-wp9--s3-owner-smoke-pending).

Changing the master password requires the current password. Switching from a
master password to the public key requires the current password and explicit
risk confirmation. Enabling a master password from public-key mode asks for a
new password and confirmation. Changes create and verify a replacement encrypted
database before publishing it; they do not use in-place `PRAGMA rekey`.

The old database is cleaned up only after the new selection is committed. A
cleanup failure is visible as `cleanupRequired`; the UI withholds its completed
protection label and provides **Retry old-copy cleanup** when unlocked. Removing
an old working copy does not erase user backups, snapshots or previously stolen
copies. Those retain their original password or public-key protection.

## Forgotten password and reset

**Reset credential vault…** presents a native confirmation. It archives the old
ciphertext and then creates a fresh vault using the selected protection mode.
The old password is not recovered. Connection names, endpoints and mounted paths
remain, but saved credentials must be entered again. Canceling before the reset
commits retains the current vault.

Archived public-key databases remain decryptable with the public key. Archived
master-password databases still require their original password. Preserve files
when an error reports unavailable storage, uncertain commit or invalid data;
reset is not an automatic corruption-recovery fallback.

## Storage and runtime contract

The `prisena-credential-vault` crate owns encrypted records, exclusive filesystem
ownership and publication. The Tauri adapter owns native prompts, application-wide
serialization and the safe status projection. ConnectionAuthority continues to
own exact Credential Bindings, credential staging, settings commit compensation
and deferred Binding cleanup. Already-issued credential Generations remain
independent of the vault connection.

The vault lives in the application's configuration directory under
`credential-vault/`:

| File | Purpose |
| --- | --- |
| `owner.lock` | One process owns the vault for its lifetime. |
| `current.json` | Bounded non-secret selection metadata: format version, mode and random database identity. |
| `database-<identity>.sqlite3` | SQLCipher-encrypted credential records and authenticated metadata. |
| `archive-…` | Ciphertext retained by an explicit reset. |

The current implementation pins SQLCipher Community **4.19.0**, OpenSSL **3.6.3**
and rusqlite **0.40.2**. Runtime validation rejects a different engine/provider,
inactive encryption, unexpected schema and failed integrity checks. Parameters
remain the pinned SQLCipher defaults, verified by the isolated proof. Passwords
are passed through the native key API, not interpolated SQL. Temporary storage
is memory-only; rollback journal mode is `DELETE` with `synchronous=FULL`, and
WAL/SHM sidecars are outside the admitted format.

The native `libsqlite3-sys` adapter is maintained in the public
[prisena/rusqlite fork](https://github.com/prisena/rusqlite/tree/c78cf9e63d8a0d53fd97c79446fcc4923a2f4f4a).
The root Cargo patch and lockfile pin that exact commit; rusqlite remains the
published 0.40.2 crate. Cargo fetches the source and builds it locally, without
a system SQLite or Homebrew fallback. The fork owns source provenance, license
notices, reproducible amalgamation generation and an independent native test
consumer. Updating the pin requires the application's credential-vault and
native integration gates. This replaces the in-tree source copy without
changing the vault format or encryption policy.

The vault bounds credential records to 4,096, each payload to 64 KiB and metadata
to 2 KiB. macOS filesystem checks require private owner permissions, reject
symlinks and validate held-file identity. Publication stages a new private file,
verifies it, synchronizes it and atomically replaces the selector. An uncertain
post-publication durability failure freezes the owner pending reopen. The
selector is checked against metadata inside the authenticated database before
it authorizes old-copy cleanup.

Commands `get_credential_vault` and `manage_credential_vault` expose only action
names and `{ state, mode, cleanupRequired }`. The application-wide
`prisena://credential-vault/changed` event carries the non-secret projection and an `invalidateChecks` flag;
each window rereads native state. Browser Mock simulates these controls without
collecting passwords, creating credentials or proving cryptographic behavior.

## Existing installations

The vault migration introduced in local schema V4 admits `vaultStatic` and
`anonymous` for S3. Current local V8 / portable V7 wraps access/root by protocol;
HDFS configuration requires vault-static metadata and now has a PSHK secret
kind with native keytab import. Runtime KDC acquisition is connected only to
explicit opt-in HDFS Checks and finite manual browsing operations.
SFTP configuration (V7/V6 and later) is always vault-static with a PSSH
secret; FTPS configuration (V8/V7) is always vault-static with a PFTP secret.
Valid local V5-to-V6, V6-to-V7 and V7-to-V8 migrations preserve existing Binding IDs,
preferences and cleanup obligations; they do not rerun credential retirement or
demand re-entry merely because the envelope changed.

Older pre-vault settings retain their non-secret Connections, Mounts and preferences. Previous
Keychain, environment-only and named Profile connections become vault-backed
connections with fresh Credential Binding identities but no saved vault records,
and require credential re-entry.
Anonymous connections stay anonymous. No legacy credential resolver is used.

This migration does not read, import or delete existing Keychain secrets, modify
external AWS configuration or consume environment credentials. Old-backend
cleanup obligations are retired; new cleanup obligations name vault Bindings.
Portable settings exports contain no credential bytes, and imported saved
connections require credentials to be explicitly rebound.

## Acceptance evidence

Verified on 2026-09-22:

- The credential crate passes 23 tests and all-target Clippy with warnings denied.
  Cases include authenticated manifest/cleanup policy, interrupted publication,
  wrong-password preservation, both protection transitions, reset archives and
  soft lock preserving already issued bytes.
- The exact core modules and authority/settings contracts pass 107 tests through
  `spikes/credential-authority-gate`, including v1-v3 retirement and prepared
  native handoff/OCC revalidation before secret staging. The contract
  integration tests were removed on 2026-09-26. The harness manifest still
  names them, and the harness has not compiled since 2026-09-23 (`1a14da1f`),
  so it is not a current gate.
- The Tauri host passes 31 native unit/contract tests, including the actual
  SQLCipher adapter behind ConnectionAuthority and the lifecycle presentation
  lock. Host Clippy, rustfmt and the production frontend build pass.
- The full frontend suite passes 1,914 tests. Later native-smoke discoveries
  received 35 focused tests: missing credentials no longer report successful
  construction, and a late automatic-unlock event cannot erase the triggering
  Check result. Managed lock/reset still invalidate previous check presentation.
- The host dependency graph passes for arm64 and x86_64 macOS, with the credential
  engine kept out of format/Worker composition. This is graph validation, not an
  x86_64 execution test.

A separately identified ad-hoc debug application, `app.prisena.vault-check-final.52e9`,
was built from the application host and production frontend for native AppKit /
WKWebView testing on macOS arm64. It used only synthetic credentials in its own
configuration directory; it did not read production credentials or contact an S3
service. The native pass exercised:

- first-use setup, the default master-password choice and explicit skip warning;
- native secure S3 input, durable save, and a local configuration/credential read;
- default-key to master-password and master-password to default-key transitions,
  including current-password input and the separate public-key risk confirmation;
- master mode surviving process exit/restart in the locked state, incorrect
  password rejection, then successful unlock;
- soft lock and the explicit-use unlock prompt, including cancellation;
- reset confirmation, old ciphertext archive, retained connection configuration
  and the missing-credential state requiring re-entry.

Filesystem inspection of the isolated native fixture found one current database
and one reset archive, owner-only vault directory permissions and no synthetic
credential/master-password plaintext in any of its seven files. The ordinary
mode switch removed its obsolete weak database before reporting protection.
The executable was ad-hoc signed with no TeamIdentifier. This demonstrates the
native credential path without an Apple developer identity; it is not a signed
or notarized distribution claim.
The safe [native acceptance receipt](research/credential-vault-native-acceptance-20260922.json)
records the executable identity and tested scope. Synthetic application state was
moved out of the user's Application Support directory into the ignored worktree
scratch area after the run.

The 1280 × 720 light/dark Browser Mock smoke also exercised the controls and
native-entry guidance with no horizontal sidebar overflow or console errors.
Browser Mock remains presentation evidence. In-flight task continuity is covered
by the native/core ownership tests, not a real remote-service long-running Job in
this smoke. No Windows runtime, full cross-platform build matrix, power-loss
hardware test, complete security audit or distribution acceptance is claimed.

See [ADR-0152](decisions/0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md),
the [vault module](../crates/prisena-credential-vault/README.md) and the
[SQLCipher proof](../spikes/sqlcipher-credential-vault/README.md).
