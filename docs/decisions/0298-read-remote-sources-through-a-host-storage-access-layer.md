# ADR-0298: Read remote sources through a Host storage access layer

> **HDFS refusal supplement, 2026-11-23:** [ADR-0300](0300-preserve-hdfs-file-layout-refusals-in-storage-browser.md)
> supplements item 7 for two v2 Browser entry kinds and terminal Open refusal
> codes.

- **Date:** 2026-11-19
- **Status:** Direction accepted by the owner; the details become accepted
  when this record merges. Decisions only: no layer, channel or remote
  protocol is implemented on `main` by this record.
  - On 2026-11-19 the owner answered "可以" (yes) to building one storage
    access layer before any remote protocol resumes. The recommendation was a
    layer that lists, stats and reads byte ranges, with one shared session,
    credential and budget, under both the browsing core and the Format
    Workers.
  - The same day the owner's reply "全部按推荐" (all as recommended) accepted
    the eleven items in section 9 of the
    [restart plan](../research/remote-storage-restart-plan-20261119.md)
    without item-by-item review. Details below that are not among those
    eleven are that plan's recommendations. The owner may correct any of
    them.
- **Scope:** where remote bytes are read, who holds remote credentials, how a
  Format Worker receives remote data, and how browsing Drivers obtain
  connections. Local sources keep
  [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md).
- **Supersedes:**
  - [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md): the
    per-Job Reader role, its bootstrap, confinement, private supply and final
    receipt.
  - [ADR-0232](0232-implement-native-hdfs-with-controlled-pure-rust.md)
    item 4: the Reader delivery, confinement and receipt it preserved. Its
    Host-only keytab, TGT and KDC acquisition stays.
  - [ADR-0224](0224-use-service-only-gssapi-for-controlled-hdfs.md): clauses
    4 to 6, which deliver service credentials to the Worker; clause 2's
    statement that the Host gains no DataNode file-reading role; and the rule
    that a vault lock does not recall acquired credentials (item 2). Admitted
    work is still not cancelled.
  - [ADR-0226](0226-validate-closed-hdfs-file-witnesses-before-publication.md)
    item 1: the allocation of observations and payload reads to the Worker's
    reading Job.
  - [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md):
    for remote sources only, the rule that the Worker executes Session reads
    with per-Job credential material.
  - [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md):
    D-H1, D-H12, D-H13 and decision 17.
  - [ADR-0235](0235-freeze-storage-browser-observation-contract.md): decision
    2's fresh per-operation HDFS service credentials in preparation and, for
    the connections of one Connection Revision, the exclusion of cross-owner
    network pooling.
  - [ADR-0293](0293-maintain-local-filesystem-on-main.md): the rule that the
    remote implementations and their acceptance work stay on
    `remote-storage-development` (item 9).
