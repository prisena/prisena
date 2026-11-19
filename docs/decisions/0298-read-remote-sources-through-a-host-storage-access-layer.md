# ADR-0298: Read remote sources through a Host storage access layer

- **Date:** 2026-11-19
- **Status:** Accepted by the owner. Decisions only: no layer, channel or
  remote protocol is implemented on `main` by this record.
  - On 2026-11-19 the owner answered "可以" (yes) to building one storage
    access layer before any remote protocol resumes. The recommendation was a
    layer that lists, stats and reads byte ranges, with one shared session,
    credential and budget, under both the browsing core and the Format
    Workers.
  - The placement and the details below were recommended in the
    [restart plan](../research/remote-storage-restart-plan-20261119.md) and
    accepted the same day by the reply "全部按推荐" (all as recommended). The
    owner did not review them item by item and may correct any of them.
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
  - [ADR-0140](0140-delegate-session-source-authority-to-format-workers.md):
    for remote sources only, the rule that the Worker executes Session reads
    with per-Job credential material.
  - [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md):
    D-H1, D-H4, D-H12, D-H13, decision 17 and the acquisition counts of D-H5.
    D-H5's failure classes and `AuthPaused` stay.
  - [ADR-0236](0236-browse-ftps-through-a-hand-written-tls-only-client.md),
    [ADR-0240](0240-configure-sftp-connections-with-vault-credentials-and-pinned-host-keys.md)
    and [ADR-0241](0241-configure-ftps-connections-with-vault-passwords-and-pinned-leaf-certificates.md):
    only the rule that every operation opens its own connection and signs in.
    Their clients, pins, trust sheets and vault material are unchanged, and
    so is the rule of
    [ADR-0237](0237-adopt-russh-for-the-read-only-sftp-driver.md) that a key
    re-exchange ends an SFTP session.
- **Refines:**
  - [ADR-0242](0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md):
    the captured copy stays and is produced by the layer. Its rejected
    alternative, a Host range proxy over a range channel, becomes the main
    remote read path.
  - [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md):
    the Reader refinement lapses, and its network rules for remote-reading
    plugins are no longer needed once every remote source reads through the
    layer.
  - [ADR-0293](0293-maintain-local-filesystem-on-main.md): remote work
    returns to `main` in stages (item 9).
- **Related:** [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md),
  [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md),
  [ADR-0235](0235-freeze-storage-browser-observation-contract.md).

## Context

The Storage Browser unified listing only. Reading used four mechanisms: a
local descriptor, S3 read inside the Format Worker with delegated credentials,
a Host-captured copy for SFTP and FTPS, and a per-Job Reader process for HDFS.
Each had its own credential flow and lifetime rules. SFTP, FTPS and HDFS
opened a connection and authenticated for every browsing operation.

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
2. **Storage Session.** One per Connection Revision and Credential Binding.
   It owns connections, the negotiated protection and in-memory credentials.
   It starts on first use and closes after 10 minutes idle (adjustable by
   measurement), on revocation, on a new Connection Revision and at exit.
   Vault Lock clears the credentials of every Storage Session. This is
   stricter than the current S3 mounted lease. Jobs already admitted finish
   under the existing rules. A connection is reused only after an operation
   that ended cleanly; a failure, a cancellation or any doubt about protocol
   state closes it. A protocol's own limit still ends a connection early: an
   SFTP connection is replaced before a key re-exchange, as ADR-0237 requires.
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
   serves random-access reads for every protocol, introduced by a declaration
   schema version at implementation. The captured copy of ADR-0242 serves
   formats and protocols that cannot read ranges. A remote directory kind for
   table formats comes later.
7. **Storage Browser.** The observation contract is unchanged. A Driver
   obtains its Storage Session during preparation and no longer authenticates
   per operation. HDFS listing continues across batches from the NameNode's
   own resume position.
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
  network access. For S3 this is stricter than before.
- SFTP, FTPS and HDFS keep a connection across operations. Sign-in budgets
  count sessions, not browsing gestures.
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
- the S3 throughput comparison fails.
