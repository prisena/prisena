# ADR-0236: Browse FTPS through a hand-written TLS-only client

> **Conditional connection reuse, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) lets the FTPS operations of one Connection Revision and trust epoch share a control connection within a Storage Session, but only after the FTPS stage supplies the proof this record asks for: every operation still passes the original Binding, trust and revocation checks. Until then every operation opens and closes its own control connection, as stated below. The TLS-only client, certificate pins and trust rules are unchanged. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-10-29
- **Status:** Accepted. The owner accepted the storage browser execution
  plan's D7 rules on 2026-10-29 (credentials only over verified TLS, no
  downgrade) and then selected the hand-written route over the existing
  tokio/tokio-rustls/rustls identities, with no plaintext FTP, no LIST
  fallback and a retired control connection after cancellation. This record
  is the FTPS trust boundary WP11a implements. It installs no application
  path: Connection configuration, vault-static credentials, certificate-trust
  records, UI and native acceptance belong to WP11b. Three points below follow
  the WP11a-0 prototype's recommendation (#917) rather than individual owner
  decisions, and are reviewed again when WP11b's trust UI lands: the leaf-pin
  mode consults neither the host name nor the validity period (a renewal is a
  trust change); only servers that accept `PBSZ`/`PROT` before sign-in are
  supported; and system-root trust is deferred to WP11b. Supplemented by
  [ADR-0241](0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
  (2026-10-31), which settles those three points for WP11b.
- **Scope:** the read-only FTPS Namespace Driver under
  `crates/prisena-core/src/workspace_browser/driver/ftp/` and its direct use of
  rustls/tokio-rustls. File reading (D10), Connection settings and the vault
  envelope are outside it.
- **Related:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md),
  [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md),
  the [library selection spike](../research/storage-browser-ftp-library-spike-20261029.md),
  the [FTP/FTPS research](../research/storage-browser-ftp-ftps-20261029.md),
  the [complete design](../research/storage-browser-complete-design-20261029.md)
  §§3, 6.2, 6.4, 10, 14 and 16 (B06, B14, B21) and the
  [execution plan](../research/storage-browser-execution-plan-20261029.md) D7,
  WP11a and WP11b.

## Context

FTP splits one listing over two connections: a control connection that
carries commands, credentials and completion replies, and a passive data
connection whose address the server announces. Plain FTP authenticates
neither. Its data channel can only end with a TCP FIN, so any on-path party
can truncate, insert or delete listing lines unnoticed, and a PASV reply can
direct a client to an arbitrary host. RFC 4217 layers TLS over both channels,
but protection of the control channel does not imply protection of the data
channel, and a refused `AUTH TLS` invites a silent downgrade.

The WP11a-0 spike compared a minimal hand-written client with suppaftp 12.2.1
against containerised vsftpd 3.0.5, Pure-FTPd 1.0.54 and ProFTPD 1.3.9c.
suppaftp discards completion reply text (Pure-FTPd's truncation notice
disappeared), mis-synchronised on every observed ABOR reply order, dialled
PASV-advertised hosts by default, deadlocked when a server accepted data TLS
before sending 150, collected whole listings with lossy UTF-8 and logged PASS
at trace level. The hand-written route met every D7 requirement on all three
servers with zero new packages; 1M-entry listings kept a constant ~275 KB
peak heap delta.

## Decision

1. **Dependencies.** Implement a minimal read-only client in `prisena-core`
   on its existing tokio, `tokio-rustls =0.26.4` (`ring`, `tls12`) and `rustls
   =0.23.43` (`ring`, `std`, `tls12`), declared directly at the identities and
   features the Host graph already resolves through reqwest. `Cargo.lock`
   gains only those two dependency edges; no package, C dependency or license
   is added. The ring provider is passed explicitly with
   `ClientConfig::builder_with_provider`: combined workspace builds also
   compile aws-lc-rs into rustls, so there is no unambiguous process default.
   suppaftp remains reference material only.
