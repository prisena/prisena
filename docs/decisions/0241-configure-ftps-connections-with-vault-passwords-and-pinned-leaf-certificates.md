# ADR-0241: Configure FTPS Connections with vault passwords and pinned leaf certificates

> **Conditional session reuse, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) lets the FTPS operations of one Connection Revision and trust epoch share a control connection once the condition in ADR-0236's preface is met. Item 8's rule that nothing secret is retained survives: each new connection reads its password from the vault, and every operation still compares the registry's pin for the Binding's epoch with the pin of the connection it uses. Vault Lock closes the session, so later operations still need the vault unlocked. Leaf-certificate pins and the trust sheet are unchanged. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

> **WP-F implementation candidate, 2026-11-03:** [ADR-0253](0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md) preserves FTPS behind explicit `PRISENA_STORAGE_BROWSER=1` when Local/S3 become default. Its merge/native gates remain open. The original decision body below is unchanged.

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
  rows on the legacy path (items 9 and 11 below, marked *owner rule*). Those
  are the only owner decisions here. Items marked *recommended default* are
  the coordinator's WP11b defaults, which the owner has not reviewed
  individually; every number marked *D8 proposal* is pending owner review.
  This body includes the coordinator's rulings on the two independent WP11b
  reviews (2026-10-31), which superseded the first draft's statement that a
  first contact does not prove possession of the certificate's key (item 5).
  Native application acceptance is pending.
- **Supplements:** [ADR-0236](0236-browse-ftps-through-a-hand-written-tls-only-client.md),
  whose three points left to WP11b are settled in item 4; its body is
  unchanged. The coordinator granted WP11b an exception to change the WP11a
  Driver for exactly four things: the unpinned mode and reporter with their
  control and data verifier roles, decisions made only after the handshake
  signature, first contact without credential acquisition, and the Mounted
  Root Check's MLST probe (items 5 and 10).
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
   `anonymous` and `ftp` (*recommended default*: D7 only rules out an
   anonymous profile; refusing the name `ftp` could refuse a real account,
   so the owner should review it); the path is `/` or non-empty components
   other than `.` and `..`, without a trailing `/`, NUL, CR or LF, at most
   4096 bytes and 256 components (*D8 proposal*). V7→V8 and portable V6→V7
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
   (magic, version, big-endian length, password; at most 9 + 4096 bytes, the
   4096-byte password being a *D8 proposal*); PSKC (S3), PSHK (HDFS) and PSSH
   (SFTP) decoders and the PFTP decoder never accept each other's envelopes.
   The user name stays non-secret settings state and is combined with the
   decoded password only at acquisition. Owners are zeroizing; no password,
   certificate DER, observation key material or provider handle enters a
   WebView type or log.
