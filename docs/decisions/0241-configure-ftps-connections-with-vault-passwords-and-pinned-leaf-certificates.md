# ADR-0241: Configure FTPS Connections with vault passwords and pinned leaf certificates

- **Date:** 2026-10-31
- **Status:** Accepted. On 2026-10-29 the owner decided D7 on the
  [Storage Browser map #912](https://github.com/prisena/prisena/issues/912):
  credentials travel only over verified TLS, there is no downgrade, and
  Prisena supports neither plaintext FTP nor an anonymous profile
  ([ADR-0236](0236-browse-ftps-through-a-hand-written-tls-only-client.md)).
  On 2026-10-30 the owner asked that the connection and trust UI show each
  protocol's own facts rather than a generic form. On 2026-10-31 the owner
  accepted three SFTP rulings (ADR-0240 items 8 and 10) and directed that
  FTPS follow the same rules: exponential recovery from the calibration
  floor, the per-Connection connection-attempt budget, and read-only FTPS
  rows on the legacy path (items 9 and 11 below, marked owner rule). This
  record states the WP11b contract that implements them. Items marked
  *recommended default* are the coordinator's WP11b defaults, which the
  owner has not reviewed individually; numbers marked *D8 proposal* are
  pending owner review. Native application acceptance is pending.
- **Supplements:** [ADR-0236](0236-browse-ftps-through-a-hand-written-tls-only-client.md),
  whose three points left to WP11b are settled in item 4; its body is
  unchanged.
- **Scope:** [WP11b](../research/storage-browser-execution-plan-20261029.md):
  settings, the vault envelope, the native password and certificate sheets,
  the certificate trust record and observation store, the Mounted Root
  Check and the application wiring of the WP11a Driver on the opt-in Storage
  Browser path. No dependency, CSP, capability or contract-root change; no
  FTPS Open, Preview or SQL (WP12).
- **Related:** [ADR-0240](0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
  (the SFTP template this record mirrors), [ADR-0238](0238-revise-storage-browser-contract-v2.md)
  (contract v2, D8 proposals), [ADR-0239](0239-complete-storage-browser-native-integration-seams.md)
  (integration seams, D4 rebinding), [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
  (credential vault).

## Context

WP11a merged a crate-private FTPS Driver whose seams are
`FtpCredentialSource::acquire` (vault-static user name and password for one
Binding) and a fixed `FtpsTrust` (explicit roots or a SHA-256 leaf pin)
chosen when the Driver is built. Nothing in the application could create an
FTPS Connection, hold its password, record a trusted certificate, observe a
certificate before one was trusted, or install the Driver. ADR-0236 left
three trust points for WP11b to review once its UI existed: the leaf-pin mode
consults neither the host name nor the validity period; servers must accept
`PBSZ`/`PROT` before sign-in; and system-root trust was deferred.

## Decision

1. **Settings.** Local settings V8 and portable V7 add an `ftps` variant to
   the Connection access union (host, port, TLS mode `explicit` or `implicit`,
   user name) and to the Mount root union (one literal absolute path). The
   host is the SFTP host rule that is also a TLS server name rustls accepts;
   the user name is the SFTP rule (1–128 ASCII letters, digits, `.`, `_`, `-`,
   `@`, `\`, not starting with `-`) minus the RFC 1635 anonymous login names
   `anonymous` and `ftp` (*recommended default*: D7 provides no anonymous
   profile, so its login names are not configurable); the path is `/` or
   non-empty components other than `.` and `..`, without a trailing `/`, NUL,
   CR or LF, at most 4096 bytes and 256 components. V7→V8 and portable V6→V7
   are lossless; an older document that already carries an FTPS shape or a
   certificate trust record was written by no released build and is
   preserved as damaged (local) or invalid (portable). Every FTPS access edit
   enters a new password, Binding and Revision. The form defaults the port to
   21 (explicit) or 990 (implicit).
2. **Secret.** The password enters only through an owner-Window native sheet
   (one secure field) that names the validated server, TLS mode and user. A
   password holding CR, LF or NUL is refused before the vault with its own
   code (`ftpsPasswordUnrepresentable`), as the Driver would refuse it before
   any network work. The vault stores a distinct PFTP version 1 envelope
   (magic, version, big-endian length, password; at most 9 + 4096 bytes);
   PSKC (S3), PSHK (HDFS) and PSSH (SFTP) decoders and the PFTP decoder never
   accept each other's envelopes. The user name stays non-secret settings
   state and is combined with the decoded password only at acquisition.
   Owners are zeroizing; no password, certificate DER, observation key
   material or provider handle enters a WebView type or log.
3. **Trust record.** The local Connection record carries at most one
   certificate trust record: endpoint host and port, the SHA-256 of the
   end-entity certificate DER (uppercase colon-separated hex), the
   certificate's own display facts as read when confirmed, the trust epoch
   and the confirmation time. An access edit to the same host and port keeps
   it (a TLS mode change included); another endpoint drops it. Portable
   settings cannot carry it (*recommended default*, as for SFTP).
4. **Trust model (ADR-0236's open points; recommended default).** v1 trusts
   only an explicitly confirmed leaf pin (`FtpsTrust::PinnedLeafSha256`).
   - The name and validity period are not consulted, so any certificate
     change, a renewal included, stops connections until the user compares
     and replaces the pin. The sheet shows the certificate's names and dates
     for comparison and says that they are not checked.
   - `PBSZ 0`/`PROT P` before sign-in stays required; a server that refuses
     them is NotQualified (`dataProtectionRefused`).
   - System roots (WebPKI with the system trust store) and user-imported
     private CAs are deferred: system roots need `rustls-native-certs` or an
     equivalent as a direct prisena-core dependency, which is a separate
     dependency and policy decision; this record adds no dependency.
5. **First contact and observations.** Before a pin exists the Driver runs in
   a new unpinned mode (`FtpsTrust::Unpinned`): every presented end-entity
   certificate is refused as `TrustChanged` at the control handshake. The
   leaf verifier reports each decision (`FirstContact`, `Changed`, `Matched`)
   with the exact SHA-256 and bounded facts through a new
   `FtpsCertificateReporter` seam. Before the check the client has sent
   `AUTH TLS` and the TLS ClientHello (explicit mode) or only the ClientHello
   (implicit mode), and then only the refusal alert; `USER` and `PASS` are
   never sent before trust. Because the refusal precedes the handshake
   signature check, a first contact does not prove the server holds the
   certificate's key; a confirmed pin only lets a later server that does
   complete its handshake. Observations live in a bounded, unpersisted,
   process-wide store under opaque random references, with the SFTP store's
   rules: one per Connection and current Binding (Revision, Binding, trust
   epoch); a report of another Revision or epoch changes nothing; a changed
   certificate stays until the user confirms or dismisses it and is never
   replaced by a later match or report; delete, access edit, import and
   reset drop what they replace; at capacity a new observation evicts
   another Connection's first contact, never a review, and acquisition
   refuses before connecting when only reviews remain.
6. **Certificate facts.** Subject, issuer, subject alternative names (DNS,
   IP, email, URI; at most 16, the rest counted) and the validity period are
   read by a hand-written, display-only DER reader over the existing crate
   graph: input above 64 KiB shows the fingerprint only, tags and lengths are
   bounded, strings are capped and marked when cut, and every character a
   native sheet could lay out as a line break, reordering or invisible text
   is escaped. A malformed field is absent; nothing read here affects trust.
7. **Confirmation and native presentation.** The WebView may only ask to
   confirm or dismiss a reference, and a confirmation reply must name the
   Connection it asked about. The native authority freezes the observation;
   the sheet shows, first and in fixed rows, the configured server and TLS
   mode and the SHA-256 fingerprint (for a change, the trusted and the
   presented fingerprint), then the presented certificate's fields and, for
   a change, the trusted certificate's recorded fields, labelled as the
   certificate's own (server-chosen) fields, and only then, under "From this
   Connection's settings (not verified)", the Connection name and user,
   escaped. Return cancels; only the button trusts. The commit rechecks the
   document revision, observation, Revision, endpoint and trust epoch through
   the settings OCC and writes epoch + 1. Every entry (create, rename, Edit
   Access, portable import) applies the SFTP name rule (no Cc, C1, U+0085,
   U+2028/U+2029 or Cf character) to FTPS Connection names.
8. **Rebinding and acquisition (recommended default).** The trust epoch is
   part of the Browser Binding; a new epoch, Revision or Mount path moves
   activated Roots to Rebinding (AwaitingActivation, D4), and Dismiss does
   too. Each finite FTPS operation acquires its password from the original
   Binding and opens a new control connection; nothing secret is retained for
   a Mount's lifetime, so a locked vault refuses later FTPS operations,
   gestures included, until unlock. Acquisition also returns the registry's
   pin for the Binding's epoch, and the operation refuses
   (`ContinuationInvalid`) unless it equals the pin its Driver applies.
9. **Opt-in only; read-only legacy rows (owner rule of 2026-10-31).** Only
   `PRISENA_STORAGE_BROWSER=1` creates, edits, checks, trusts, mounts or
   browses FTPS. On the default (legacy) path existing and imported FTPS rows
   stay read-only, non-secret settings (an import never carries trust). Every
   mutation that touches an FTPS Connection or Mount and every FTPS command
   (Check Connection, Revoke previous, Check Path, certificate confirmation
   and Dismiss) is refused with `unsupportedConnectionProtocol`; opening an
   FTPS Mount is refused with `{"code":"unsupportedProtocol","subject":"ftps"}`.
   Whole-document export, import and reset still run. Each gate is a pure
   function of the frozen process mode, tested per entry.
10. **Checks.** Connection Check is local only (`localConstructionOnly`,
    *recommended default* as for SFTP): it decodes the exact PFTP envelope.
    The Mounted Root Check is the remote proof: one budgeted Driver operation
    that lists the Mount path itself with MLSD and stops after one native
    batch of names (*D8 proposal*: 20 s and 500 names), reads no file
    content, echoes the Mount's path and reports `directory` (completeness
    `serverReported`, `knownTruncated` or `firstBatchOnly`, with the count),
    `indeterminate` (550 and 530: FTP cannot tell a missing path, a
    non-directory and a refusal apart), `notQualified` with the Driver's own
    finding (`machineListingUnavailable`, `tlsRefused`,
    `dataProtectionRefused`), or `refused`. A result is current only for its
    Revision, trust epoch, Mount and path. The Explorer's paused reason uses
    the contract's existing codes, in which TLS and data-protection refusals
    share `tlsListingNotQualified`; separating them there would need a
    contract change request.
11. **Budget and recovery (owner rule of 2026-10-31).** Each connection
    attempt debits the Binding's existing budget of 4 per minute when the
    Driver's Authenticate step is admitted, before DNS, TCP and TLS, so a
    first contact, a changed certificate and a failed connection count like a
    sign-in. Background work cannot take the last attempt of a minute; the
    reserve is enforced where the attempt is debited. After n consecutive
    failures a Root waits min(floor × 2^(n−1), max(floor, 30 min)) from its
    calibration floor; one success resets it. The floors (60 s visible and
    foreground, 300 s expanded, 600 s otherwise), the one-attempt reserve, the
    Mounted Root Check cap, two concurrent operations per Binding, the
    observation store's 256-Connection capacity and the 60 s match-hint
    throttle are *D8 proposals* in `policy.rs`, `ftps_certificate.rs` and
    `ftps_source.rs`.

## Consequences

The registry, vault, Tauri shell and frontend gain FTPS-specific types and
commands. The Storage Browser core changes only where FTPS needed a seam
(calibration and recovery floors, the attempt debit, an FTPS source and a
protocol-neutral per-operation Root field), and the WP11a Driver gains the
unpinned mode and the reporter. FTPS rows cannot be opened; recognition
reads no bytes. Another Mac, a restored backup on another Mac or an imported
portable document confirms certificates again, and every renewal is a manual
re-confirmation. A locked vault interrupts FTPS browsing sooner than S3
browsing. No application-level proof exists until the owner's native smoke
([Local acceptance](../LOCAL_ACCEPTANCE.md#ftps-connections-wp11b--owner-smoke-pending)).

Remaining risks: an operation that acquired its password before the user
replaced the pin (after `begin_ftps_acquisition`, before its handshake)
still connects with its Driver's earlier pin, as issued material finishes
its operation; the next acquisition refuses and the Root rebinds. A first
contact is only as good as the user's out-of-band fingerprint comparison.
FTP string paths cannot prove that no intermediate directory is replaced,
MLSD completion is at most server-reported, and FTP has no cross-connection
object identity, so the UI states all three beside every result. Pure-FTPd's
English truncation notice is the only truncation that is recognized.

## Alternatives considered

- **System roots or a private CA now:** a dependency and policy decision
  outside this WP; deferred (item 4).
- **An X.509 parsing crate** for the facts: a new dependency; rejected for a
  bounded, display-only reader (item 6).
- **Plaintext FTP, an anonymous profile or a LIST fallback:** excluded by D7
  and ADR-0236.
- **A WebView-supplied fingerprint or certificate:** would let renderer
  state inject trust; only native observations can be confirmed.
- **Mount-lifetime password retention:** fewer vault reads and no lock
  interruption, but a secret outliving its operations; rejected as the
  default, as for SFTP.
- **Exporting trust records:** would carry trust to another machine without
  re-verification.

## Revisit when

The owner reviews the recommended defaults or D8 numbers; native acceptance
finds a gap; system roots, private CAs or a renewal-tolerant pin are
requested; the contract gains separate TLS and data-protection reasons; WP12
adds FTPS Open.