2. **TLS only, no downgrade.** The Driver's endpoint type has two modes:
   explicit FTPS (`AUTH TLS` on the control port) and implicit FTPS (TLS from
   the first byte). There is no plaintext FTP mode and no anonymous profile;
   plain FTP remains NotQualified in v1. A non-234 reply to `AUTH TLS` fails
   the operation; nothing else is sent and no `AUTH SSL`, plaintext retry,
   `CCC` or `PROT C` path exists. Bytes buffered after the 234 reply (a
   plaintext injection) fail the operation before the handshake. `PBSZ 0`
   and `PROT P` must both return 200 before `USER`/`PASS`; a server that
   requires sign-in first is unsupported in v1. A session object exists only
   after those steps, and only its constructor writes credentials.
3. **Certificate trust.** Each Driver applies exactly one trust decision:
   - WebPKI path validation to an explicit root set, including the
     configured host's DNS name or IP address and the validity period. The
     name comes from configuration, never from DNS, a PASV reply or the
     certificate. Whether the roots are the system store or a user-confirmed
     CA, and the record that holds them, is WP11b's decision.
   - An exact pin: SHA-256 of the end-entity certificate DER. Handshake
     signatures are still verified with the provider's algorithms; the name
     and validity period are not consulted, so any certificate change,
     renewal included, is a trust change.
   Certificate and pin refusals are `TrustChanged` (await explicit repair);
   automatic calibration never accepts a new certificate, retries it in a
   loop or reports it as an empty directory.
