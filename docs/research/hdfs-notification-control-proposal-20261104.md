# Retire HDFS notification control on the original native lane

**Status:** Proposed, 2026-11-04. HD-13 private protocol/lifetime completion;
no production Source, funding qualification or native acceptance is enabled.

Source release, Format WORK join, last VALUES alias and notification-control
retirement are different facts. A Job ACK, terminal snapshot, successful gRPC
send, decoded retirement payload or channel EOF cannot prove that the sender's
encoded bytes, final HTTP/2 frame or the receiver's callback storage has gone.
Keeping the original debits until these owners actually retire is required by
ADR-0228 and D-H2. We propose the following fixed completion contract instead of
adding a fifth lane, another descriptor or a per-Source cleanup task.

## Proposed contract

1. Preserve ordered Job events 3 (SourceReleased), 4 (ReaderAliasesReleased),
   5 (ReaderWorkRetired) and 6 (OpenImportWorkRetired) as independent, one-use
   facts, matched to the original native connection/epoch, Prepared submission,
   actual accepted Job, complete original Source and pregrant/readiness/nonces.
   Event 6 means the prepartition Open producer and import work have physically
   retired: either its registered producer actually joined, or the owning
   scheduler proved it never registered and destroyed its unlaunched control.
   It never changes an unlaunched producer into a fictitious joined one. After
   a Format partition is installed, event 5 uses that complete original
   partition correlation; neither event returns Source or VALUES debt.
2. Use the reverse direction of the **existing connected descriptor
   UnixDatagram** for one fixed, no-rights `ControlRetired` notice. The proposed
   v1 encoding is exactly 523 bytes: fixed length/magic/version/BUILD_ID,
   bounded Job/Worker-epoch/Source IDs, original pregrant/readiness/release
   nonces and zero padding. It contains no amount, new deadline, source
   authority or credential. Wrong build, identity, extent, padding, truncation
   or ancillary data refuses. Unexpected delivered rights are drained and
   physically closed before refusal. The same authenticated native peer and
   immutable connection epoch are mandatory; decoding alone mints no proof.
3. Before metadata FD or Submit can leave the Host, install the independently
   paid native Source/import subscription. Bind its actual Job inside the
   authenticated Submit-ACK handler, before returning the answer or publishing
   a view. A reverse notice can arrive before ACK: retain at most one prepaid
   fixed frame and compare its Job only after the real ACK binds it. Never
   infer Job identity from that frame. Retained Source and Format subscriptions
   outlive ordinary Job-map removal and do not strongly retain Source/Job/Task
   execution owners. Source/import and Format debt remain separate original
   payments; each controller, identity, queue slot and keeper is quoted before
   allocation from its actual original payer.
4. Sender control includes the real DTO backing, queue/stream wrapper, encoder
   ownership, copied output frames, anchors and controller/mutex/weak backing.
   The selected caller must prepay their actual simultaneous requested Layouts
   and bounded capacities. At most three retirement events belong to one original Open subscription
   (WORK or prepartition import, VALUES when partitioned, and Source). This is
   a per-subscription bound, not a lifetime limit or reusable funding pool for
   a retained Source. Later reading Jobs need their own paid subscriptions,
   Job/pregrant/partition correlation and original operation payment while
   preserving ADR-0254's same Source epoch. A shared
   encoded frame cannot borrow another Source's credit: each participating
   original share conservatively covers its complete backing. Ordinary events
   retain their existing path and cannot be made to lock an HDFS account.
5. Match the actual encoded response Body, not an earlier DTO or send future.
   Tonic's split/frozen BytesMut output may share its tail; retain an exact
   independently owned copy under the original payment and a canonical Bytes
   anchor. The selected h2 0.4.15 full prioritizer reclaims completed data
   frames after readiness/flush; its encoder can first copy a small payload
   into the internal write buffer. Canonical Bytes uniqueness can therefore
   precede the copied output's flush. Require actual release of every alias,
   complete copied-output drain and backing/control destruction. ACK, flush,
   elapsed time, from_owner uniqueness or last payload Drop alone is
   insufficient. Any required bounded transport epilogue must
   also be in the selected caller census and exercised on the real writer.
6. After all original notification producers and their application-owned
   output/controller backing have physically retired, the Worker may emit
   the fixed-stack reverse notice. The fixed native transport/bootstrap
   epilogue is an explicit source/artifact/target qualification boundary,
   never an RSS, kernel-memory, hard syscall or unpriced-library exception.
   Every dynamic ownership cost still needs its original prepayment. Use the
   existing channel driver for bounded pending-only reap/drain checks; any
   timer/control storage is priced before registration, with no extra task,
   runtime, fresh descriptor, credential acquisition or endpoint expansion.
7. Host validates each independent fact against its original subscription and
   latches it once. Reverse ControlRetired does not itself prove the Host
   receiver retired. Stop lookups/notifications, transfer the sink to its
   independently prepaid keeper, and physically destroy the subscription's
   identity/frame/callback storage before producing the opaque local receiver
   retirement fact. Its original control and queue payments return only after
   that local fact and their separate Source/WORK/VALUES obligations. Cleanup
   may outlive the payload deadline but cannot reopen payload admission.
8. Duplicate, poisoned, ambiguous, disconnected or lost supervision retains
   unresolved original debt. EOF, PID/epoch text, a Reader reap, ordinary Job
   settlement and raw Drop are never a Format-process reap. Only that actual
   Format epoch's sole native waiter and original subscription binding can
   supply the alternative real exit/reap fact. No received number or subtotal
   creates a new account, resets spending or enlarges a ceiling.

## Trade-off and gates

Reusing the existing private descriptor lane avoids an additional FD/lane/task
and keeps one immutable native peer. Its cost is an explicit early-ACK latch,
physical sender/receiver lifetime tracking and an exact fixed control codec.
Treating gRPC delivery, Job settlement or EOF as retirement was rejected because
it can refund while encoded aliases or callbacks remain. Keeping every normal
release unresolved until process exit was rejected because retained Sources
and independent Jobs must release without terminating their shared Worker.

The current codec and raw receive tests are syntax/right-retirement evidence,
not authenticated Source/receiver or complete writer qualification. Acceptance
requires fixed-source tests for early reverse/ACK, late events after Job removal,
all legal orderings and wrong/duplicate tuples; real deallocation-before-refund
checks; sender loss/cancel/queued-never-launched paths; actual Tonic/HTTP2 alias
retirement; and the selected full caller/layout/feature/artifact/native cohort.
The complete original Source importer, Core sinks, actual writer/callback wiring
and HD-14/15 application registration remain separate implementation gates in
[HDFS Reader](../HDFS_READER.md) and [HDFS accounting](../HDFS_ACCOUNTING.md).
Existing accepted ADR bodies, Browser wire, credentials, source permissions,
limits and product activation remain unchanged by this proposal.
