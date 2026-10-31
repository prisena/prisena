# ADR-0240: Configure SFTP Connections with vault credentials and pinned host keys

- **Date:** 2026-10-31
- **Status:** Accepted. On 2026-10-29 the owner decided D6 on the
  [Storage Browser map #912](https://github.com/prisena/prisena/issues/912):
  SFTP authenticates only with vault-static credentials (an OpenSSH private
  key with an optional passphrase, or a password), never ssh-agent,
  `~/.ssh/config`, default keys, the system Keychain or environment
  variables; first contact needs explicit fingerprint confirmation; a changed
  key stops connections until it is verified. This record states the WP10b
  contract that implements that decision. The owner has not separately
  reviewed its three recommended defaults (below) or its D8 numbers, which
  remain proposals; native application acceptance is pending.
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
   bounded, unpersisted, per-Connection observation store under opaque random
   references. The WebView may only ask to confirm or dismiss a reference. The
   native authority freezes the observation, shows its facts in a native sheet
   that defaults to cancel, and commits through settings OCC only if the
   document revision, observation, Revision, endpoint and trust epoch are all
   unchanged. Confirmation increments the trust epoch; a certificate is never
   confirmable. While a current observation is unresolved, acquisition refuses
   before connecting, so no retry, gesture or calibration reaches the server.
5. **Rebinding.** The trust epoch is part of the Browser Binding. A new epoch,
   Revision or Mount path moves activated Roots to Rebinding
   (AwaitingActivation) per D4; dismissing an observation does the same.
6. **Acquisition (recommended default).** Each finite SFTP operation acquires
   its own material from the original Binding; no secret is retained for a
   Mount's lifetime. A locked vault therefore refuses later SFTP operations,
   gestures included, until unlock; issued material finishes its operation.
7. **Opt-in only (recommended default).** Only `PRISENA_STORAGE_BROWSER=1`
   creates, edits, checks, trusts, mounts or browses SFTP. The legacy default
   preserves saved SFTP settings and refuses those actions.
8. **Checks.** Connection Check is local only (`localConstructionOnly`). The
   Mounted Root Check is one budgeted Driver operation (LSTAT in the parent,
   or one OPENDIR/READDIR batch for `/`), reads no file content and reports at
   most a server-reported directory.
9. **Budget.** SFTP calibration and recovery floors, the foreground login
   reserve, the check's wall cap and the observation store's capacity are D8
   proposals in `policy.rs`/`sftp_host_key.rs`, pending owner review. Each
   login debits the Binding's existing four-per-minute budget once.

## Consequences

The registry, vault, Tauri shell and frontend gain SFTP-specific types and
commands; the Storage Browser core changes only where SFTP needed a seam
(calibration and recovery floors, a login-aware launch admission, a remote
Root kind and an SFTP source). SFTP rows cannot be opened; recognition reads
no bytes. A new machine, a restored backup on another Mac or an imported
portable document confirms host keys again. A locked vault interrupts SFTP
browsing sooner than S3 browsing. No application-level proof exists until the
owner's native smoke ([Local acceptance](../LOCAL_ACCEPTANCE.md#sftp-connections-wp10b--owner-smoke-pending)).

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
