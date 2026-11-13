# Retire HDFS notifications on the original reverse descriptor lane

**Status:** Accepted design, 2026-11-05, by the coordinator under the owner's
2026-10-31 standing recommendation delegation and current instruction to finish
Reader integration. This is not completed implementation, funding qualification
or native acceptance. The previously unaccepted 2026-11-04 proposal is preserved
[verbatim](../research/hdfs-notification-control-proposal-20261104.md). Its
superseded sender experiment, ownership finding and source hashes are recorded
[separately](../research/hdfs-notification-transport-decision-20261105.md).

**Later refinement:** [ADR-0256](0256-carry-authoritative-reader-header-in-original-sealed-metadata-fd.md) selects authoritative non-secret header delivery in the same sealed metadata FD; this accepted body remains unchanged.

Source release, prepartition import retirement, Format WORK join, last VALUES
alias and notification control are independent physical facts on their original
payments. Generic Job ACK, terminal state, EOF, decoded payload, elapsed time,
flush and an earlier Bytes owner cannot substitute for those facts. Keep the
accepted bodies of ADR-0228, ADR-0245, ADR-0249 and ADR-0254 unchanged.

## Decision

Use only the reverse direction of the existing connected descriptor
UnixDatagram for these native retirement facts. Ordinary Jobs keep their
existing gRPC codec and channel. No fifth lane, extra FD, task, credential,
endpoint, Source authority, fresh account or broad library-funding exception is
added. Remove the production JobEvent3–6 retirement route; reserve its field
numbers and reject stale messages. The private descriptor/build identity changes
with this protocol; there is no dual sending, compatibility payment or retry
under a new identity.

The new envelope is exactly1,024 bytes, measured by the codec's fixed offset
sum and compile-time equality assertion, not inferred from an object serializer.
All integers are big-endian; IDs are native validated ASCII IDs with a one-byte
length and128-byte zero-padded extent. Nonces are nonzero32-byte values.

| Offset | Bytes | Field |
| --- | ---: | --- |
| 0 | 4 | Remaining length:1,020 |
| 4 | 8 | `PRRRET01` magic |
| 12 | 2 | Version1 |
| 14 | 1 | Role:1 SourceRoot,2 OpenImport,3 Format |
| 15 | 1 | Kind:3 SourceReleased,4 ValuesReleased,5 WorkRetired,6 ImportWorkRetired,7 ControlRetired,8 NoAcceptedJobRetired |
| 16 | 1 | Ordinal, starting at1 for this role's original subscription |
| 17 | 1 | Job binding:1 actual accepted Job;2 actual rejected/no-published-Job |
| 18 | 2 | Zero |
| 20 | 16 | Exact contract BUILD_ID |
| 36 | 129 | Job ID; empty only for binding2 |
| 165 | 129 | Actual Format Worker epoch |
| 294 | 129 | Original retained Source reference |
| 423 | 32 | Original Source/Open pregrant nonce |
| 455 | 32 | Role nonce: Source release nonce, Open-import pregrant nonce, or Format partition nonce |
| 487 | 2 | Exact kind payload length |
| 489 | 528 | Payload, unused suffix zero |
| 1017 | 7 | Zero |

SourceReleased has64 payload bytes: original Source readiness and release
nonces. WorkRetired and ValuesReleased carry the existing complete528-byte
partition receipt with all original Correlation fields, partition nonce/digest
and one-use event nonce. ImportWorkRetired has one byte:1 actual registered
producer join,2 actual never-registered producer/control destruction; it never
invents a join. ControlRetired and NoAcceptedJobRetired have no payload. Wrong
extent/build/type/role/identity/nonce/padding/ordinal or ancillary data refuses;
all unexpected delivered rights are physically closed before refusal.

1. **Independent original roles.** SourceRoot's sender and Host node are paid
   by that original SourceRoot and retain only independent debt/identity, never
   a strong Source or Job. OpenImport's node/control is paid by the original
   Open and observes prepartition producer retirement or actual no-publication
   cleanup. Each reading Format subscription is paid by that reading Job's
   original Format/settlement shares, and observes WORK and VALUES independently.
   Its control does not wait for Source release. A retained Source's later Jobs
   reuse its immutable Source epoch but have their own actual Job, original
   partition/role nonce, payments and nodes. No old slot/share is reused twice.
