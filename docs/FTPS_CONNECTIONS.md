# FTPS Connections, credentials and certificate trust

**FTPS configuration, native vault-static password entry, certificate trust,
the Mounted Root Check and Storage Browser listing are implemented on the
opt-in path (`PRISENA_STORAGE_BROWSER=1`); native acceptance is pending.**
The default (legacy) path has no FTPS Driver. Following the SFTP rule the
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
keeps them read-only. Opening, previewing or querying an FTPS file is not
implemented (WP12).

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
Driver, including its certificate reporting; it is not application
acceptance. None of it is native application acceptance, which
[Local acceptance](LOCAL_ACCEPTANCE.md#ftps-connections-wp11b--owner-smoke-pending)
lists for the owner. Owner rules, recommended defaults and D8 proposals are
marked as such.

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
| `username` | The SFTP rule: 1–128 ASCII letters, digits, `.`, `_`, `-`, `@` and `\`, not starting with `-`; it never puts CR, LF or NUL on a control line or a layout character in a native sheet. The anonymous login names `anonymous` and `ftp` (any case) are refused (recommended default: D7 provides no anonymous profile). |
| `absolutePath` | A literal absolute path: `/`, or `/` and non-empty components other than `.` and `..`; no trailing `/`, no NUL, CR or LF (an FTP control line cannot carry them), at most 4096 bytes and 256 components. It is never normalized or decoded (`%2e%2e` is a name). |

An FTPS Connection's name follows the SFTP rule: beyond the common 256-byte
name rule it has no control (Unicode Cc, C0 and C1 included), format (Cf) or
line or paragraph separator character. Create, rename and portable import
refuse one; a local document that already carries one is preserved as
damaged and a portable file is invalid, so it is never shown.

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
([Credential Vault](CREDENTIAL_VAULT.md#ftps-native-password-input--implemented-native-acceptance-pending)).
The user name stays in the settings and is combined with the decoded password
only when an operation acquires its material.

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

Before a pin exists, the Driver refuses every presented certificate at the
control handshake (`TrustChanged`) and reports it. At that point explicit FTPS
has sent `AUTH TLS` and the TLS ClientHello, implicit FTPS only the
ClientHello, then the refusal alert; `USER` and `PASS` are never sent before
the certificate is trusted. Every leaf decision (`Matched`, `FirstContact`,
`Changed`) goes to a native, process-wide observation store, never persisted.
It keeps at most one observation per Connection, under an opaque reference
(`ftps-certificate-observation-` and 32 hex characters from OS randomness),
and only for the Connection's current Binding (Revision, Binding and trust
epoch):

- A report of another Revision or epoch is stale and changes nothing.
- A changed certificate stays until the user confirms or dismisses it; no
  later match, first contact or stale report replaces it.
- Deleting a Connection, editing its access, importing or resetting settings
  drops its observation and match time with the Binding they belonged to.
- At capacity (256 Connections, D8 proposal) a new observation evicts a first
  contact of another Connection, never a changed certificate; when only those
  remain, the new acquisition is refused before connecting as a limit
  (`ResourceCapacity`).

When the trusted certificate matches, the store keeps the time per Connection
and trust epoch for the panel's **Last match**. The first match of an epoch,
and then at most one match a minute per Connection (60 s, D8 proposal), emits
the registry-changed hint. The registry projection shows an observation only
while it belongs to the Connection's current Revision, endpoint and trust
epoch.

The facts are read from the certificate DER by a hand-written, display-only
reader on the existing crate graph: subject and issuer (in DER order, at most
512 bytes, marked when cut), subject alternative names (DNS, IP, email and
URI; at most 16, the rest counted as "not shown"), and the validity period in
UTC. Input above 64 KiB shows the fingerprint only; every character that
could break or reorder a line in a native sheet is escaped as `\u{…}`. None of
these facts affects trust.

| State | What happens |
| --- | --- |
| No certificate trusted | The first connection stops at the TLS certificate (`TrustChanged`), before `USER`/`PASS`. |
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
guidance states what was sent before the check for the configured mode.
Return cancels and only the button trusts. The commit rechecks the document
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
`staleSettingsDocumentRevision` ("The settings changed before the certificate
could be trusted. Nothing was trusted; verify the certificate again."). When
the native sheet cannot be presented, confirming fails with
`ftpsCertificateSheetUnavailable` ("The native certificate sheet could not be
shown."). Any other failure reads "The certificate action did not complete.
The panel shows this Connection's current certificate trust.", because it can
follow a committed trust record (for example when publishing the change
fails); the panel rereads the registry either way.

## Browsing on the opt-in Storage Browser

Opening an FTPS Mount binds a `remoteDirectory` Workspace Root with transport
`ftpsPinnedCertificate`; the frontend reads the protocol from that transport,
never from the kind. The transport says the certificate is checked before
sign-in, not that one is already confirmed. The mount is memory-only: no
connection, vault read or client; the explicit open gesture may only unlock
the vault. Each finite operation then acquires its own password from the
original Binding (recommended default) and opens one control connection and
its data connection, which it settles and closes, so no secret is kept for
the Mount's lifetime. Acquisition also returns the registry's pin for the
Binding's epoch; an operation whose Driver applies another pin refuses
(`ContinuationInvalid`) and the Root rebinds. While the vault is locked,
every new FTPS operation — gestures included — pauses or is refused as
`CredentialUnavailable`; the Explorer then says to unlock the credential vault
in Connections and offers **Open Connections**, and the vault-changed hint
resumes it. An operation that already acquired its password finishes; a pin
replaced between its acquisition and its handshake still applies its
Driver's earlier pin to that operation (a remaining risk in ADR-0241).

FTP cannot continue a listing across connections, so every calibration is a
new finite operation and a RestartOnly pass. Calibration is
`BudgetedWhileActivated` with FTPS floors (D8 proposals pending owner
review): visible and foreground 60 s, expanded 300 s, other interests 600 s.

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
that opening files is not available yet. Its pauses use FTPS's own words: a
certificate to review in Connections (native reports a first contact and a
change alike as `TrustChanged`, so the Explorer never says the certificate
changed; the Connections view tells them apart), the connection-attempt
budget behind a limit, a 550 that FTP uses for a missing path and a refused
one alike, and NotQualified reasons: no MLSD machine listing (LIST is never
parsed), and TLS or data-channel protection refused before sign-in (the
contract's `tlsListingNotQualified` covers both; Check Path tells them
apart). A completed listing is at most `ServerReported` (mirror semantics); a
recognized truncation notice makes it a Partial traversal (server truncation),
never complete. Application qualification stays `NotQualified` until native
acceptance. FTP has no cross-connection object identity, so FTPS rows offer no
Open (WP12) and Browser Open refuses them natively
(`storageBrowserOpenUnavailable`). Recognition uses declaration extension
hints only; no file byte is read.

## Checks

**Check Connection** for FTPS is local only (`localConstructionOnly`,
recommended default as for SFTP): it decodes the exact PFTP envelope. It makes
no network connection; its notice says it checked this Mac only and points to
Check Path.

**Check Path** (`check_ftps_mounted_root`) is the remote proof: one finite,
budgeted Driver operation through the core's launch, authority and settlement
machinery, outside any Window. It opens one control connection and lists the
Mount path itself with MLSD, stopping after one native batch of names (500)
or the listing's legal end, whichever comes first, capped at 20 s (D8
proposals). It reads no file content and counts one connection attempt like
any FTPS operation. Its reply echoes the Mount's literal path. Results:

| Outcome | Meaning |
| --- | --- |
| `directory` | The server listed the path as a directory, with the names counted and a completeness: `serverReported` (the listing ended with TLS `close_notify` and a 226/250 within the first batch), `knownTruncated` (it ended, but the server said it truncated the listing or some names could not be represented) or `firstBatchOnly` (more names followed the first batch). |
| `indeterminate` | The server refused to list the path: 550 covers a missing path, a non-directory and a refusal alike, and 530 is shown as a permission refusal; nothing is proven. |
| `notQualified` | The server cannot be browsed in v1, with the Driver's finding: `machineListingUnavailable` (no MLSD), `tlsRefused` (`AUTH TLS` refused; only `AUTH TLS` was sent) or `dataProtectionRefused` (`PBSZ 0`/`PROT P` refused before sign-in; no `USER`/`PASS` sent). |
| `refused` | Stopped before the path: certificate (before `USER`/`PASS`), credential, sign-in, endpoint, timeout, a refused listing request (for example no usable passive mode) or the connection-attempt budget (`limit`). A certificate it observes awaits confirmation. |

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

## Not implemented

Native acceptance; FTPS Open, Preview and SQL (WP12); system-root or private
CA trust; renewal-tolerant pins; plaintext FTP, anonymous access and LIST
parsing (excluded by D7 and ADR-0236); exporting trust records; separate
Explorer reasons for refused TLS and refused data protection (a contract
change request); a container-harness certificate rotation against a real
server (the harness covers first contact and a mismatched pin; rotation at
one address is covered by the scripted server).