3. **Trust record.** The local Connection record carries at most one
   certificate trust record: endpoint host and port, the SHA-256 of the
   end-entity certificate DER (uppercase colon-separated hex), the
   certificate's own display facts as read when confirmed (item 6), the trust
   epoch (1 to 2^53−1, *D8 proposal*) and the confirmation time. An access
   edit to the same host and port keeps it (a TLS mode change included);
   another endpoint drops it. Portable settings cannot carry it
   (*recommended default*, as for SFTP).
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
5. **Verifier roles, first contact and observations (review rulings P1-1,
   P2-1, P2-5, P2-6).**
   - Every operation builds its own leaf verifier (rustls resumes a session
     only under the verifier instance that established it, so the control
     connection and its data connections share it). Its first full
     handshake is the control connection; every later one is a data
     connection.
   - The verifier decides only in the TLS 1.2 and TLS 1.3 signature
     callbacks, after the provider verified the handshake signature with the
     presented certificate's key; `verify_server_cert` checks structure only.
     rustls calls `verify_server_cert` and then the signature callback in the
     same handshake step (TLS 1.3 CertificateVerify; TLS 1.2 ServerHelloDone
     with the signed ServerKeyExchange of an ECDHE suite, the only TLS 1.2 key
     exchange rustls offers), before the client sends anything more, so a
     full handshake cannot complete without the signature callback accepting
     it (locked by an in-memory handshake test on both versions).
   - For the control connection it then decides `Matched`, `FirstContact`
     (no pin: `FtpsTrust::Unpinned`) or `Changed`, reports the decision with
     the exact SHA-256 and bounded facts through `FtpsCertificateReporter`,
     and accepts only `Matched`. An observation therefore proves the server
     holds the certificate's private key. A signature that does not verify
     (`certificateKeyNotProven`) or a certificate webpki cannot use at all,
     such as an X.509 v1 or too weak a key (`certificateUnusable`), produces
     no report, no observation and no Last match; the Explorer pauses as
     TrustChanged and Check Path names the reason. Such a certificate can
     never be confirmed and then fail every handshake.
   - A data connection never reports. It must verify its signature and
     present exactly the pin the control connection matched; otherwise the
     operation fails with the Driver finding `DataCertificateMismatch`, a
     NotQualified endpoint (`tlsListingNotQualified` in the contract), never a
     trust change: `USER`/`PASS` had gone over the verified control
     connection and nothing received on the data connection was used.
   - Before the control certificate is checked the client has sent `AUTH TLS`
     (explicit mode) and the TLS ClientHello, and with TLS 1.3 possibly a
     compatibility ChangeCipherSpec; after a refusal it closes the connection
     without guaranteeing a TLS alert (measured; `MeteredTcp` is unchanged).
     `USER` and `PASS` are never sent before trust.
   - First contact reads no secret: an unpinned operation calls
     `admit_first_contact` (the same Binding, trust and capacity checks) and
     never `acquire`, so a locked vault or a missing password does not hide
     the server's certificate; Check Path and Open ask to unlock the vault
     only once a certificate is trusted.
   - Observations live in a bounded, unpersisted, process-wide store under
     opaque random references, with the SFTP store's rules: one per
     Connection and current Binding (Revision, Binding, trust epoch); a report
     of another Revision or epoch changes nothing; a changed certificate stays
     until the user confirms or dismisses it and is never replaced by a later
     match or report; delete, access edit, import and reset drop what they
     replace; at capacity a new observation evicts another Connection's first
     contact, never a review, and acquisition refuses before connecting when
     only reviews remain.
6. **Certificate facts (review rulings P1-2, P2-2, P2-3).** Subject, issuer,
   subject alternative names (DNS, IP, email, URI) and the validity period
   are read by a hand-written, display-only DER reader over the existing
   crate graph; tags and lengths are bounded and nothing read here affects
   trust. Every string the server chose leaves the reader in one safe form,
   which the observation, the trust record (its admission accepts nothing
   else), the trust panel and the native sheet all show: printable ASCII
   (U+0021–U+007E) stays, except `\`, shown as `\\`; a space stays only
   alone between two other characters; every other character (a leading,
   trailing or repeated space, other spaces, control, format, combining and
   invisible characters, and any non-ASCII character) becomes `\u{…}` with
   its code point. Distinguished-name attribute values are also escaped as
   RFC 4514 requires (`,` `+` `"` `<` `>` `;` and a leading `#`), so one value
   can never read as more relative distinguished names. Escaping happens
   before the bounds, which stay (*D8 proposal*): input above 64 KiB shows the
   fingerprint only, a name is cut at 512 bytes and marked
   `... (truncated)` without splitting an escape, and at most 16 alternative
   names are shown with the rest counted.