2. **Prepare before transfer.** Install independently prepaid SourceRoot and
   OpenImport nodes against the real native Prepared object before metadata FD
   or Submit can leave Host. Actual Submit request/ACK processing binds either
   the accepted Job or the authenticated rejected/no-published-Job disposition,
   before answering/publishing a view. Format registration binds the actual
   accepted HostChannelJob and independently retained complete original source
   and partition before supply. Received fields cannot define their expectations.
3. **Early arrival.** At most three exact prepaid fixed frames per subscription
   may wait for the real ACK. An early frame's Job never establishes binding.
   The actual ACK then validates every cached frame against its real outcome.
   Role/kind latches are one-use. WORK and VALUES can arrive in either legal
   order; ordinal describes their actual successful sending order, not a
   fabricated dependency. Control is last: Source and Import use ordinal2;
   Format uses ordinal3 after its two independent facts.
4. **No accepted Job.** Rejected ACK alone proves no retirement. A distinct
   binding2/NoAcceptedJobRetired receipt is allowed only for SourceRoot and
   OpenImport, after the actual claimed metadata FD and every partial source,
   import, producer/control owner are physically closed/destroyed, with no
   published Job and no registered producer. Host consumes it only after its
   actual matching rejected ACK. An ambiguous outcome retains the original debt;
   a self-reported Job, raw Drop or invented joined flag cannot repair it.
5. **Actual sender destruction.** The existing Job driver sends exact fixed
   stack frames with DONTWAIT on the same immutable connected socket. Every
   controller, pending frame, native Mutex/Weak, queue and keeper is quoted and
   prepaid from its actual original payer before construction. Successful send
   copies a fact into the kernel; it does not by itself retire the subscription.
   After all role facts were successfully sent, stop routing to that sender and
   physically free its application-owned Arc/Mutex/Weak/pending-frame backing.
   Only an independently prepaid fixed-stack native epilogue may then send the
   final ControlRetired. Retirement bytes enter no Tonic encoder, Hyper or H2
   allocation. This grants no exception for another original source/input cost.
6. **Backpressure and loss.** A would-block send retains its exact original
   fixed slot and ordinal; success is never resent. Bounded pending-only checks
   run in the existing channel driver, without another task or descriptor.
   Unknown send/ACK outcome, disconnect, poison or lost supervision retains real
   original obligations. An unsent/no-attempt cleanup is distinct from a remote
   retirement. Only that exact Format epoch's sole native waiter can provide
   the alternative real process exit/reap fact; EOF and Reader reap cannot.
7. **Receiver destruction.** Source, import, WORK and VALUES proofs feed only
   their corresponding original debt. ControlRetired does not prove its Host
   receiver's retirement. Remove lookup/notification access, move the concrete
   sink into its independently prepaid inline keeper, physically destroy the
   node Box/native Weak/frame/callback backing, then mint the opaque local
   receiver fact. Only that fact can release original control/queue payments;
   Source/WORK/VALUES and actual account-zero remain separate. Callback panic
   or an unmatched proof does not manufacture release.

## Consequences and gates

This uses the existing authenticated native peer and exact original identity to
avoid retaining notification bytes in generic streaming-library buffers. The
cost is three separately funded roles, bounded early-ACK storage and explicit
negative/no-publication cleanup. It replaces an unaccepted proposal and does
not weaken earlier accepted credential/source/accounting boundaries.

The codec, actual original-payer sender/Host caller, rejected-before-publication
guards and original Core sinks still require complete implementation and source
review. Required tests cover every legal order, wrong/duplicate tuple/ordinal,
early and rejected ACK, late facts after ordinary Job-map removal, full socket
backpressure/no resend, callback panic, separate roles and later same-Source
Jobs. Deallocation-before-Control and node-before-keeper regressions must observe
actual backing destruction. Full selected caller/layout/feature/artifact/native
qualification and HD-14/15 registration/activation remain separate gates.
