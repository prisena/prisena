# SFTP Connections, credentials and host-key trust

> The remote development build supports SFTP Connections, browsing and
> Open Copy through Host Storage Access. The WP10–WP12 design details below
> also preserve their archive history.
> [Current browsing](STORAGE_BROWSER.md#sftp-on-the-remote-development-selection) ·
> [Host Storage Access](ARCHITECTURE.md#storage-access-layer) ·
> [Captured copy verification](../spikes/storage-browser-sftp/README.md#captured-copy-verification-on-2026-11-24)


The archived opt-in path (`PRISENA_STORAGE_BROWSER=1`) provided SFTP
configuration, native vault-static credential entry, host-key trust, the
Mounted Root Check, Storage Browser listing and Open Copy.
The Local/S3 default keeps SFTP disabled; WP-L removes the old Explorer
fallback without changing protocol opt-in. **Owner-accepted** (2026-10-31,
[#912](https://github.com/prisena/prisena/issues/912)): existing and imported
SFTP rows stay as read-only, non-secret settings (an import never carries a
trust record), shown with an explanation and with every change control
disabled. Natively, every mutation that touches an SFTP Connection or Mount —
create, Edit Access, rename or reorder, delete, add, edit or forget a Mount —
and every SFTP command — Check Connection, Revoke previous, Check Path,
host-key confirmation and Dismiss — is refused with the one existing code
`unsupportedConnectionProtocol`. Opening an SFTP Mount is refused like an HDFS
one, with `{"code":"unsupportedProtocol","subject":"sftp"}`. Whole-document
export, import and reset still run: export writes SFTP rows without trust,
import keeps them read-only. On the opt-in path a Parquet file opens, previews
and queries only as a temporary local copy ([Opening files](#opening-files));
nothing reads an SFTP file live.

The owner's D6 decision on the
[Storage Browser map #912](https://github.com/prisena/prisena/issues/912)
selects the boundary: vault-static credentials only (a password, or an OpenSSH
private key with an optional passphrase), no ssh-agent, `~/.ssh/config`,
default key, system Keychain or environment variable; explicit fingerprint
confirmation on first contact; a changed key stops connections until verified.
[ADR-0240](decisions/0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
records the WP10b contract; [ADR-0237](decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)
owns the transport pin and the Driver's authentication and trust rules. The
[execution plan](research/storage-browser-execution-plan-20261029.md) owns
progress and acceptance gates.

## Evidence

Everything below is source behavior covered by in-crate Rust tests and Bun
tests over fakes: the vault is a test double, the SFTP server is the WP10a
scripted transport, and the Browser Mock's SFTP preview
(`?storageBrowser=mock`) renders the forms and trust panel without native
sheets, vault or SSH. None of it is native application acceptance, which
[Local acceptance](LOCAL_ACCEPTANCE.md#sftp-connections-wp10b--owner-smoke-pending)
lists for the owner. [Opening files](#opening-files) also has protocol-library
evidence from the container harness (OpenSSH 10.3p1), listed in the
[WP12 verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md).
Numbers marked D8 values, and the recommended defaults, are
adopted under the owner's delegated authorization (2026-10-31), revisable by measurement (“已按 owner 授权委托采纳（2026-10-31），可由测量修正”, [WP-P](research/storage-browser-performance-20261031.md));
the three rulings the owner accepted on 2026-10-31 (recovery backoff,
the connection-attempt budget and the read-only legacy path) are marked
owner-accepted.

## Configuration and durable identity

`ConnectionAccessV1` gains `{ "protocol": "sftp", "config": SftpConnectionSettingsV1 }`
and `MountedRootScopeV1` gains `{ "protocol": "sftp", "config": SftpMountedRootSettingsV1 }`
in local settings **V7** and portable settings **V6**
([Application Settings](APPLICATION_SETTINGS.md)). The fields are non-secret:

| Field | Rule (native validation is the authority; the form mirrors it) |
| --- | --- |
| `host` | 1–253 ASCII characters: a DNS name of letters, digits, `.`, `-` and `_`, or an IPv6 literal without brackets or zone as Rust's `Ipv6Addr` reads it. A `:` admits nothing else, so `name:port` is refused. No scheme, user, port, path, alias or proxy. |
| `port` | 1–65535; the form defaults to 22. |
| `username` | 1–128 ASCII letters, digits, `.`, `_`, `-`, `@` and `\`, not starting with `-`. Basis: the POSIX portable user-name characters, plus `@` and `\` for realm- or domain-qualified names (`user@REALM`, `DOMAIN\user`); a leading `-` could read as an option. Spaces, non-ASCII and every control or format character are refused. |
| `authentication` | `password` or `openSshPrivateKey`: which native sheet collects the secret. |
| `absolutePath` | A literal absolute path: `/`, or `/` and non-empty components other than `.` and `..`; no NUL, no trailing `/`, at most 4096 bytes and 256 components. It is never normalized or decoded (`%2e%2e` is a name). |

An SFTP Connection's name is shown in the native sheets, so beyond the common
rule (1–256 bytes, no leading or trailing space) it has no control (Unicode
Cc, C0 and C1 included), format (Cf: bidi, zero-width and other invisible
controls) or line or paragraph separator character, and since the WP11b
review (shared with FTPS) no space other than U+0020 (U+00A0 and the
typographic spaces) and no default-ignorable code point (U+034F, the Hangul
fillers, variation selectors and the like); combining marks of real scripts
stay allowed. Create, rename and portable import refuse one; a local document
that already carries one is preserved as damaged and a portable file is
invalid, so it is never shown. The SFTP form mirrors the whole native rule
and refuses first, with "Enter a name of 1–256 UTF-8 bytes without leading or
trailing spaces, and without control characters, invisible formatting
characters, line or paragraph separators, spaces other than the ordinary
space, or characters that display as nothing." (before the WP11b review it
checked only the unsafe characters, so a name like `Exports ` reached native
and failed with a generic sentence).

A Mount must use its Connection's protocol, and an access edit cannot change
a Connection's protocol. Every SFTP access edit (`replaceSftpConnectionAccess`)
enters a new credential, creating a new Credential Binding and Connection
Revision, exactly like HDFS. Mount create/update writes the path without any
remote access; the Mounted Root Check below is the explicit remote proof.

```json
{ "protocol": "sftp",
  "config": { "schemaVersion": 1, "host": "sftp.example.test", "port": 22,
              "username": "browse", "authentication": "openSshPrivateKey" } }
```

## Native credential entry

Create or Edit Access submits only the non-secret configuration. The native
authority validates it, then the owner Window shows a native sheet that names
the server first (`Server: host:port`, from the validated settings) and then
the user, labelled as coming from this Connection's settings and escaped — the
presenter chooses none of these facts:

- **Password:** one secure field, read and cleared inside the sheet's
  completion.
- **OpenSSH private key:** a confirmation sheet, then a same-owner file picker.
  The selected file is read once, off the main thread, through the Host's
  no-follow standalone-file policy: a regular file of 64 B (D8 value) to
  16 KiB (the Driver's key-text limit) whose
  device, inode, mode, owner, link count, size and times are unchanged before,
  during and after the bounded read (growth is refused without buffering an
  extra byte). The text must be UTF-8. Its header decides whether a second
  native sheet asks for the passphrase.

Before anything is staged, the WP10a Driver's own admission runs: only
Ed25519 and ECDSA (P-256/384/521) keys in OpenSSH format; RSA, DSA,
security-key and certificate keys and other formats are refused; bcrypt-pbkdf
work is bounded (at most 128 rounds); a protected key is trial-decrypted so a
wrong passphrase is reported (`sftpPassphraseIncorrect`) and never reaches
the vault. Failures use fixed safe codes (`sftpKeyUnreadable`,
`sftpKeyUnsupportedFile`, `sftpKeyChanged`, `sftpKeyUnsupported`,
`sftpPassphraseRequired`, `sftpPassphraseIncorrect`); no path, key byte or
provider error crosses to the WebView. Raw text, the passphrase and encoded
copies are zeroizing owners; no byte-erasure promise follows.

The admitted secret is stored as a distinct **PSSH version 1** vault envelope
([Credential Vault](CREDENTIAL_VAULT.md#sftp-native-credential-input--implemented-native-acceptance-pending)).
The selected key file is never retained or re-read.

## Host-key trust

A trust record is part of the local Connection record (`hostKeyTrust`): the
endpoint host and port, the key algorithm, the SHA-256 pin, the **trust epoch**
(1 to 2^53−1) and when it was confirmed. It is local only: portable settings
have no trust field, export omits it and import never creates one, so another
Mac confirms the key again (recommended default, adopted 2026-10-31). An access
edit to the same host and port keeps the trusted key and epoch; another host
or port starts untrusted.

Every key exchange reports its observed key and the Driver's decision
(`Matched`, `FirstContact`, `Changed`, `CertificateRefused`) to a native,
process-wide observation store, never persisted. It keeps at most one
observation per Connection, under an opaque reference
(`sftp-host-key-observation-` and 32 hex characters from OS randomness), and
only for the Connection's current Binding (Revision, Binding and trust epoch):

- A report of another Revision or epoch is stale and changes nothing.
- A changed key or a certificate stays until the user confirms or dismisses
  it; no later match, first contact or stale report replaces it.
- Deleting a Connection, editing its access, importing or resetting settings
  drops its observation and match time with the Binding they belonged to.
- At capacity (256 Connections, D8 value) a new observation evicts a first
  contact of another Connection, never a changed key or a certificate; when
  only those remain, the new acquisition is refused before connecting as a
  limit (`ResourceCapacity`).

When the current trusted key matches, the store keeps the time per Connection
and trust epoch, so an access edit to the same endpoint keeps the panel's
**Last match**. The first match of an epoch, and then at most one match a
minute per Connection (60 s, D8 value), emits the registry-changed hint
without blocking the Driver; a match in between still updates the time the
next projection shows. The registry projection shows an observation only
while it belongs to the Connection's current Revision, endpoint and trust
epoch.

| State | What happens |
| --- | --- |
| No key trusted | The first connection stops after the SSH key exchange and before authentication (`TrustChanged`): the SSH identification string, KEXINIT and the key-exchange initialization were sent, no user name or credential. |
| First contact observed | The panel shows host:port, algorithm and `SHA256:` fingerprint. **Verify fingerprint…** opens the native sheet. |
| Trusted | Connections continue while the server presents this key; the panel shows when it last matched in this process. |
| Changed | Connections stop before authentication. The panel and sheet show the trusted and the presented key side by side; only an explicit **Compare and replace…** replaces it. |
| Certificate | Refused: v1 trusts no certificate authority, so it can never be confirmed (`sftpHostKeyNotConfirmable`). |

While a current observation is unresolved, acquisition itself refuses
(`TrustUnresolved` → `TrustChanged`) without connecting: neither a retry, a
new gesture, a refresh nor background calibration can reach the server, and
nothing is ever re-trusted automatically.

The WebView can only name an observation: `confirm_sftp_host_key` takes the
expected document revision, Connection ID and opaque observation ID, and the
reply must name that Connection. The native authority freezes the
observation's facts and the sheet shows the facts Prisena observed first, in
an always-visible area: `Server host:port`, then for a changed key the trusted
and the presented key, each with its algorithm and fingerprint, otherwise the
key type and fingerprint. Only below them, under "From this Connection's
settings (not verified)", come the Connection name and the user, escaped
(`\u{…}` for any control, format or separator character, other space,
default-ignorable code point, or leading, trailing or repeated space an older
document might hold), so renderer-supplied text can neither forge nor hide a
fact line. Every wrapped value continues at column 17, right of the value
column, so no text can begin a row where a label or a value begins (the
facts view is shared with the FTPS certificate sheet since the WP11b review;
an AppKit probe measured it). Its guidance states that only the SSH
identification and key-exchange messages were sent. Return and Escape cancel
(before the WP11b review Escape pressed nothing once Cancel took Return; a
zero-size button now takes Escape and clicks Cancel) and only the button
trusts. The
WebView panel says the native sheet is where the observed facts are
authoritative. The
commit rechecks the document revision, observation identity, Connection
Revision, endpoint and trust epoch, then writes the new trust record through
the settings OCC with epoch + 1. **Dismiss** (`clear_sftp_host_key_observation`)
removes the observation without trusting it and rebinds the Connection's
Roots, so the next gesture connects and is checked again against the same (or
no) pin. A new trust epoch is a new Binding revision: the registry listener
moves each activated Root to `Rebinding(AwaitingActivation)` (D4), and the
next in-Root gesture installs the new Binding.

## Browsing on the opt-in Storage Browser

Opening an SFTP Mount binds a `remoteDirectory` Workspace Root with transport
`sshPinnedHostKey`; the frontend reads the protocol from that transport, never
from the kind (another protocol may share `remoteDirectory`). The transport
says the host key is checked before sign-in, not that one is already
confirmed. The mount is memory-only: no connection, vault read or
client; the explicit open gesture may only unlock the vault. Each finite
operation then acquires its own material from the original Binding
(recommended default, adopted 2026-10-31) and makes one SSH connection, so no
secret is kept for the Mount's lifetime. Consequently, while the vault is
locked, every new SFTP operation — gestures included — pauses or is refused as
`CredentialUnavailable`. The Explorer then says to unlock the credential vault
in Connections (or enter the credential again there if it is missing) instead
of offering a refresh, and adds an **Open Connections** action that shows the
Window's Connections view, where the vault's **Unlock…** is; the
vault-changed hint resumes it. This differs from S3, whose gestures reuse the
mounted AccessLease Generation
([ADR-0239](decisions/0239-complete-storage-browser-native-integration-seams.md),
WP9). An operation that already acquired its material finishes; a pin
replaced between its acquisition and its key exchange still authenticates
that operation against the earlier pin (a remaining risk in ADR-0240).

Every acquisition rechecks the live registry: a changed Revision, Mount path
or trust epoch fences the Root into Rebinding. SFTP v3 cannot continue a
listing across connections, so every calibration is a new finite operation
with a new connection and a RestartOnly pass. Calibration is
`BudgetedWhileActivated` with SFTP floors (D8 values, adopted 2026-10-31):
visible and foreground 60 s, expanded 300 s, other interests 600 s.

**Recovery backoff (owner-accepted 2026-10-31, #912).** After the n-th
consecutive failed operation a Root waits min(floor × 2^(n−1), max(floor,
30 min)) from its calibration floor: a visible directory waits 60, 120, 240 s
and so on up to 30 minutes; one success resets it.

**Connection-attempt budget (owner-accepted 2026-10-31, #912).** Each
Connection makes at most **4 connection attempts per minute** (the Binding's
existing budget, ADR-0238). The attempt is counted when the Driver's
Authenticate step is admitted, before DNS, TCP or the SSH handshake, so a
first contact, a changed key and a failed connection count as much as a
successful sign-in. A launch debits only the request rate; background work
cannot take the last attempt of the current minute, which stays for explicit
work (enforced where the attempt is debited). A refused attempt waits for the
minute: the Explorer says "Each Connection makes at most 4 connection attempts
per minute: refresh after that minute or wait for a later automatic check",
and Check Path says the Connection has used its 4 attempts for this minute.
Native reports no exact retry time, so none is shown.

The Explorer labels the Root **SFTP** and its summary discloses that each
refresh signs in again, that same-name replacements are not detected and that
files open as a temporary copy on this Mac (up to 512 MiB). Its pauses use SFTP's own words: a host
key to review in Connections (native reports a first contact and a changed key
alike as `TrustChanged`, so the Explorer never says the identity changed; the
Connections view tells them apart), the connection-attempt budget behind a
limit, and for an unexplained status that SFTP v3 may report a missing path
and some permission problems the same way. Completed listings are at most
`ServerReported`. A listing that ends with names Prisena cannot represent is
`Partial { UnrepresentableEntries }` since the WP11b review's shared core fix
(it was reported as a server truncation before; SFTP servers never send one):
"Showing {count} items. The listing ended, but some names could not be shown
(counted below). Listing again starts over." Application qualification stays
`NotQualified` until native acceptance. SFTP has no object identity or containment proof, so a
file is never opened in place: Parquet rows offer **Open Copy** instead
([Opening files](#opening-files)), and other rows offer nothing. Recognition
uses declaration extension hints only; browsing reads no file byte.

## Opening files

**Open Copy** uses Host Storage Access in the remote development build.
A stopped copy retires its original SSH connection. A synchronized channel
closes its known handle under bounded cleanup. Russh acknowledges enqueuing
writes, so reopening the socket after a stop could send a queued READ. A
channel with unresolved requests retires locally and attempts a bounded
join. The operation slot remains held until the tracked socket closes.
[ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
Prisena never reads an SFTP file live. The Host copies the file once into a
temporary, unnamed file on this Mac, and Open, Preview, Page detail, Page
bytes and read-only SQL then read only that copy, through the same local
descriptor path as a local file. Only plugins that declare the captured-copy
source accept it, and Parquet alone does: other files, directories and
symbolic links offer no Open. The Explorer row says "Copies {size} to a
temporary file on this Mac, then opens the copy"; Enter, double-click, the
context menu's **Open Copy** and dragging to a Pane do the same.

One Open Copy:

1. Needs a confirmed host key. A Connection whose key awaits review refuses
   before any unlock sheet or connection: "The server’s host key or
   certificate needs review in Connections before a copy can be made." A copy
   never performs first contact.
2. Is an explicit gesture, so with a locked vault it shows the native
   **Unlock credentials** sheet. Canceling the sheet copies nothing ("Vault
   unlock was canceled. No copy was made. Unlock the vault and try Open Copy
   again.").
3. Acquires the original Binding's material once, makes one new SSH
   connection for the copy alone (never a browsing connection) and counts as
   one of the Connection's 4 connection attempts per minute.
4. Checks the file around the transfer: `LSTAT` must report a regular file
   with size and modification time; `OPEN` for reading and its `FSTAT` must
   agree with it; pipelined `READ`s follow, with an `FSTAT` every 64 MiB;
   `READ` at the size must report end of file; the final `FSTAT`, `CLOSE` and
   `LSTAT` must agree again. Any difference fails the copy ("The server file
   changed during copying. Refresh the folder and try Open Copy again.") and
   nothing opens.
5. Shows "Copying from {server}… {done} of {total}" and then "Opening copy…"
   in its Opening Tab, where Cancel stops the transfer.
6. Hands the copy to the Parquet Worker only while the Connection's Revision,
   Binding and host-key trust epoch are still the ones it signed in with. An
   access edit or a trust change in the meantime refuses it ("The connection
   or Root changed. Open the file from the current Root in Explorer."), and
   deleting or revoking the Connection stops it ("Access to the copy source
   was revoked. Open the file from the current Root in Explorer."). Locking
   the vault does not stop a copy that has already signed in.

The copy lives in `prisena-captured-copies`, an owner-only (0700) directory
under the per-user temporary directory. It is created owner-only (0600) and
unlinked before its first byte is written, so no named file holds its data,
even after a crash; startup removes any empty name a crash left. The Worker
receives only a read-only descriptor, and no copy location reaches the
WebView, logs or diagnostics. The copy is not persisted, cached, shared
between Sessions or encrypted beyond the volume's own encryption (FileVault).
After the Session closes, an Open is abandoned, or its Worker retires, the
Host releases the copy's disk reservation once the last descriptor closes.

A copy Session needs no network, credential or connection attempt: Preview,
Page detail, Page bytes and SQL keep working after the vault is locked, the
Connection is edited, revoked or deleted, or the server goes away. Its
Document says **Copy · SFTP**, gives the copy's Revision (`sha256:` of the
received bytes), "Captured copy (observational)", where it was copied from
(`sftp://host:port/path`), when (the Host's clock), the server's modification
time with its precision (Seconds), the checks that passed and the length
basis. It states the limit: "Proves only the bytes received; cannot prove the
server file was unchanged during copying or that the copy matches its current
content." A same-size rewrite within the same second (SFTP v3 times have
one-second precision), non-POSIX server handle semantics and a same-size,
same-time replacement of the name can go undetected.

**Copy Again** replaces Open Latest on a copy's Tab. It copies the file again
under the retained authority, through the currently mounted Root, into a new
Session; the old copy stays as it was. It is refused once the Connection was
edited, revoked or deleted, or the Root is gone: open the file from the current
Root instead. Opening a file from the Explorer while its copy is open, with the
same listed size and modification time, focuses that copy's Tab instead of
copying again.

Bounds, all D8 values adopted under the owner's delegated authorization
(2026-10-31) and revisable by measurement, are checked before any data byte is
read:

| Bound | Value | What the user sees |
| --- | --- | --- |
| One copy | 512 MiB | The row is disabled: "Larger than the 512 MiB copy limit ({size} bytes)" |
| Live copies in the process | 2 GiB | "The temporary-copy storage limit was reached. Close an unused copy and try again." |
| Copies in progress | 2 per process, 1 per Connection credential Binding | "Too many copies or other operations are in progress. Wait for one to finish and try again." |
| Free space left after reserving the copy | at least 2 GiB | "There is not enough free disk space on this Mac for a temporary copy. Free some space and try again." |
| Time | a 10-minute wall per copy and the existing 60 s transport inactivity limit | "Copying exceeded its time limit. No copy was opened. Try Open Copy again." for the wall |
| Transfer | 32 KiB reads, at most 32 in flight; 8 MiB of paid memory | — |

A copy holds one of its Connection's two browsing connection permits until it
settles. On the server, a copy updates the file's access time and appears in
the server's logs like any download; browsing still opens no file. Not
supported: reading ranges live (SFTP's live profile is deferred until the
conditions in ADR-0242's Revisit section hold), files above the copy limit,
directories and tables, resuming an interrupted copy, and sharing a copy
between Sessions or Windows.

## Checks

**Check Connection** for SFTP is local only (`localConstructionOnly`; an
implementer choice adopted as a recommended default on 2026-10-31, with the remote proof left to Check
Path): it decodes the exact PSSH envelope for the configured method and admits
a key's header. It makes no network connection and proves nothing about the
server; its notice says it checked this Mac only and points to Check Path.

**Check Path** (`check_sftp_mounted_root`) is the remote proof: one finite,
budgeted Driver operation through the core's launch, authority and settlement
machinery, outside any Window. Below `/` it is one LSTAT of the mount path in
its parent (a `PathResolvable` probe); for `/`, which has no parent, it is one
OPENDIR and one READDIR batch. It reads no file content, is capped at 20 s and
one batch (D8 value) and counts one connection attempt like any SFTP
operation. Its reply echoes the Mount's literal path. Results:

| Outcome | Meaning |
| --- | --- |
| `directory` | The server reported a directory (proof `lstat` or `opendir`). |
| `notDirectory` | Another kind, with its `entryKind`: a file; a symbolic link (LSTAT does not follow it; the server follows it when it lists the path and Prisena does not check where it points, so it is not called unbrowsable); or another kind. |
| `indeterminate` | The server refused the request: NO_SUCH_FILE also covers a missing parent, a non-directory or a link loop in SFTP v3, so absence is not proven; PERMISSION_DENIED is shown as such. |
| `refused` | Stopped before the path: host key (before any user name or credential was sent), credential, sign-in, endpoint, timeout or the connection-attempt budget (`limit`). A key it observes awaits confirmation. |

Every failure code the command returns has copy (`vaultCanceled` reads as
"the credential vault stayed locked, so the path was not checked"; a stale
Revision, an unknown Mount or Connection and an invalid request have their
own sentences) and anything else falls back to a generic sentence; no raw
code is shown. That a symbolic-link Mount then lists its target's entries is
an inference from OpenSSH's OPENDIR, not a container-harness scenario.

A normal result is at most server-reported: SFTP v3 has no inode, a same-name
replacement is not detectable, and a client-side LSTAT cannot prove that no
intermediate directory is replaced later. The UI shows this beside every
result and only while the Revision, trust epoch, Mount and path the check used
are current: editing the Mount's path (which keeps the Revision) retires the
result, and a stop at the host key is retired once that observation is
confirmed or dismissed. Leaving a Connection's detail while a check runs does
not hold the sidebar: the check releases its busy state when it settles,
never another task's.

## Not implemented

Native acceptance, of browsing and of Open Copy; reading SFTP files live,
copies above 512 MiB, directories and tables, resumed copies and Open Copy on
the default path ([Opening files](#opening-files)); known_hosts import,
certificate authorities, several keys per host, ssh-agent, keyboard-interactive
or one-time codes; exporting trust records; a container-harness host-key
rotation scenario at application level (the WP10a harness covers the Driver).