- **Supersedes on a condition** (item 2): the one connection per operation of
  [ADR-0236](0236-browse-ftps-through-a-hand-written-tls-only-client.md),
  [ADR-0237](0237-adopt-russh-for-the-read-only-sftp-driver.md) item 8 (R1),
  [ADR-0240](0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
  item 7 and
  [ADR-0241](0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md)
  item 8. Those rules stay in force until the SFTP and FTPS stage meets the
  condition.
- **Refines:**
  - [ADR-0242](0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md):
    the captured copy stays and is produced by the layer. Its rejected
    alternative, a Host range proxy over a range channel, becomes the main
    remote read path.
  - [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md):
    the Reader refinement lapses, and its network rules for remote-reading
    plugins are no longer needed once every remote source reads through the
    layer.
- **Related:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
  [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md).

## Context

The Storage Browser unified listing only. On the paused branch, reading used
four mechanisms: a local descriptor, S3 read inside the Format Worker with
delegated credentials, a Host-captured copy for SFTP and FTPS, and a per-Job
Reader process for HDFS. Each had its own credential flow and lifetime rules.
SFTP, FTPS and HDFS opened a connection and authenticated for every browsing
operation.

The Reader route added a third process with its own startup, confinement,
credential supply and completion receipt. HDFS stopped there: the protocol
reads succeeded on the fixture while ownership and retirement between three
processes kept failing.

Two seams already fit a simpler shape. `ParquetRandomAccess` exposes only a
length and an asynchronous range read, and Preview, Page detail, Page bytes
and SQL already read through it. The Worker protocol on `main` keeps a
descriptor lane and a per-Job range descriptor field.

## Decision

1. **One layer.** An engine-free crate provides the Storage Access Layer
   inside the Host process. Each protocol implements three capabilities once:
   list, stat and read-range. The Host stays free of query engines.
2. **Storage Session.** One per Connection Revision, Credential Binding and
   trust epoch. It owns connections and the negotiated protection.
   - **Credentials.** A session retains a credential only where the protocol
     needs one to keep connections usable: Kerberos tickets for HDFS
     (ADR-0297 item 8). SFTP and FTPS retain no secret, as ADR-0240 item 7
     and ADR-0241 item 8 require: each new connection reads its sign-in
     material from the vault, and the session keeps only the authenticated
     connection. S3 keeps its acquisition mode under ADR-0235 D2 until its
     stage reviews it.
   - **Checks.** Every operation re-checks the original Binding, the trust
     epoch and revocation before it uses a shared connection.
   - **Lifetime.** A session starts on first use and closes after 10 minutes
     idle (adjustable by measurement), on revocation, on a new Connection
     Revision or trust epoch and at exit. Vault Lock closes every Storage
     Session: reusable credentials are discarded and idle connections closed,
     and later operations need the vault unlocked. Connections serving
     admitted Jobs end with those Jobs. This is stricter than the mounted
     lease of the paused S3 implementation.
   - **Reuse.** A connection is reused only after an operation that ended
     cleanly; a failure, a cancellation or any doubt about protocol state
     closes it.
   - **Per protocol.** HDFS adopts connection reuse with its first stage.
     SFTP and FTPS keep one connection per operation until their stage shows
     that reuse is safe. For SFTP that means the russh mitigations of
     ADR-0237 item 8 still hold: one channel per connection, a replacement
     before any key re-exchange, and a bounded answer to the leaked session
     entry that R1 handles by ending each connection with its operation. For
     FTPS it means the proof ADR-0236 asks for.
3. **Authority stays separate.** Browsing a Workspace Root grants no read. A
   read requires an explicit Open that binds one file and its Revision
   Witness to an Inspection Session. A shared Storage Session shares
   transport and credentials only. This answers ADR-0235's objection to a
   universal filesystem and read interface.
4. **Range Channel.** Each reading Job gets one. The Host delivers one end
   over the existing descriptor lane. A request names an offset and a length
   on the bound source, at most 8 MiB, and several requests may be in flight.
   Closing the channel cancels the Job's reads. The Host compares the witness
   at Job start and end and reports a changed source.
5. **Format Workers.** They hold no remote credential and need no network for
   any source. S3 follows the same path when it returns. If its measured
   Query throughput through the layer is unacceptable, S3 keeps reading in
   the Worker under ADR-0140 until that is resolved, and the exception is
   recorded.
6. **Source kinds.** Local descriptors are unchanged. One remote range kind
   serves random-access reads for every protocol that can read ranges,
   introduced by a declaration schema version at implementation. The
   captured copy of ADR-0242 serves formats and protocols that cannot: SFTP
   keeps the copy by default until that record's revisit conditions are met,
   and FTPS has no range reads. A remote directory kind for table formats
   comes later.
7. **Storage Browser.** The observation contract and its wire protocol are
   unchanged. A Driver obtains its Storage Session during preparation. HDFS
   keeps its one-directory-per-Slice rule and its listing limits (ADR-0235,
   ADR-0245 D-H4) until a measured revision.
8. **Placement.** The layer runs in the Host first. Its interface passes
   owned messages, so it can move into a sandboxed helper process later when
   measurement or security review calls for it.
9. **Source scope.** Remote storage work resumes on `main`. Modules are
   restored selectively from commit `71f2d41a1`, the last one before the
   Reader integration. `remote-storage-development` stays an archive and is
   not merged back. Until a stage lands, `main` offers local filesystem
   sources only, as ADR-0293 states.

## Consequences

- The Host reads remote file bytes. `SECURITY.md` and the budgets of ADR-0299
  cover this when it is implemented.
- The process that decodes untrusted files loses its credentials and its
  network access. For S3 this is stricter than on the paused branch.
- HDFS keeps its NameNode connection and tickets across operations, so
  browsing no longer signs in per directory. SFTP and FTPS gain the same
  only after their stage verifies it.
- The Reader role, its codecs and its supervision are not restored. The range
  frame is reissued without Reader correlation and with concurrent requests.

## Alternatives considered

- **Keep a per-Job Reader.** Rejected: its cross-process ownership was the
  point of failure, and it protects only body transfer while the same clients
  browse in the Host.
- **Read every protocol in the Format Worker.** Rejected: credentials and
  network access would sit in the process that decodes untrusted files, and
  browsing and reading could not share a session.
- **A sandboxed storage process now.** Deferred: it adds supervision and a
  second process boundary before the interface is proven.

## Revisit when

- measured Host CPU or memory under Query reads is unacceptable;
- a protocol-client vulnerability class makes Host reads materially riskier
  than Host browsing;
- the S3 throughput comparison fails;
- HDFS directories above the current listing limits block ordinary use,
  which would need the measured revision item 7 defers.
