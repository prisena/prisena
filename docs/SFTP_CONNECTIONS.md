# SFTP Connections, credentials and host-key trust

**SFTP configuration, native vault-static credential entry, host-key trust,
the Mounted Root Check and Storage Browser listing are implemented on the
opt-in path (`PRISENA_STORAGE_BROWSER=1`); native acceptance is pending.**
The default (legacy) path has no SFTP: it preserves saved SFTP settings, shows
them read-only with an explanation, and refuses every SFTP mutation, Check,
trust command and mount as `unsupportedConnectionProtocol`. Opening, previewing
or querying an SFTP file is not implemented (WP12).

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
lists for the owner. Proposed numbers are marked as D8 proposals pending owner
review.

## Configuration and durable identity

`ConnectionAccessV1` gains `{ "protocol": "sftp", "config": SftpConnectionSettingsV1 }`
and `MountedRootScopeV1` gains `{ "protocol": "sftp", "config": SftpMountedRootSettingsV1 }`
in local settings **V7** and portable settings **V6**
([Application Settings](APPLICATION_SETTINGS.md)). The fields are non-secret:

| Field | Rule (native validation is the authority; the form mirrors it) |
| --- | --- |
| `host` | 1–253 ASCII letters, digits, `.`, `-`, `_`, `:` (an IPv6 literal without brackets). No scheme, user, port, path, alias or proxy. |
| `port` | 1–65535; the form defaults to 22. |
| `username` | 1–256 UTF-8 bytes without control characters. |
| `authentication` | `password` or `openSshPrivateKey`: which native sheet collects the secret. |
| `absolutePath` | A literal absolute path: `/`, or `/` and non-empty components other than `.` and `..`; no NUL, no trailing `/`, at most 4096 bytes and 256 components. It is never normalized or decoded (`%2e%2e` is a name). |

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
the exact `user@host:port` the registry validated — the presenter chooses
none of these facts:

- **Password:** one secure field, read and cleared inside the sheet's
  completion.
- **OpenSSH private key:** a confirmation sheet, then a same-owner file picker.
  The selected file is read once, off the main thread, through the Host's
  no-follow standalone-file policy: a regular file of 64 B to 16 KiB whose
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
Mac confirms the key again (recommended default, owner may change). An access
edit to the same host and port keeps the trusted key and epoch; another host
or port starts untrusted.

Every key exchange reports its observed key and the Driver's decision
(`Matched`, `FirstContact`, `Changed`, `CertificateRefused`) to a native,
process-wide observation store. It keeps, per Connection, the latest
actionable observation under an opaque reference
(`sftp-host-key-observation-` and 32 hex characters from OS randomness) and
when the current trusted key last matched. It holds at most 256 Connections'
observations (D8 proposal), is never persisted, and its change hint emits the
registry-changed event without blocking the Driver. The registry projection
shows an observation only while it belongs to the Connection's current
Revision, endpoint and trust epoch.

| State | What happens |
| --- | --- |
| No key trusted | The first connection stops before authentication (`TrustChanged`); nothing is sent to the server. |
| First contact observed | The panel shows host:port, algorithm and `SHA256:` fingerprint. **Verify fingerprint…** opens the native sheet. |
| Trusted | Connections continue while the server presents this key; the panel shows when it last matched in this process. |
| Changed | Connections stop. The panel and sheet show the trusted and the presented key side by side; only an explicit **Compare and replace…** replaces it. |
| Certificate | Refused: v1 trusts no certificate authority, so it can never be confirmed (`sftpHostKeyNotConfirmable`). |

While a current observation is unresolved, acquisition itself refuses
(`TrustUnresolved` → `TrustChanged`) without connecting: neither a retry, a
new gesture, a refresh nor background calibration can reach the server, and
nothing is ever re-trusted automatically.

The WebView can only name an observation: `confirm_sftp_host_key` takes the
expected document revision, Connection ID and opaque observation ID. The
native authority freezes the observation's facts, the sheet shows them
natively (Connection, host:port, user, algorithm, fingerprint, and for a
changed key the trusted one), Return cancels and only the button trusts. The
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
`sshPinnedHostKey`. The mount is memory-only: no connection, vault read or
client; the explicit open gesture may only unlock the vault. Each finite
operation then acquires its own material from the original Binding
(recommended default, owner may change) and makes one SSH connection, so no
secret is kept for the Mount's lifetime. Consequently, while the vault is
locked, every new SFTP operation — gestures included — pauses as
`CredentialUnavailable` with the unlock path shown, and the vault-changed hint
resumes it. This differs from S3, whose gestures reuse the mounted AccessLease
Generation ([ADR-0239](decisions/0239-complete-storage-browser-native-integration-seams.md),
WP9). An operation that already acquired its material finishes.

Every acquisition rechecks the live registry: a changed Revision, Mount path
or trust epoch fences the Root into Rebinding. SFTP v3 cannot continue a
listing across connections, so every calibration is a new finite operation
with a new connection and login and a RestartOnly pass. Calibration is
`BudgetedWhileActivated` with SFTP floors (D8 proposals pending owner review):
visible and foreground 60 s, expanded 300 s, other interests 600 s. After a
failed operation, recovery waits at least the same floor; a launch the login
budget refuses waits for the 60 s credential interval. Each login debits the
Binding's shared budget (four per minute, ADR-0238): the Driver's Authenticate
dispatch debits it, a launch debits only the request rate, and a non-gesture
launch leaves one login of the current interval for explicit work.

The Explorer labels the Root **SFTP** and its summary discloses that each
refresh signs in again and that same-name replacements are not detected.
Completed listings are at most `ServerReported`; application qualification
stays `NotQualified` until native acceptance. SFTP has no object identity or
containment proof, so Browser Open refuses SFTP rows
(`storageBrowserOpenUnavailable`). Recognition uses declaration extension
hints only; no file byte is read.

## Checks

**Check Connection** for SFTP is local only (`localConstructionOnly`): it
decodes the exact PSSH envelope for the configured method and admits a key's
header. It makes no network connection and proves nothing about the server.

**Check Path** (`check_sftp_mounted_root`) is the remote proof: one finite,
budgeted Driver operation through the core's launch, authority and settlement
machinery, outside any Window. Below `/` it is one LSTAT of the mount path in
its parent (a `PathResolvable` probe); for `/`, which has no parent, it is one
OPENDIR and one READDIR batch. It reads no file content, is capped at 20 s and
one batch (D8 proposal) and debits one login like any SFTP operation. Results:

| Outcome | Meaning |
| --- | --- |
| `directory` | The server reported a directory (proof `lstat` or `opendir`). |
| `notDirectory` | Another kind (file, link, special): not browsable. |
| `indeterminate` | The server refused the request: NO_SUCH_FILE also covers a missing parent, a non-directory or a link loop in SFTP v3, so absence is not proven; PERMISSION_DENIED is shown as such. |
| `refused` | Stopped before the path: host key, credential, sign-in, endpoint, timeout or the login budget (`limit`). A key it observes awaits confirmation. |

A normal result is at most server-reported: SFTP v3 has no inode, a same-name
replacement is not detectable, and a client-side LSTAT cannot prove that no
intermediate directory is replaced later. The UI shows this beside every
result and only while the Revision and trust epoch the check used are current.

## Not implemented

Native acceptance; SFTP Open, Preview and SQL (WP12); known_hosts import,
certificate authorities, several keys per host, ssh-agent, keyboard-interactive
or one-time codes; exporting trust records; a container-harness host-key
rotation scenario at application level (the WP10a harness covers the Driver).
