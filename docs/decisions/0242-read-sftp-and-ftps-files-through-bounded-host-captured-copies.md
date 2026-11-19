# ADR-0242: Read SFTP and FTPS files through bounded Host-captured copies

> **Range path becomes primary, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) reads remote sources through the Host's Storage Access Layer and a per-Job Range Channel, the alternative this record rejected for v1. The captured copy stays for formats and protocols that cannot read ranges and is produced by that layer. SFTP keeps the copy by default until this record's revisit conditions are met, and FTPS has no range reads. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-10-31
- **Status:** Accepted (owner delegation 2026-10-31)
  - On 2026-10-31 the owner wrote to the Storage Browser coordinator on
    [map #912](https://github.com/prisena/prisena/issues/912):
    "全都排上，全都按你推荐的方式设计，有些任务可以并发去实行，直到做完".
  - The coordinator reads this as delegating the deferred gates to its
    recommendation. D10 (the SFTP/FTP read profile and credential delegation,
    previously deferred) is therefore decided by the coordinator's
    recommendation, as an owner-delegated decision rather than an individual
    owner answer.
  - Every number marked *D8 proposal* is adopted under the same delegation and
    may be revised by WP-P measurement.
  - Nothing here is implemented or natively accepted.
- **Scope:** [WP12](../research/storage-browser-execution-plan-20261029.md):
  - Covered: opening one regular file from an SFTP or FTPS Root on the Storage
    Browser path; how and where its bytes are read; the evidence they carry;
    their lifetime and bounds; the wire contracts that carry them.
  - Not covered: directories or tables over SFTP/FTPS, live remote range
    reading, HDFS and S3 (unchanged).
- **Partially refines:**
  - [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md):
    "the Worker … executes reads", and the corresponding SECURITY.md trust-model
    statement that each plugin's Worker owns source-body reads. Both are refined
    only for the captured-copy profile below. ADR-0140's body stays verbatim;
    a status preface added with this record links here.
  - The
    [complete design](../research/storage-browser-complete-design-20261029.md)
    §2 list of approved remote read paths.
- **Related:**
  - Configuration and transport:
    [ADR-0240](0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
    and
    [ADR-0241](0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
    (per-operation acquisition, attempt budget, trust);
    [ADR-0236](0236-browse-ftps-through-a-hand-written-tls-only-client.md) and
    [ADR-0237](0237-adopt-russh-for-the-read-only-sftp-driver.md) (transports).
  - Credentials and Worker delivery:
    [ADR-0152](0152-own-credentials-in-a-user-controlled-sqlcipher-vault.md)
    (vault);
    [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md)
    and [ADR-0216](0216-own-prepared-descriptors-and-worker-scratch.md)
    (descriptor delivery);
    [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md)
    (Worker confinement).
  - HDFS, whose choices are unchanged:
    [ADR-0226](0226-validate-closed-hdfs-file-witnesses-before-publication.md)
    and [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md).
  - Remote tables:
    [ADR-0244](0244-hint-remote-table-layouts-and-defer-catalogs.md) (no
    directory or table copies; remote table Open not adopted).
  - Research:
    [WP12 design research](../research/storage-browser-sftp-ftps-reading-20261031.md)
    (this record's research note).

## Context

SFTP (WP10b) and FTPS (WP11b) can be browsed but not opened: Browser Open
refuses their rows and the Explorer offers no Open. D10 asked how Parquet Open,
bounded Preview and single-file read-only SQL should read such files, and
whether a credential-holding role like the HDFS Reader is required. Four facts
decide it.

1. **Neither protocol has a strong identity or a conditional read.**
   - SFTP v3 attributes carry a size and a uint32-seconds mtime.
   - FTP offers MLST/SIZE/MDTM facts, and `unique` holds only within one control
     connection (RFC 3659 §7.5.2).
2. **FTPS random reads cost a new TLS data connection and an abort per range.**
   - ADR-0236 retires the control connection after an abort, so each further
     range needs a new sign-in.
   - Each sign-in is one of a Connection's four attempts per minute (ADR-0240
     item 10, ADR-0241 item 11).
3. **Live SFTP reads would sign in once per Preview window, Page detail or
   Query.** ADR-0240 item 7 requires per-operation acquisition, so these hit the
   same attempt budget. Across Jobs they could compare only size and mtime.
4. **The current remote Parquet Open already reads close to the whole file.**
   - It scans Page headers in 1 MiB read-ahead blocks, one awaited block per
     header outside the buffer (`prisena-parquet/src/inspection.rs:55,3042`).
   - For typical page sizes its source bytes approach the file size, bounded by
     the 512 MiB `parquetOpen` budget. This is a code inference that WP12
     measures.

The Host already holds and decodes these vault credentials per operation for
browsing. It also already runs the same russh/rustls clients and Prisena's own
SFTP and FTP parsers against the same endpoint.

The Format Worker that reads remote sources has `system-network` (ADR-0167). An
SSH or FTP login usually authorizes far more than reading: a shell or writes.

## Decision

1. **Profile and scope.** The first and only qualified read profile for SFTP and
   FTPS is the explicit **captured copy** (`capturedCopy`).
   - The target is one regular file, selected on the Storage Browser path with
     `CurrentNameBinding`.
   - The Host transfers it once, sequentially, into a local copy whose lifetime
     is bounded by the Session.
   - Open, Preview, Page detail, Page bytes and read-only SQL then read only
     that copy.
   - Rejected:
     - `SameObservedObject`;
     - directories and tables;
     - Open As;
     - resuming an interrupted copy;
     - sharing a copy across owners.
   - Only plugins whose declaration lists the new source kind `capturedCopy`
     accept it; in v1 that is Parquet alone.
   - Live remote range reading is not qualified for either protocol: SFTP is
     deferred (see Revisit) and FTPS is NotQualified.
2. **Process boundary.** The Host performs the transfer inside `prisena-core`.
   - It reuses the WP10a/WP11a transports, host-key and certificate decisions,
     cleanup tickets and quarantine accounting.
   - The transfer is a separate Host operation, not a `NamespaceWork`, so the
     frozen Namespace Driver contract still contains no body read.
   - The Host moves the bytes and hashes them. It does not parse them, broker
     ranges or keep any cache beyond the Session-bound copy.
   - A Format Worker receives only a read-only descriptor and non-secret
     provenance: no SFTP/FTPS credential, pin, endpoint authority or user name.
   - This adds no Reader role and no process, and changes no Worker network
     profile.
3. **Credentials, trust and revocation.**
   - **One copy, one finite operation.** It acquires the original Binding's
     material once, makes one new connection dedicated to reading, and is
     debited one foreground connection attempt at the Driver's Authenticate step
     against the Binding's existing budget.
   - **Trust.**
     - A confirmed pin is required; a copy never performs first contact.
     - An FTPS copy without a trusted certificate reads no vault material.
     - Open Copy is an explicit gesture and may present the vault unlock sheet.
   - **Vault lock** stops later acquisition only; an issued copy finishes.
   - **Revoking or deleting** the Connection stops a copy in progress and
     refuses its late completion.
   - **Delivery to the Worker** requires the Connection, Revision, Binding and
     trust epoch to be still current and unrevoked. A copy authenticated under a
     superseded trust decision or Revision is never published.
   - **A published copy** needs no credential and binds no remote authority: it
     stays readable after lock, revoke, edit or delete until its Session closes.
     Copy Again (the copy's Open Latest) re-runs the capture under the retained
     authority and is refused once that authority is no longer current.
4. **Capture checks.** Any failed check fails the operation, delivers nothing
   and frees the copy.
   - **SFTP:**
     - `LSTAT` must report a regular file with size and mtime.
     - `OPEN(READ)` followed by `FSTAT` must report the same size and mtime.
     - Pipelined `READ`s are attributed by request id, written by offset and
       hashed in offset order. A short read is re-requested within bounds.
     - An `FSTAT` follows every 64 MiB.
     - EOF before `size` fails the copy, and `READ` at `size` must return
       `SSH_FX_EOF`.
     - A final `FSTAT` must match and `CLOSE` must return `OK`; a final `LSTAT`
       must still report a regular file of the same size and mtime.
   - **FTPS:**
     - `TYPE I` first, then `MLST` (a file, with size and modify; `unique`
       recorded when present), plus `SIZE` when FEAT offers it.
     - One EPSV data connection that resumes the control session and presents
       the pinned certificate.
     - `RETR` from offset 0 with no `REST`; the byte count must not exceed
       `SIZE` or the cap.
     - Completion requires TLS `close_notify`, then EOF, then 226/250, and
       exactly `SIZE` bytes when `SIZE` exists. Without `SIZE` the length basis
       is the authenticated stream end.
     - A final `MLST`/`SIZE` must match, including `unique` when it was present
       before.
   - **Recorded witness** (non-secret, bounded):
     - protocol and endpoint display;
     - pre- and post-observations with their time precision;
     - byte count, length basis and content SHA-256;
     - capture times and counters.
5. **Evidence boundary.** A Session over a copy has two layers of evidence.
   - **Revision of the copy.**
     - The Session's Revision is the copy's: `sha256:<hex>`, plus the Worker's
       existing local descriptor witness.
     - The Host closes the only writable descriptor before delivery, so the copy
       cannot change during the Session.
   - **Source provenance** is labelled "captured copy (observational)": it names
     the checks above and their precision.
   - **The labels must never claim** that:
     - the server file was unchanged during the transfer;
     - the server file still equals the copy;
     - any snapshot of the source exists.
   - **Same-size rewrites** within one second (the SFTP v3 mtime precision), or
     under non-POSIX server handle semantics, are undetectable, and the record
     says so.
   - **Already retained structure and Runs** keep their labels under the
     existing Session rules.
6. **Storage and lifetime.**
   - **Location:** copies live in one owner-only (0700) Host directory under the
     per-user temporary directory, created and validated without following
     links.
   - **Each copy:**
     - created with `O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC` and mode 0600;
     - a read-only twin is opened and its identity matched;
     - the name is unlinked before any byte is written, so a crash leaves no
       named file holding data;
     - startup removes leftovers, such as a zero-length name left by a crash
       between creation and unlink;
     - the Host closes its write descriptor before delivery and hands the
       read-only descriptor to the Worker as a Submit-owned right (ADR-0216).
   - **Release:** the Host releases the quota on the Worker's source-release
     acknowledgement or at Worker epoch end; actual blocks are freed at the last
     close.
   - **Not added:** persistence, cross-process reuse or encryption beyond the
     volume's own.
7. **Bounds** (*D8 proposals*). Every refusal below happens before any data byte
   is read.
   - **Size:** 512 MiB per copy, below SFTP's 768 MiB rekey-safe connection
     ceiling.
   - **Process quota:** 2 GiB of live copies.
   - **Concurrency:** two copies per process and one per Binding. A copy holds
     one of the Binding's operation permits, so browsing plus copying stays
     within them.
   - **Free space:** at least 2 GiB must remain after reservation.
   - **Time:** a 10-minute wall and the existing 60 s transport inactivity
     limit.
   - **SFTP reads:** 32 KiB, with at most 32 in flight (64 after measurement),
     within the existing 2 MiB window and channel-queue constraints and any
     `limits@openssh.com` value.
   - **FTPS:** exactly one data connection per copy.
   - **Memory:** at most 8 MiB paid per copy, inside the process scheduler
     budget.
   - **Reservation:** quota and disk space are reserved once the pre-observation
     gives the size (the full cap when FTPS offers no `SIZE`, shrunk to the
     actual length afterwards), before any data byte is read.
   - **Refusals before transfer:**
     - unknown size, or a size over the cap;
     - a missing mtime or modify fact;
     - insufficient free space, quota or concurrency.
8. **Cancellation and cleanup.**
   - A stop takes effect locally at once.
   - **SFTP:** collect outstanding replies, then `CLOSE`, await `STATUS`, retire
     the channel EOF-first, disconnect and join. Each step runs under its
     cleanup ticket (ADR-0237 item 7).
   - **FTPS:** close the data connection, then send `ABOR`, wait for the NOOP
     sentinel, and `QUIT` or retire (ADR-0236 item 7).
   - Work that has not exited stays paid and quarantined.
   - Late completions are refused, and closing the copy's descriptors frees it.
9. **Lifecycle and wire.**
   - **The copy is a Host-owned pre-submission stage of the Open Job.**
     - It holds no Worker Job slot.
     - It emits `submitted`, then the new typed progress state `copyingSource`
       with exact byte counts (at most four events per second), and ends in the
       existing terminal events.
     - Cancelling the Job stops the copy.
   - **Rust-defined additions:**
     - a `captured_copy` source scope in `format_worker.proto`, carrying a
       descriptor ticket and bounded non-secret provenance; the descriptor hash
       is re-pinned;
     - an `AdapterSourceAuthority` accessor for it;
     - the declaration source kind `capturedCopy` (declaration schema v11,
       generated outputs regenerated);
     - `RemoteRootFacts.fileOpen` (`direct`, `copy` with its limit, or `none`);
     - an explicit `copy` consent in `BrowserSourceRequest`, echoing the
       displayed limit and refused for any other Root;
     - new bounded failure codes.
   - **Unchanged:**
     - The frozen `workspace_browser/contract.rs` and `wire.rs` roots.
     - What reaches WebView types, logs and diagnostics: never a copy path,
       descriptor, credential or pin value.

## Consequences

- **Reachable once implemented and accepted:** SFTP and FTPS Parquet files of
  at most 512 MiB will open, preview and query.
  - One Open Copy will cost one sign-in and one sequential transfer.
  - Preview and SQL will then need no network, credential or attempt budget,
    and will keep working while the vault is locked.
  - Open, Preview and SQL will see exactly the same bytes.
- **Still not reachable then:**
  - Larger files will be refused before any transfer; until R4, Prisena will
    not inspect them over these protocols.
  - Server-side changes after a copy will not be followed; Copy Again takes a
    new copy.
- **Host role and disclosure:**
  - The Host will gain a bounded body-transfer role for these two protocols.
    SECURITY.md, ARCHITECTURE.md, PLUGINS.md, the SFTP and FTPS Connection
    guides, CREDENTIAL_VAULT.md and PRODUCT_MAP.md must describe it, together
    with the temporary on-disk copy.
  - The Worker's network and confinement are unchanged.
- **Visible to server administrators:** a copy will update the server file's
  atime and appear in server transfer logs, like any download; browsing still
  opens no file.
- **Unchanged rules elsewhere:** HDFS keeps its no-staging, Reader-role
  contract, and S3 keeps its conditional live reads and no-staging rule.
- **Evidence required before any claim:**
  - design-correctness tests with scripted servers;
  - container protocol evidence (OpenSSH 10.3p1, Pure-FTPd 1.0.54, ProFTPD
    1.3.9c);
  - owner native acceptance;
  - performance measurements.

## Alternatives considered

- **Delegate SFTP/FTPS credentials to the Format Worker** (the S3 model of
  ADR-0140). Rejected:
  - Login credentials would enter a network-capable process that decodes
    untrusted files.
  - The Worker would need the protocol clients, which means extracting the
    Drivers (about 25,000 lines including tests at `893bc680`) into a
    Worker-linkable crate.
  - FTPS ranges stay infeasible, and every Job still signs in.
- **A per-Job Reader role** (the HDFS model of ADR-0228). Rejected for v1:
  - Secrets would cross into another process.
  - FTPS's dynamic data ports complicate endpoint confinement.
  - It depends on Reader supply, cross-role funding and final-receipt machinery
    that HDFS has not finished.
  - It protects only against a protocol-client compromise during body transfer,
    while the same clients keep running in the Host for browsing.
- **A Host live range proxy over a range channel.** Rejected for v1:
  - The Host would relay bodies for the whole of each Query.
  - The channel is not composed in the application.
  - Every Job still signs in, and cross-Job revision would be weaker than a
    copy's.
- **Live SFTP reads through a held handle.** Deferred: see Revisit for the
  design sketch and its triggers.
- **A user-managed download followed by a local Open.** Rejected: it leaves
  persistent copies and loses the remote provenance (the Session would be
  labelled a local file).
- **In-memory copies.** Rejected: the RSS would sit in two processes.
- **Encrypted copies.** Rejected: the Worker would need a new decrypting
  backing, and Query spills are already plaintext.
- **Server digest extensions** (FTP `HASH`, SFTP `check-file`). Rejected: they
  are not portable and still depend on trusting the server.
- **Resumed transfers.** Rejected: continuity across the two connections cannot
  be proved.
- **A tail-magic probe before transfer.** Rejected: it puts format knowledge in
  the Host and is costly over FTPS.

## Revisit when

- **SFTP live profile (R4).** Revisit in a new record once all three hold:
  - measured demand for files above the cap, or for files whose pages make Open
    read far less than the file;
  - an owner-approved read-connection policy, or an attempt budget, that does
    not force one sign-in per Job;
  - an application-qualified range channel.
  - Its sketch:
    - Witness: size and mtime, plus a footer-anchor digest.
    - Per range: a held handle with a post-range `FSTAT` fence.
    - Labelled weaker than the Local, S3 and HDFS guarantees.
- **Moving the copy out of the Host.** Revisit if all protocol clients move out
  of the Host, if a protocol-client vulnerability class makes body transfer
  materially riskier than browsing, or if an HDFS-qualified generic Reader role
  makes isolation cheap.
- **FTPS live ranges.** Revisit if a standardized ranged and conditioned
  retrieval, or an adopted version/checksum extension, appears.
- **Other triggers:**
  - native acceptance finds a gap;
  - WP-P measurement revises the D8 proposals;
  - tables or other formats are proposed over SFTP/FTPS.