4. **Data connections.** EPSV comes first. PASV is used only when EPSV is not
   implemented (500/501/502/504) and the control peer is IPv4. The data
   connection always dials the authenticated control peer's IP; an address in
   a PASV reply is recorded as evidence and never dialled, and an EPSV reply
   naming an address is malformed. Every data connection negotiates TLS with
   the control connection's configuration and server name. Each operation
   owns a fresh session cache, so its data connections resume the control
   session (vsftpd `require_ssl_reuse=YES`, ProFTPD's default) while every
   control connection performs a full handshake and certificate check. The
   cache must hold at least nine sessions: rustls counts eight per server
   and keeps no server at all below that.
5. **Completion needs an authenticated end.** A listing ends legally only
   when its data connection delivers TLS `close_notify` and then EOF, and the
   control connection then answers 226 or 250. A bare TCP FIN, a missing
   reply, a 4xx/5xx after a clean data end (426/451) or any other reply is
   never completion. A legal end is ServerReported, so a projection may
   mirror the latest server-reported window; Pure-FTPd's English truncation
   notice or lines the client could not represent lower it to KnownTruncated.
   Nothing raises it to Qualified; `N matches total` is not coverage.
6. **MLSD only.** Listings use MLSD, parsed in a fixed buffer with bounded
   lines, facts and names, and raw-byte names. LIST output is never parsed:
   a server whose FEAT lacks MLST, or that answers MLSD with 500/502/504, is
   NotQualified with a bounded reason code (vsftpd is); its user-facing copy
   belongs to WP11b's i18n catalog. Budgeted requalification may retry it.
   Each published batch is its own authority window. Stop and the Slice wall
   are checked before every dispatch, before buffered lines are parsed and
   before a window is published, so nothing follows a stop or expiry. A
   window cut by the Slice's entry or byte limit publishes the entries read
   within that limit, then fails with it. A window whose transfer failed (an
   unauthenticated end, a failure reply such as 426, no completion reply)
   publishes nothing: a conservative choice, since the failure leaves unknown
   how far its lines describe the listing. Batches already published stand,
   and no End follows either way. Every data read is capped by what remains
   of the window quote and the Slice's source bytes, and control reads by the
   Slice's remaining bytes.
7. **Cancellation and connection lifetime.** A stop closes the data
   connection first (no `close_notify`), then sends ABOR, reads replies until
   a 2xx/5xx (at most four) and requires a NOOP→200 sentinel (at most four
   more). Each step runs under its own cleanup ticket and spends no more
   commands or reply bytes than the lesser of the Slice's remaining cleanup
   allowance and the ticket's, within their earlier deadline. Only an
   in-step connection receives QUIT; any other is retired without further
   protocol. Every operation opens, settles and closes its own control
   connection: none is pooled or reused, even after a synced sentinel. The
   connection permit returns only after both sockets are closed.
8. **Credentials.** Only vault-static material for the operation's original
   Binding enters, through the move-only Grant, at preparation. User names
   and passwords containing CR, LF or NUL are refused before any network work.
   Command buffers holding them are zeroized; Debug output redacts them, and
   failure details carry steps, reply codes and I/O kinds, never server text
   or credential bytes.

## Consequences

- vsftpd (no MLSD) and other LIST-only servers are not browsable. A LIST
  fallback would need per-server `ls -l` parsing with low-confidence kinds and
  times, and a new owner decision.
- Anonymous public mirrors over plain FTP are unsupported. A future
  anonymous profile would need its own decision, UI warning and an
  `Unknown`/unauthenticated basis, and could not feed recognition or reading.
- Cancellation cost is server-defined: Pure-FTPd walks the whole directory
  after the data connection closes before answering ABOR (≈3 s for 1M
  entries), so cleanup time counts toward quarantine budgets (B12).
- Truncation recognition depends on Pure-FTPd's English text; a localized
  server only fails to lower the basis.
- Every listing pays a TLS handshake and sign-in. Connection reuse across
  operations would need a separate proof that each new operation still
  passes the original Binding, trust and revocation checks.
- A configured host name resolves on a blocking task the operation owns.
  The system resolver cannot be interrupted, so a stop leaves the task
  running: `finish` joins it within the cleanup allowance or settles it as
  Quarantined. The running resolver then takes over the connection permit
  and releases it itself as it exits, so the quarantine's live resources
  reach zero on their own, and only then may the owner be released. An owner
  the authority returns at settlement is kept beside the quarantine, never
  replaced. WP11b may still choose to resolve configured hosts ahead of a
  Slice.
- Server name verification and pins live in the Driver; their persistence,
  confirmation UI and change notices are WP11b's, and native acceptance of
  B14 remains WP11b's gate.

## Alternatives

- **suppaftp 12.2.1** as an inventoried snapshot with patches for completion
  text, ABOR settlement, concurrent data TLS, PASV addressing, implicit
  PBSZ/PROT, PASS logging and raw-byte paths: rejected; the patch surface is
  close to the client itself plus continuing upstream synchronisation.
- **async_ftp, rust-ftp, remotefs-ftp, OpenDAL, libcurl**: rejected for a
  duplicate or outdated TLS stack, C dependencies, or whole-listing
  collection that hides completion evidence.
- **LIST fallback** and **plaintext anonymous browsing**: rejected for v1 by
  the owner's D7 selection.

## Verification

Driver unit tests run a scripted in-process FTPS server with a runtime
Ed25519 test PKI (no certificate crate, nothing committed): refused
`AUTH TLS`/`PROT P` with no credentials sent, injected plaintext, CA/name/pin
failures, foreign PASV hosts, FIN without `close_notify`, 426/451/225 after a
clean data end (B06), truncation notices and client skips (B21), every
observed ABOR order, unanswered ABOR, Slice limits (publishing what was read
within them) and read quotes, a stop or expired wall with lines already
buffered, unusable demands, backpressure, revocation, cleanup allowances, a
quarantined host-name resolution whose live resources reach zero by
themselves beside an authority-kept owner, and redaction (a refused PASS
included). Those are design-correctness evidence. The container harness
`spikes/storage-browser-ftp/run.sh` drives this Driver against the WP11a-0
server cohort and records protocol-library evidence; it is not native
application acceptance, which remains with WP11b.

## Revisit when

The owner admits LIST fallback, an anonymous profile, system-root trust,
MLST probes, cross-operation connection reuse or a read profile (D10); a
target server requires sign-in before `PBSZ`/`PROT`; or rustls/tokio-rustls
leave the Host graph's current identities.
