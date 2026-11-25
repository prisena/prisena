# FTPS Connections, credentials and certificate trust

> The remote development build supports FTPS Connections, browsing and Open
> Copy through Host Storage Access. The WP11–WP12 details below also preserve
> their archive history.
> [Host Storage Access](ARCHITECTURE.md#storage-access-layer) ·
> [Stock FTPS fixture](../spikes/storage-browser-ftp/README.md#host-storage-access) ·
> [Native Open Copy verification](../spikes/storage-browser-ftp/README.md#native-open-copy-verification-on-2026-11-25)


The archived opt-in path (`PRISENA_STORAGE_BROWSER=1`) provided FTPS
configuration, native Vault password entry, certificate trust, the Mounted
Root Check, Storage Browser listing and Open Copy.
The Local/S3 default keeps FTPS disabled; WP-L removes the old Explorer
fallback without changing protocol opt-in. Following the SFTP rule the
owner accepted on 2026-10-31 ([#912](https://github.com/prisena/prisena/issues/912)),
existing and imported FTPS rows stay as read-only, non-secret settings (an
import never carries a certificate trust record), shown with an explanation
and with every change control disabled. Natively, every mutation that touches
an FTPS Connection or Mount — create, Edit Access, rename or reorder, delete,
add, edit or forget a Mount — and every FTPS command — Check Connection,
Revoke previous, Check Path, certificate confirmation and Dismiss — is refused
with the one existing code `unsupportedConnectionProtocol`. Opening an FTPS
Mount is refused like an HDFS or SFTP one, with
`{"code":"unsupportedProtocol","subject":"ftps"}`. Whole-document export,
import and reset still run: export writes FTPS rows without trust, import
keeps them read-only. On the opt-in path a Parquet file opens, previews and
queries only as a temporary local copy ([Opening files](#opening-files));
nothing reads an FTPS file live.

The owner's D7 decision on the
[Storage Browser map #912](https://github.com/prisena/prisena/issues/912)
sets the boundary: credentials travel only over verified TLS, there is no
downgrade, and Prisena supports neither plaintext FTP nor an anonymous profile.
[ADR-0241](decisions/0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
records the WP11b contract; [ADR-0236](decisions/0236-browse-ftps-through-a-hand-written-tls-only-client.md)
owns the hand-written TLS-only client, its data-connection, completion and
cancellation rules. The [execution plan](research/storage-browser-execution-plan-20261029.md)
owns progress and acceptance gates.

## Evidence

Everything below is source behavior covered by in-crate Rust tests and Bun
tests over fakes: the vault is a test double, the FTPS server is the WP11a
scripted in-process server on loopback with a runtime test PKI, and the
Browser Mock's FTPS preview (`?storageBrowser=mock`) renders the forms and
the trust panel without native sheets, vault or TLS. The WP11a container
harness (`spikes/storage-browser-ftp/`) is protocol-library evidence for the
Driver: its certificate seam on every server and TLS mode of the cohort and
the MLST probe on Pure-FTPd and ProFTPD; it is not application acceptance.
Its capture cases are the same kind of evidence for
[Opening files](#opening-files)
([WP12 verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md)).
Two one-off AppKit probes measured the sheets' wrapping and keys. None of it
is native application acceptance, which
[Local acceptance](LOCAL_ACCEPTANCE.md#ftps-connections-wp11b--owner-smoke-pending)
lists for the owner. Owner rules (D7, the 2026-10-30 protocol-facts rule and
the three 2026-10-31 rules), coordinator recommended defaults and D8
values are marked as such; the D8 values are listed together at the
end. Recommended defaults and D8 values are adopted under the owner's delegated authorization (2026-10-31), revisable by measurement (“已按 owner 授权委托采纳（2026-10-31），可由测量修正”).

## Configuration and durable identity

`ConnectionAccessV1` gains `{ "protocol": "ftps", "config": FtpsConnectionSettingsV1 }`
and `MountedRootScopeV1` gains `{ "protocol": "ftps", "config": FtpsMountedRootSettingsV1 }`
in local settings **V8** and portable settings **V7**
([Application Settings](APPLICATION_SETTINGS.md)). The fields are non-secret:

| Field | Rule (native validation is the authority; the form mirrors it) |
| --- | --- |
| `host` | The SFTP host rule (1–253 ASCII characters: a DNS name of letters, digits, `.`, `-` and `_`, or an IP literal; an IPv6 literal without brackets or zone) that is also a TLS server name rustls accepts: DNS labels of 1–63 characters, not starting or ending with `-`, and a last label that is not all digits unless the host is an IPv4 address. No scheme, user, port or path. |
| `port` | 1–65535; the form defaults to 21 for explicit and 990 for implicit FTPS, and moves the port when the mode changes while it still holds the other mode's default. |
| `mode` | `explicit` (`AUTH TLS` on the control port, RFC 4217) or `implicit` (TLS from the first byte). Neither falls back to plaintext. |
| `username` | The SFTP rule: 1–128 ASCII letters, digits, `.`, `_`, `-`, `@` and `\`, not starting with `-`; it never puts CR, LF or NUL on a control line or a layout character in a native sheet. The anonymous login names `anonymous` and `ftp` (any case) are refused (coordinator recommended default, adopted under the owner's delegated authorization (2026-10-31), revisable by measurement: D7 only rules out an anonymous profile, and refusing `ftp` could refuse a real account). |
| `absolutePath` | A literal absolute path: `/`, or `/` and non-empty components other than `.` and `..`; no trailing `/`, no NUL, CR or LF (an FTP control line cannot carry them), at most 4096 bytes and 256 components (D8 value). It is never normalized or decoded (`%2e%2e` is a name). |

An FTPS Connection's name follows the SFTP rule (shared code): beyond the
common rule (1–256 bytes, no leading or trailing space) it has no control
character (Unicode Cc, C0, DEL and C1 including U+0085), no format character
(Cf), no line or paragraph separator, no space other than U+0020 (U+00A0 and
the typographic spaces) and no default-ignorable code point (U+034F, the
Hangul fillers, variation selectors and the like), since a native sheet shows
the name beside native facts. Combining marks of real scripts stay allowed.
Create, rename and portable import refuse such a name; a local document that
already carries one is preserved as damaged and a portable file is invalid,
so it is never shown. The FTPS and SFTP forms mirror the whole native rule
and refuse first: "Enter a name of 1–256 UTF-8 bytes without leading or
trailing spaces, and without control characters, invisible formatting
characters, line or paragraph separators, spaces other than the ordinary
space, or characters that display as nothing." A Mount name follows the
common rule only ("Enter a name of 1–256 UTF-8 bytes without leading or
trailing spaces or control characters."); it never reaches a native sheet.

A Mount must use its Connection's protocol, and an access edit cannot change
a Connection's protocol. Every FTPS access edit (`replaceFtpsConnectionAccess`)
enters a new password, creating a new Credential Binding and Connection
Revision. Mount create/update writes the path without any remote access; the
Mounted Root Check below is the explicit remote proof.

```json
{ "protocol": "ftps",
  "config": { "schemaVersion": 1, "host": "ftp.example.test", "port": 21,
              "mode": "explicit", "username": "browse" } }
```

## Native password entry

Create or Edit Access submits only the non-secret configuration. The native
authority validates it, then the owner Window shows a native sheet that names
the server (`Server: host:port`) and TLS mode first, from the validated
settings, and then the user, labelled as coming from this Connection's
settings and escaped. It has one secure field, read and cleared inside the
sheet's completion. A password holding CR, LF or NUL is refused before the
vault (`ftpsPasswordUnrepresentable`: "This password contains a line break or
NUL character, which FTP cannot send. Nothing was saved."); an empty one is
invalid input. No path, password byte or provider error crosses to the
WebView.

The password is stored as a distinct **PFTP version 1** vault envelope
([Credential Vault](CREDENTIAL_VAULT.md#ftps-native-password-input--implemented-native-acceptance-pending)),
at most 4096 bytes of password (D8 value). The user name stays in the
settings and is combined with the decoded password only when an operation
with a trusted certificate acquires its material. A first contact reads no
password at all (below).

## Certificate trust

A trust record is part of the local Connection record (`certificateTrust`):
the endpoint host and port, the SHA-256 of the exact end-entity certificate
DER as uppercase hex pairs joined by `:` (the form
`openssl x509 -noout -fingerprint -sha256` prints), the certificate's own
display facts as read when it was confirmed, the **trust epoch** (1 to
2^53−1) and when it was confirmed. It is local only: portable settings have
no trust field, export omits it and import never creates one, so another Mac
confirms the certificate again (recommended default). An access edit to the
same host and port keeps the trusted certificate and epoch, a TLS mode change
included; another host or port starts untrusted.

**Leaf pin only in v1 (recommended default; ADR-0241 item 4).** Prisena
trusts exactly the confirmed certificate. Its names and validity dates are
shown for comparison but not checked, so every renewal stops connections
until the user compares and replaces the pin. System roots (WebPKI with the
system trust store) and user-imported private CAs are deferred to a separate
dependency and policy decision.

**What is decided, and when (WP11b review rulings).** Every operation has
its own leaf verifier. Its first full handshake is the control connection;
every later one is a data connection of that operation (rustls resumes the
control session only under the verifier that made it).

- The verifier decides only after the provider has verified the handshake
  signature with the presented certificate's key (TLS 1.3 CertificateVerify,
  TLS 1.2 signed ServerKeyExchange). rustls checks the certificate and the
  signature in one handshake step, before the client sends anything more, so
  no full handshake completes without that check.
- On the control connection the decision is `Matched` (the pinned
  certificate: the connection continues), `FirstContact` (no pin yet) or
  `Changed` (another certificate, a renewal included); the last two stop the
  connection as `TrustChanged` and are recorded for review. An observation
  therefore proves the server holds the certificate's private key.
- A signature that does not verify, or a certificate that cannot verify a
  TLS handshake at all (an X.509 v1 certificate, an unsupported or too weak
  key), stops the connection as `TrustChanged` with nothing recorded, no
  Last match and nothing to confirm; Check Path names which of the two it
  was. Such a certificate can never be trusted.
- A data connection never reports. It must present exactly the pinned
  certificate the control connection matched, with a valid signature;
  otherwise the operation stops as not qualified (`dataCertificateMismatch`),
  never as a certificate to review: `USER`/`PASS` had already gone over the
  verified control connection, and nothing received on the data connection
  was used.
- Before the control certificate is checked, explicit FTPS has sent `AUTH
  TLS` and the TLS ClientHello, implicit FTPS the ClientHello, and with TLS
  1.3 possibly a compatibility ChangeCipherSpec; after refusing it, Prisena
  closes the connection without guaranteeing a TLS alert. `USER` and `PASS`
  are never sent before the certificate is trusted.
- A first contact reads no password: the operation is admitted with the
  same Binding, trust and capacity checks but never touches the vault, and
  Check Path or Open never asks to unlock the vault before a certificate is
  trusted. A locked vault or a missing password (after a portable import, a
  reset vault) therefore does not hide the server's certificate.

Control decisions go to a native, process-wide observation store, never
persisted. It keeps at most one observation per Connection, under an opaque
reference (`ftps-certificate-observation-` and 32 hex characters from OS
randomness), and only for the Connection's current Binding (Revision,
Binding and trust epoch):

- A report of another Revision or epoch is stale and changes nothing.
- A changed certificate stays until the user confirms or dismisses it; no
  later match, first contact or stale report replaces it.
- Deleting a Connection, editing its access, importing or resetting settings
  drops its observation and match time with the Binding they belonged to.
- At capacity (256 Connections, D8 value) a new observation evicts a first
  contact of another Connection, never a changed certificate; when only those
  remain, the new acquisition is refused before connecting as a limit
  (`ResourceCapacity`).

When the trusted certificate matches, the store keeps the time per Connection
and trust epoch for the panel's **Last match**. The first match of an epoch,
and then at most one match a minute per Connection (60 s, D8 value), emits
the registry-changed hint. The registry projection shows an observation only
while it belongs to the Connection's current Revision, endpoint and trust
epoch.

The facts are read from the certificate DER by a hand-written, display-only
reader on the existing crate graph: subject and issuer (in DER order),
subject alternative names (DNS, IP, email and URI) and the validity period in
UTC. None of these facts affects trust. Every string the server chose leaves
the reader in one safe form, which the observation, the trust record (its
admission accepts nothing else), the panel and the native sheet all show:

- printable ASCII (U+0021–U+007E) stays, except `\`, shown as `\\`;
- a space stays only alone between two other characters; a leading,
  trailing or repeated space becomes `\u{0020}`;
- every other character (control, format, combining or invisible
  characters, other spaces, any non-ASCII letter) becomes `\u{…}` with its
  code point;
- in a subject or issuer, RFC 4514's specials (`,` `+` `"` `<` `>` `;` and a
  leading `#`) are backslash-escaped, so one value can never read as more
  relative distinguished names (`CN=a\, O=b` is one value).

The bounds apply after escaping (D8 values): a subject or issuer is cut at
512 bytes and marked `... (truncated)` without splitting an escape, at most
16 alternative names are shown and the rest counted as "not shown", and
input above 64 KiB shows the fingerprint only.

| State | What happens |
| --- | --- |
| No certificate trusted | The first connection stops at the TLS certificate (`TrustChanged`), before `USER`/`PASS`, without reading the password. |
| First contact observed | The panel shows the server, TLS mode, SHA-256 fingerprint and the certificate's fields. **Verify certificate…** opens the native sheet. |
| Trusted | Connections continue while the server presents this exact certificate; the panel shows when it last matched in this process. |
| Changed | Connections stop before `USER`/`PASS`. The panel and sheet show the trusted and the presented certificate side by side; only an explicit **Compare and replace…** replaces it. |

While a current observation is unresolved, acquisition itself refuses
(`TrustUnresolved` → `TrustChanged`) without connecting: neither a retry, a
new gesture, a refresh nor background calibration can reach the server, and
nothing is ever re-trusted automatically.

The WebView can only name an observation: `confirm_ftps_certificate` takes the
expected document revision, Connection ID and opaque observation ID, and the
reply must name that Connection. The native authority freezes the
observation and the sheet shows, first and in fixed rows, the configured
server and TLS mode and the SHA-256 fingerprint — for a change, the trusted
and the presented fingerprint — then the presented certificate's own fields
and, for a change, the trusted certificate's recorded fields, labelled as
fields the server chose. Only below them, under "From this Connection's
settings (not verified)", come the Connection name and user, escaped. Its
guidance states what was sent before the check for the configured mode
(explicit: "Before checking this certificate, Prisena sent AUTH TLS and the
TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec;
it then closed the connection, without guaranteeing a TLS alert. No user
name or password is sent until you trust a certificate."; implicit: the same
without `AUTH TLS`). Every wrapped value continues at column 17, right of the
value column (labels start at column 0, values at column 15), so no text can
lay itself out as a fact row; an AppKit probe measured no wrapped row left of
column 17. Return and Escape cancel (a zero-size button takes Escape, which
NSAlert would otherwise drop once Cancel takes Return), and only the button
trusts. The SFTP host-key sheet shares this facts view and these keys. The
commit rechecks the document
revision, observation identity, Connection Revision, endpoint and trust
epoch, then writes the new trust record through the settings OCC with epoch
+ 1. **Dismiss** (`clear_ftps_certificate_observation`) removes the
observation without trusting it and rebinds the Connection's Roots, so the
next gesture connects and is checked again against the same (or no) pin. A
new trust epoch is a new Binding revision: the registry listener moves each
activated Root to `Rebinding(AwaitingActivation)` (D4), and the next in-Root
gesture installs the new Binding with the new pin.

When the named observation is no longer the Connection's current one, or
stops being current while the sheet is open, confirming and dismissing both
fail with `ftpsCertificateObservationStale` ("The certificate observation is
no longer current. Check the path again to see the server's certificate.")
and trust nothing. A settings document that changed meanwhile fails with
`staleSettingsDocumentRevision` ("The settings changed in the meantime,
perhaps in another window. This action changed nothing; review the current
settings and try again.", the shared sentence every Connections action now
uses). When the native sheet cannot be presented, confirming fails with
`ftpsCertificateSheetUnavailable` ("The native certificate sheet could not be
shown."). Any other code reads as the shared generic sentence "The action
could not be completed. The Connections view shows the current state.",
because it can follow a committed trust record (for example when publishing
the change fails); the panel rereads the registry either way. No path shows
a raw code.

## Browsing on the opt-in Storage Browser

Opening an FTPS Mount binds a `remoteDirectory` Workspace Root with transport
`ftpsPinnedCertificate`; the frontend reads the protocol from that transport,
never from the kind. The transport says the certificate is checked before
sign-in, not that one is already confirmed. The mount is memory-only: no
connection, vault read or client; the explicit open gesture may only unlock
the vault, and only once a certificate is trusted. Each finite operation
with a trusted certificate then acquires its own password from the original
Binding (recommended default) and opens one control connection and its data
connection, which it settles and closes, so no secret is kept for the Mount's
lifetime; a first contact acquires nothing. Acquisition also returns the
registry's pin for the Binding's epoch; an operation whose Driver applies
another pin refuses (`ContinuationInvalid`) and the Root rebinds. While the
vault is locked, or the password is missing, every new pinned FTPS operation
— gestures included — pauses or is refused as `CredentialUnavailable`; the
Explorer then says "Unlock the credential vault in Connections, or enter the
credential again there if it is missing; refreshing until then is refused."
and offers **Open Connections**, and the vault-changed hint resumes it. An
operation that already acquired its password finishes; a pin replaced
between its acquisition and its handshake still applies its Driver's earlier
pin to that operation (a remaining risk in ADR-0241).

FTP cannot continue a listing across connections, so every calibration is a
new finite operation and a RestartOnly pass. Calibration is
`BudgetedWhileActivated` with FTPS floors (D8 values, adopted
2026-10-31): visible and foreground 60 s, expanded 300 s, other interests 600 s.

**Recovery backoff (owner rule of 2026-10-31, as for SFTP).** After the n-th
consecutive failed operation a Root waits min(floor × 2^(n−1), max(floor,
30 min)) from its calibration floor; one success resets it.

**Connection-attempt budget (owner rule of 2026-10-31, as for SFTP).** Each
Connection makes at most **4 connection attempts per minute** (the Binding's
existing budget, ADR-0238). The attempt is counted when the Driver's
Authenticate step is admitted, before DNS, TCP or TLS, so a first contact, a
changed certificate and a failed connection count as much as a successful
sign-in. Background work cannot take the last attempt of the current minute
(enforced where the attempt is debited). A refused attempt waits for the
minute: the Explorer says "Each Connection makes at most 4 connection attempts
per minute: refresh after that minute or wait for a later automatic check".

The Explorer labels the Root **FTPS** and its summary discloses that each
refresh opens a new TLS connection and signs in again, that it mirrors what
the server last reported, that same-name replacements are not detected and
that files open as a temporary copy on this Mac (up to 512 MiB). Its pauses read "Paused: {reason}."
with FTPS's own reasons:

- `TrustChanged`: "the server's certificate could not be verified; review it
  in Connections" — true for a first contact, a change, a key not proven and
  an unusable certificate alike (the Explorer never says the certificate
  changed); the recovery line adds that Connections shows which and Check
  Path names the exact reason.
- `unknownCause`: "the cause is not known (FTP gives one 550 reply for a
  missing path and a refused one alike, and a folder whose mounted path or
  Connection was removed pauses this way too)" — it never claims that a 550
  arrived.
- The connection-attempt budget behind a limit: "Each Connection makes at
  most 4 connection attempts per minute: refresh after that minute or wait
  for a later automatic check. Other limits clear when capacity frees up."
- NotQualified: "Not browsable over FTPS: {reason}.", with "the server offers
  no MLSD machine listing, and Prisena never parses LIST" or "the server
  refused TLS (AUTH TLS) or data-channel protection (PBSZ/PROT P), or a data
  connection presented another certificate than the trusted one; Check Path
  in Connections tells which" (the contract's `tlsListingNotQualified`
  covers all three; Check Path tells them apart).

A completed listing is at most `ServerReported` (mirror semantics). Since the
WP11b review the shared core tells two limited ends apart: the server's own
truncation notice ends the Pass as Partial (server truncation: "Showing
{count} items. The server said it truncated this listing even though it
ended normally (226); names beyond its limit are not shown. Listing again
starts over."), while names Prisena cannot represent or lines it cannot read
end it as Partial (unrepresentable entries: "Showing {count} items. The
listing ended normally (226), but Prisena omitted names it cannot represent
or lines it cannot read (counted below). Listing again starts over.").
Neither is ever complete. Application qualification stays `NotQualified`
until native acceptance. A file is never opened in place: Parquet rows offer
**Open Copy** instead ([Opening files](#opening-files)), and other rows offer
nothing. Recognition uses declaration extension hints only; browsing reads no
file byte.

## Opening files

**Open Copy** uses Host Storage Access on the remote development build.
[Captured copy contract](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)
Prisena never reads an FTPS file live: every range would need a new TLS data
connection, an abort and, because an aborted control connection is retired, a
new sign-in, so live FTPS reading is not qualified. Instead the Host copies
the file once into a temporary, unnamed file on this Mac, and Open, Preview,
Page detail, Page bytes and read-only SQL then read only that copy, through
the same local descriptor path as a local file. Only plugins that declare the
captured-copy source accept it, and Parquet alone does. The Explorer row says
"Copies {size} to a temporary file on this Mac, then opens the copy"; Enter,
double-click, the context menu's **Open Copy** and dragging to a Pane do the
same.

One Open Copy:

1. Needs a trusted certificate. Without one it reads no password and asks
   for no unlock; a certificate awaiting review refuses before any connection:
   "The server’s host key or certificate needs review in Connections before a
   copy can be made."
2. Is an explicit gesture, so with a locked vault it shows the native
   **Unlock credentials** sheet; canceling it copies nothing.
3. Acquires the original Binding's password once and opens one new control
   connection with browsing's TLS-only setup (`PBSZ 0`/`PROT P` before
   `USER`/`PASS`). It counts as one of the Connection's 4 connection attempts
   per minute and holds one of the Connection's two operation permits, which
   browsing shares.
4. Sends `TYPE I`, then `MLST` of the file, which must name a file with its
   size and modification time (a server without `modify` is refused: "The
   server did not report the modification facts needed to check the copy.";
   there is no `MDTM` fallback), and `SIZE` when FEAT offers it. A `unique`
   fact is recorded when present.
5. Opens exactly one EPSV data connection (never PASV) to the control peer;
   it must resume the control connection's TLS session and present the
   trusted certificate. It sends one `RETR` from the start of the file, never
   `REST`.
6. Counts the transfer complete only after the data connection's TLS
   `close_notify`, its end and a 226/250 reply, with exactly the `SIZE` bytes
   when `SIZE` exists. Without `SIZE` the length basis is the authenticated
   end of the stream, and the full 512 MiB limit is reserved until then. A
   bare TCP end, 426/451 or more bytes than stated fail the copy.
7. Repeats `MLST` and `SIZE` after the transfer; size, modification time and
   `unique` must not have changed ("The server file changed during copying.
   Refresh the folder and try Open Copy again."). Then `QUIT`.
8. Hands the copy to the Parquet Worker only while the Connection's Revision,
   Binding and certificate trust epoch are still the ones it signed in with,
   exactly as for SFTP: an edit or trust change refuses it, deleting or
   revoking the Connection stops it, and a vault lock does not.

Cancel closes the data connection first, then sends `ABOR`, waits for the
`NOOP` sentinel and sends `QUIT`, or retires the control connection when it
cannot be synchronized (ADR-0236 item 7). Revocation closes both sockets.
The Opening Tab reports delivered bytes and shows the total when binary
`SIZE` established it.

Storage, release, labels, Copy Again, focusing an open copy and the bounds are
those of SFTP ([SFTP Opening files](SFTP_CONNECTIONS.md#opening-files)): an
owner-only directory under the per-user temporary directory, an unlinked
owner-only file, a read-only descriptor for the Worker, no persistence; 512 MiB
per copy, 2 GiB of live copies, 2 copies in progress per process and 1 per
Connection credential Binding, at least 2 GiB of free space left, a 10-minute
wall; all D8 values
adopted under the owner's delegated authorization (2026-10-31), revisable by
measurement. The FTPS-specific D8 values are a 64 KiB read buffer and a
ciphertext allowance of twice the admitted body limit plus the handshake
allowance; more ciphertext fails the copy as a protocol error. A copy
Document says **Copy · FTPS**, with the server's modification time at the
precision its `MLST` reported. The same limits apply: a copy proves only the
bytes received, and a same-size rewrite within that precision, or a same-size,
same-time replacement, can go undetected. The server sees an ordinary
download in its logs.

## Checks

**Check Connection** for FTPS is local only (`localConstructionOnly`,
recommended default as for SFTP): it decodes the exact PFTP envelope. It makes
no network connection; its notice says it checked this Mac only and points to
Check Path.

**Check Path** (`check_ftps_mounted_root`) is the remote proof: one finite,
budgeted Driver operation through the core's launch, authority and settlement
machinery, outside any Window. It opens one control connection, types the
Mount path with `MLST` (its one fact line parsed with the MLSD fact rules;
the pathname the server echoes is ignored) and, for a directory, lists it
once with `MLSD`, reading at most the first batch of 500 names plus one
look-ahead name, within 20 s (D8 values). The look-ahead shows whether a
full first batch was the whole listing. It reads no file content and counts
one connection attempt like any FTPS operation. Its reply echoes the Mount's
literal path. Results (the sentences are the panel's own):

| Outcome | Meaning |
| --- | --- |
| `directory`, `serverReported` | "The server listed this path as a directory." and "Its listing of {count} names ended with an authenticated end (TLS close_notify on the data connection, then a 226 or 250 reply): this is what the server reported." |
| `directory`, `knownTruncated` | The same legal end, "but it is not a complete server report:" followed by "The server's completion reply said it truncated the listing." and/or "Prisena omitted names it cannot represent or lines it cannot read: {count}." (the check uses the Browser's completion rule, omissions included) |
| `directory`, `firstBatchOnly` | "Only the first {count} names were read; more names followed them." Only the check's own limit stopped a listing still running normally. |
| `notDirectory` | MLST typed the path as something else, with its entry kind, and it was not listed: "MLST names this path as a file, not a directory, so it was not listed."; a symbolic link: "MLST names this path as a symbolic link: the server reports links its own way, and Prisena does not verify where it points. It was not listed."; another type, or none. |
| `interrupted` | "The listing did not end with an authenticated end (TLS close_notify on the data connection, then 226 or 250): the data connection ended early or the transfer failed, so the list may be incomplete." and "Names received before that: {count}. Nothing about the folder's contents is claimed." Never a success, also within the first batch. |
| `indeterminate` | "The server refused to type or list this path (550). FTP answers 550 for a missing path and a refused one alike, so nothing is proven." (530: "The server refused this path for this user (530).") A server that cannot answer MLST is listed as before. |
| `notQualified` | The Driver's finding: `machineListingUnavailable` (no MLSD; LIST is never parsed), `tlsRefused` (`AUTH TLS` refused; only `AUTH TLS` was sent), `dataProtectionRefused` (`PBSZ 0`/`PROT P` refused before sign-in; no `USER`/`PASS` sent) or `dataCertificateMismatch` ("A data connection presented another certificate than the trusted one, or could not prove it holds that certificate's key. The user name and password had already gone over the verified control connection; nothing received on the data connection was used, and nothing was trusted. Check the server's TLS configuration."). |
| `refused` | Stopped before the path, with one closed cause and its own sentence (below). |

| `refused` cause | Sentence |
| --- | --- |
| `certificateObserved` | "The check stopped at the control connection's certificate, before the user name or password was sent. Review the certificate above." |
| `certificateAwaitingReview` | "A certificate awaits review, so the server was not contacted. Review it above." |
| `certificateKeyNotProven` | "The handshake signature did not verify with the certificate's key, so the server did not prove that it holds the certificate's private key. Nothing was offered to trust, and the user name and password were not sent." |
| `certificateUnusable` | "The server's certificate cannot verify a TLS handshake (for example an X.509 v1 certificate), so it cannot be trusted. Nothing was offered to trust, and the user name and password were not sent." |
| `passwordUnavailable` | "This Connection has no usable password. Use Edit Access to enter it." |
| `vaultLocked` | "The credential vault is locked. Unlock it and check again." |
| `signInRefused` | "The server refused the sign-in. Use Edit Access to enter the password again." |
| `endpointUnavailable` | "The server could not be reached, or answered with a temporary (4xx) reply. Try again later." |
| `attemptBudget` | "This Connection has used its 4 connection attempts for this minute; first contacts, certificate changes and failed connections count too. Try again after the minute." |
| `requestRate` | "This Connection reached its request limit for this minute. Try again after the minute." |
| `capacity` | "Prisena's own capacity for concurrent work was full. Try again shortly." |
| `protocolLimit` | "The server's replies exceeded Prisena's protocol limits, so the check stopped." |
| `observationCapacity` | "Too many server certificates await review, so no new one could be kept and the server was not contacted. Review or dismiss the certificates waiting in Connections." |
| `timedOut` | "The check reached its time limit." |
| `connectionChanged` | "The Connection changed during the check. Check again." |
| `requestRefused` | "The server refused a request the check needs (for example the listing command or a passive data connection)." |
| `other` | "The check stopped before reaching the path." |

Every failure code the command returns has copy (`vaultCanceled`: "The
credential vault stayed locked, so the path was not checked."; a stale
Revision, an unknown Mount or Connection, an invalid request and
`ftpsMountedRootCheckUnavailable` have their own sentences) and anything else
falls back to a generic sentence; no raw code is shown.

The UI shows the FTP limits beside every result: no file content was read;
FTP paths are strings the server resolves, so the check cannot prove an
intermediate directory is not replaced later; a listing that ends normally is
at most what the server reported; and FTP has no object identity across
connections, so a same-name replacement is not detected. A result is shown
only while the Revision, trust epoch, Mount and path the check used are
current; a stop at the certificate is retired once that observation is
confirmed or dismissed. Leaving a Connection's detail while a check runs
does not hold the sidebar: the check releases its busy state when it
settles, never another task's.

## D8 values (adopted 2026-10-31)

The owner adopted every D8 value below under delegated authorization on
2026-10-31 (“已按 owner 授权委托采纳（2026-10-31），可由测量修正”); measurement may revise them.

Calibration floors 60 s (visible and foreground), 300 s (expanded) and 600 s
(other interests); a one-attempt foreground reserve; the Mounted Root Check's
20 s wall, two batch steps and 500 + 1 names; two concurrent operations per
Binding; the observation store's 256-Connection capacity and 60 s match-hint
throttle; the certificate display bounds (64 KiB of DER, 512 bytes per name,
16 alternative names); the 4096-byte password; the 4096-byte and
256-component Mount path; and the trust epoch range (1 to 2^53−1). Open
Copy's D8 values are listed under [Opening files](#opening-files). The
recovery cap of 30 minutes and the 4 connection attempts per minute are the
owner's 2026-10-31 rules, not D8 values.

## Not implemented

Reading FTPS files live (not qualified), copies above 512 MiB, directories
and tables, resumed copies and
Open Copy on the default path ([Opening files](#opening-files)); system-root or private
CA trust; renewal-tolerant pins; plaintext FTP, anonymous access and LIST
parsing (excluded by D7 and ADR-0236); exporting trust records; separate
Explorer reasons for refused TLS, refused data protection and a data
certificate mismatch (a contract change request); a container-harness
certificate rotation at one address against a real server (the harness pins
another certificate, which is what a rotation looks like to the Driver; a
rotation at one address is covered by the scripted server).