7. **Confirmation and native presentation.** The WebView may only ask to
   confirm or dismiss a reference, and a confirmation reply must name the
   Connection it asked about. The native authority freezes the observation;
   the sheet shows, first and in fixed rows, the configured server and TLS
   mode and the SHA-256 fingerprint (for a change, the trusted and the
   presented fingerprint), then the presented certificate's fields and, for
   a change, the trusted certificate's recorded fields, labelled as the
   certificate's own (server-chosen) fields, and only then, under "From this
   Connection's settings (not verified)", the Connection name and user.
   - Every wrapped value continues at column 17, right of the value column,
     through the text view's hanging indent, so no text can begin a row where
     a label (column 0) or a value (column 15) begins; an AppKit probe
     measured no continuation row left of column 17. The SFTP host-key sheet
     shares this view.
   - Return and Escape cancel; only the button trusts. A Cancel button that
     takes Return no longer takes Escape (probed), so a zero-size button in
     the accessory takes Escape and clicks Cancel, in the SFTP host-key sheet
     too.
   - Renderer text (Connection names and users of SFTP and FTPS) is refused
     at every entry (create, rename, Edit Access, portable import) when it
     holds a Cc (C0, DEL, C1, U+0085), Zl/Zp or Cf character, a space
     separator other than U+0020 (U+00A0 and the typographic spaces) or a
     Default_Ignorable_Code_Point (U+034F, the Hangul fillers, variation
     selectors and the like); combining marks (Mn) of real scripts stay
     allowed. Native display also escapes those characters and any leading,
     trailing or repeated space. The SFTP forms and sheets use the same
     shared rule.
   - The commit rechecks the document revision, observation, Revision,
     endpoint and trust epoch through the settings OCC and writes epoch + 1.
8. **Rebinding and acquisition (recommended default).** The trust epoch is
   part of the Browser Binding; a new epoch, Revision or Mount path moves
   activated Roots to Rebinding (AwaitingActivation, D4), and Dismiss does
   too. Each finite pinned FTPS operation acquires its password from the
   original Binding and opens a new control connection; nothing secret is
   retained for a Mount's lifetime, so a locked vault refuses later pinned
   FTPS operations, gestures included, until unlock. Acquisition also returns
   the registry's pin for the Binding's epoch, and the operation refuses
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
10. **Checks (review rulings F1, F1b, F4 and the MLST ruling).** Connection
    Check is local only (`localConstructionOnly`, *recommended default* as
    for SFTP): it decodes the exact PFTP envelope. The Mounted Root Check is
    the remote proof: one budgeted Driver operation, outside any Window, that
    types the Mount path with `MLST` (its fact line parsed with the MLSD fact
    rules) and lists a directory once with `MLSD`, reading at most one native
    batch of names plus one look-ahead name (*D8 proposal*: 20 s, 500 + 1
    names). It reads no file content, echoes the Mount's path and reports:
    - `directory` with the Browser's own completion rule, omissions included:
      `serverReported` (a legal end, every name kept), `knownTruncated` (a
      legal end the server marked truncated, or names Prisena omitted; both
      are stated), or `firstBatchOnly` (only the check's own limit stopped a
      listing still running normally, shown by the look-ahead name);
    - `notDirectory` with the MLST entry kind (a file, a symbolic link the
      server reports its own way, which Prisena does not follow, or another
      type), never listed;
    - `interrupted` when the listing started but did not end legally (no
      authenticated data end, a failed transfer), never a success, also within
      the first batch;
    - `indeterminate` for 550 and 530 to MLST or MLSD (a missing and a refused
      path answer alike); a server that cannot answer MLST is listed as
      before;
    - `notQualified` with the Driver's own finding (`machineListingUnavailable`,
      `tlsRefused`, `dataProtectionRefused`, `dataCertificateMismatch`);
    - `refused` with one closed cause per wording (the control certificate
      observed or awaiting review, key not proven, unusable certificate,
      password unavailable, vault locked, sign-in refused, endpoint
      unavailable or a temporary 4xx, the attempt budget, the request rate,
      capacity, protocol limits, observation capacity, time limit, Connection
      changed, request refused, other).
    A result is current only for its Revision, trust epoch, Mount and path.
    The Explorer's paused reason uses the contract's existing codes, in which
    TLS, data-protection and data-certificate refusals share
    `tlsListingNotQualified` and its words list all three; separating them
    there would need a contract change request.
