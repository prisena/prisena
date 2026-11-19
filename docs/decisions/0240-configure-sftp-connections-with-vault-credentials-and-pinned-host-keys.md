# ADR-0240: Configure SFTP Connections with vault credentials and pinned host keys

> **Conditional session reuse, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) lets the SFTP operations of one Connection Revision and trust epoch share a connection once the condition in ADR-0237's preface is met. Item 7's rule that no secret is retained survives: each new connection reads its material from the vault, and the session keeps only the authenticated connection. Vault Lock closes the session, so later operations still need the vault unlocked. The unchanged connection-attempt budget is then spent per connection, not per operation. Host-key pins and the trust sheet are unchanged. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

> **WP-F implementation candidate, 2026-11-03:** [ADR-0253](0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md) preserves SFTP behind explicit `PRISENA_STORAGE_BROWSER=1` when Local/S3 become default. Its merge/native gates remain open. The original decision body below is unchanged.

- **Date:** 2026-10-31
- **Status:** Accepted. On 2026-10-29 the owner decided D6 on the
  [Storage Browser map #912](https://github.com/prisena/prisena/issues/912):
  SFTP authenticates only with vault-static credentials (an OpenSSH private
  key with an optional passphrase, or a password), never ssh-agent,
  `~/.ssh/config`, default keys, the system Keychain or environment
  variables; first contact needs explicit fingerprint confirmation; a changed
  key stops connections until it is verified. This record states the WP10b
  contract that implements that decision. On 2026-10-31 the owner accepted
  three of its rulings on #912: exponential recovery backoff and the
  connection-attempt budget (item 10) and read-only SFTP rows on the legacy
  path (item 8), each marked owner-accepted below. The owner has not
  separately reviewed the other recommended defaults (items 3 and 7), the
  local-only Connection Check (item 9) or the other D8 numbers, which remain
  proposals; native application acceptance is pending.
- **Scope:** [WP10b](../research/storage-browser-execution-plan-20261029.md):
  settings, vault envelope, native credential and trust sheets, the trust
  record and observation store, the Mounted Root Check and the application
  wiring of the WP10a Driver on the opt-in Storage Browser path. No
  dependency, CSP or capability change; no SFTP Open, Preview or SQL (WP12).
- **Related:** [ADR-0237](0237-adopt-russh-for-the-read-only-sftp-driver.md)
  (transport pin; authentication and trust rules of the Driver),
  [ADR-0238](0238-revise-storage-browser-contract-v2.md) (contract v2, D8
  proposals), [ADR-0239](0239-complete-storage-browser-native-integration-seams.md)
  (integration seams, D4 rebinding), [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
  (credential vault), [ADR-0227](0227-configure-explicit-hdfs-connections-and-file-activation.md)
  (the HDFS precedent for protocol-qualified settings and native input).

## Context

WP10a merged a crate-private SFTP Driver whose seam is `SftpBindingSource`:
`acquire` supplies vault-static material and the confirmed pin of one trust
epoch, `report_host_key` reports each key exchange. Nothing in the
application could create an SFTP Connection, hold its secret, record a trusted
key or install the Driver. The owner also asked (2026-10-30) that Prisena show
each protocol's own facts rather than a generic form.

## Decision

1. **Settings.** Local settings V7 and portable V6 add an `sftp` variant to
   the Connection access union (host, port, user name, authentication method)
   and to the Mount root union (one literal absolute path), with the Driver's
   own admission bounds. V6→V7 and portable V5→V6 are lossless; an older
   document that already carries an SFTP shape is not read as that version.
   Every SFTP access edit enters a new credential, Binding and Revision.
2. **Secrets.** A secret enters only through owner-Window native sheets:
   a secure password field, or a native file picker followed by one bounded,
   no-follow, metadata-stable read (at most the Driver's 16 KiB key-text
   limit) and an optional passphrase sheet. The WP10a admission rule runs
   before the vault (RSA, DSA, security-key and certificate keys and unbounded
   key derivations refused; a protected key is trial-decrypted). The vault
   stores a distinct PSSH version 1 envelope; S3 (PSKC) and HDFS (PSHK)
   decoders and the PSSH decoder never accept each other's envelopes. No
   secret, key, passphrase, path, observation key material or provider
   handle enters a WebView type or log.
3. **Trust record.** The local Connection record carries at most one trust
   record: endpoint host and port, algorithm, SHA-256 pin, trust epoch and
   confirmation time. An access edit to the same endpoint keeps it; another
   endpoint drops it. Portable settings cannot carry it (recommended default:
   trust records stay on this Mac).
4. **Observations and confirmation.** Key exchanges are recorded natively in a
   bounded, unpersisted observation store under opaque random references, at
   most one per Connection and only for its current Binding (Revision, Binding,
   trust epoch): a report of another Revision or epoch changes nothing; a
   changed key or certificate stays until the user confirms or dismisses it,
   never replaced by a later match or first contact; delete, access edit,
   import and reset drop the entries of the Binding they replace. At capacity
   a new observation evicts another Connection's first contact, never a
   review; when only reviews remain the acquisition is refused before
   connecting as a limit. The last match is kept per Connection and trust
   epoch; its change hint is throttled per Connection. The WebView may only
   ask to confirm or dismiss a reference, and a confirmation reply must name
   the Connection it asked about. The native authority freezes the
   observation, shows its facts in a native sheet that defaults to cancel, and
   commits through settings OCC only if the document revision, observation,
   Revision, endpoint and trust epoch are all unchanged. Confirmation
   increments the trust epoch; a certificate is never confirmable. While a
   current observation is unresolved, acquisition refuses before connecting,
   so no retry, gesture or calibration reaches the server. The key is seen
   after the SSH identification string, KEXINIT and the key-exchange
   initialization; no user name or credential is sent before it is trusted.
5. **Native presentation boundary.** Renderer-supplied text never precedes or
   imitates a native fact. The trust sheet shows the facts Prisena observed
   first, in an always-visible area (the server's host:port, then the trusted
   and presented keys of a change, or the key type and fingerprint), and only
   below them, under "From this Connection's settings (not verified)", the
   Connection name and user, escaped. The credential sheet names
   `Server: host:port` before the user, labelled the same way. Every entry
   (create, rename, Edit Access, portable import) refuses control (Cc, so C0,
   C1 and U+0085), format (Cf: bidi and zero-width controls) and line or
   paragraph separator characters in an SFTP Connection name or user name;
   user names are 1–128 ASCII letters, digits, `.`, `_`, `-`, `@` and `\`, not
   starting with `-` (the POSIX portable user-name set plus realm- and
   domain-qualified forms; a leading `-` could read as an option). A local
   document already holding such a name is preserved as damaged and a portable
   one is invalid; the sheets escape these characters anyway, for older data.
6. **Rebinding.** The trust epoch is part of the Browser Binding. A new epoch,
   Revision or Mount path moves activated Roots to Rebinding
   (AwaitingActivation) per D4; dismissing an observation does the same.
7. **Acquisition (recommended default).** Each finite SFTP operation acquires
   its own material from the original Binding; no secret is retained for a
   Mount's lifetime. A locked vault therefore refuses later SFTP operations,
   gestures included, until unlock; issued material finishes its operation.
8. **Opt-in only; read-only legacy rows (owner-accepted 2026-10-31, #912).**
   Only `PRISENA_STORAGE_BROWSER=1` creates, edits, checks, trusts, mounts or
   browses SFTP. On the default (legacy) path existing and imported SFTP rows
   stay as read-only, non-secret settings (an import never carries trust).
   Every mutation that touches an SFTP Connection or Mount (create, Edit
   Access, rename or reorder, delete, Mount add, edit or forget) and every
   SFTP command (Check Connection, Revoke previous, Check Path, host-key
   confirmation and Dismiss) is refused with the one existing code
   `unsupportedConnectionProtocol`; opening an SFTP Mount is refused as for
   HDFS, with `{"code":"unsupportedProtocol","subject":"sftp"}`. Whole-document
   export, import and reset still run. The gate is one pure function of
   (Storage Browser enabled, targets SFTP), tested for every entry.
9. **Checks.** Connection Check is local only (`localConstructionOnly`), an
   implementer choice pending owner review: the Mounted Root Check carries the
   remote proof. It is one budgeted Driver operation (LSTAT in the parent, or
   one OPENDIR/READDIR batch for `/`), reads no file content, echoes the
   Mount's path and reports at most a server-reported directory; a result is
   current only for its Revision, trust epoch, Mount and path.
10. **Budget.** The per-Connection budget counts **connection attempts**
    (owner-accepted 2026-10-31, #912): at most 4 per Connection per minute,
    the Binding's existing budget, debited when the Driver's Authenticate step
    is admitted — before DNS, TCP and the SSH handshake — so a first contact,
    a changed key and a failed connection count as much as a sign-in.
    Background work cannot take the last attempt of a minute; the reserve is
    enforced where the attempt is debited. SFTP recovery is **exponential
    backoff from the calibration floor** (owner-accepted 2026-10-31, #912):
    after n consecutive failures a Root waits min(floor × 2^(n−1), max(floor,
    30 min)); one success resets it. The calibration floors (60 s visible and
    foreground, 300 s expanded, 600 s otherwise), the one-attempt foreground
    reserve, the Mounted Root Check's 20 s / one-batch cap, the observation
    store's 256-Connection capacity, the 60 s match-hint throttle and the 64 B
    key-file floor are D8 proposals in `policy.rs`, `sftp_host_key.rs` and the
    native credential sheet, pending owner review.

## Consequences

The registry, vault, Tauri shell and frontend gain SFTP-specific types and
commands; the Storage Browser core changes only where SFTP needed a seam
(calibration and recovery floors, a login-aware launch admission, a remote
Root kind and an SFTP source). SFTP rows cannot be opened; recognition reads
no bytes. A new machine, a restored backup on another Mac or an imported
portable document confirms host keys again. A locked vault interrupts SFTP
browsing sooner than S3 browsing. No application-level proof exists until the
owner's native smoke ([Local acceptance](../LOCAL_ACCEPTANCE.md#sftp-connections-wp10b--owner-smoke-pending)).

Remaining risks: an operation that acquired its material before the user
replaced the pin (after `begin_sftp_acquisition`, before its key exchange)
still authenticates against the earlier pin, as issued material finishes its
operation; the next acquisition uses the new epoch. The trust record pins one
key per endpoint, and a first-contact confirmation is only as good as the
user's out-of-band fingerprint comparison.

## Alternatives considered

- **ssh-agent, `~/.ssh/config`, known_hosts or default keys:** excluded by D6.
- **Trusting announced or certificate keys:** no CA is trusted in v1.
- **A WebView-supplied fingerprint or key:** would let renderer state inject
  trust; only native observations can be confirmed.
- **Mount-lifetime secret retention (S3-style Generation):** fewer vault reads
  and no lock interruption, but secrets outlive their operations; rejected as
  the default, reversible by a later decision.
- **Exporting trust records:** convenient, but a portable file would carry
  trust decisions to another machine without re-verification.

## Revisit when

The owner reviews the recommended defaults or D8 numbers; native acceptance
finds a gap; WP12 adds SFTP Open; certificate authorities, known_hosts import
or agent support are requested.