11. **Budget and recovery (owner rule of 2026-10-31).** Each connection
    attempt debits the Binding's existing budget of 4 per minute when the
    Driver's Authenticate step is admitted, before DNS, TCP and TLS, so a
    first contact, a changed certificate and a failed connection count like a
    sign-in. Background work cannot take the last attempt of a minute; the
    reserve is enforced where the attempt is debited. After n consecutive
    failures a Root waits min(floor × 2^(n−1), max(floor, 30 min)) from its
    calibration floor; one success resets it. *D8 proposals*, in one list:
    the calibration floors (60 s visible and foreground, 300 s expanded, 600 s
    otherwise), the one-attempt foreground reserve, the Mounted Root Check's
    20 s wall, two batch steps and 500 + 1 names, two concurrent operations
    per Binding, the observation store's 256-Connection capacity and 60 s
    match-hint throttle, the certificate display bounds (64 KiB, 512 bytes, 16
    names), the 4096-byte password, the 4096-byte and 256-component Mount
    path and the trust epoch range (`policy.rs`, `ftps_certificate.rs`,
    `ftps_source.rs`, `certificate.rs`, `ftps_settings.rs`,
    `ftps_credential.rs`).
12. **Shared fixes the reviews ruled on.** The Storage Browser core now ends
    a Pass whose only omissions are the client's (names it cannot represent,
    lines it cannot parse) as `Partial { UnrepresentableEntries }`; only a
    source's own notice (a truncation basis, server-reported skips) is a
    `ServerTruncation` (S3, Local and SFTP report client omissions; HDFS
    reports none). The shared Connections failure table words every native
    code these paths return, with one generic sentence for anything else, so
    no path shows a raw code; `unsupportedConnectionProtocol` is worded per
    protocol. The SFTP and FTPS forms mirror the native name rules of item 7.

## Consequences

The registry, vault, Tauri shell and frontend gain FTPS-specific types and
commands. The Storage Browser core changes only where FTPS needed a seam
(calibration and recovery floors, the attempt debit, an FTPS source and a
protocol-neutral per-operation Root field) and in the shared omission
reason of item 12; the WP11a Driver gains the changes listed under
*Supplements*. FTPS rows cannot be opened (WP12 has not added Open);
recognition reads no bytes. Another Mac, a restored backup on another Mac or
an imported portable document confirms certificates again, and every renewal
is a manual re-confirmation. A locked vault interrupts pinned FTPS browsing
sooner than S3 browsing. No application-level proof exists until the owner's
native smoke ([Local acceptance](../LOCAL_ACCEPTANCE.md#ftps-connections-wp11b--owner-smoke-pending)).

Remaining risks: an operation that acquired its password before the user
replaced the pin (after `begin_ftps_acquisition`, before its handshake)
still connects with its Driver's earlier pin, as issued material finishes
its operation; the next acquisition refuses and the Root rebinds. A first
contact is only as good as the user's out-of-band fingerprint comparison:
the observation proves key possession, not identity. FTP string paths cannot
prove that no intermediate directory is replaced, MLSD completion is at most
server-reported, and FTP has no cross-connection object identity, so the UI
states all three beside every result. Pure-FTPd's English truncation notice
is the only truncation that is recognized.

## Alternatives considered

- **System roots or a private CA now:** a dependency and policy decision
  outside this WP; deferred (item 4).
- **An X.509 parsing crate** for the facts: a new dependency; rejected for a
  bounded, display-only reader (item 6).
- **Plaintext FTP, an anonymous profile or a LIST fallback:** excluded by D7
  and ADR-0236.
- **A WebView-supplied fingerprint or certificate:** would let renderer
  state inject trust; only native observations can be confirmed.
- **Deciding in `verify_server_cert`:** reported before the key was proven
  (the first draft); rejected by the review (item 5).
- **One shared verifier with a separate data configuration:** rustls would
  not resume the control session under another verifier, and servers that
  require session reuse would refuse every listing; rejected for one
  per-operation verifier with two roles.
- **Mount-lifetime password retention:** fewer vault reads and no lock
  interruption, but a secret outliving its operations; rejected as the
  default, as for SFTP.
- **Exporting trust records:** would carry trust to another machine without
  re-verification.

## Revisit when

The owner reviews the recommended defaults or D8 numbers; native acceptance
finds a gap; system roots, private CAs or a renewal-tolerant pin are
requested; the contract gains separate TLS, data-protection and
data-certificate reasons; WP12 adds FTPS Open.
