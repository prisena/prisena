# Bind native Job events before response decoding

**Status:** Accepted private binding direction, 2026-11-07, by the coordinator
under the owner's standing instruction to finish and merge the HDFS Reader.
This authorizes the bounded source protocol below, not an unfinished wire
implementation, a Source/Some profile or native Reader acceptance.

The existing RunJobs response mixes ordinary and native Job acknowledgements
and snapshots. Ordinary protobuf field order exposes neither an independently
validated original nor a trustworthy body bound before the current Streaming,
Status and Prost path allocates/decodes the message. Decoding first and later
finding the Job cannot pay those prior constructors. Choosing the oldest pending
request, a Role or the ordinary stream's unbound scope is not an alternative
payer.

Before a native event body can enter that existing response, the actual Worker
producer commits a fixed bounded prelude on the **existing reverse descriptor
lane**. It binds the full source/epoch, actual Job or pre-ACK request, a strictly
checked one-use sequence, exact encoded length and hash of the same frozen raw
message. The sole existing Host observer drains and validates that prelude,
uniquely resolves its genuine original and unchanged deadline, and prepays the
actual raw/decode/snapshot owners before accepting or copying the body. A
snapshot's real Job and an acknowledgement's real request remain distinct
selectors. No first/last-pending lookup, received amount, layout equality or
unverified string creates authority or currency.

Use the same event, encoder, connection, FIFO and observer. Preserve each native
message's affine original scope through partial framing and writes; do not
coalesce bytes from different originals into an unowned buffer. Fixed prelude
staging, partial-read controls and any retained matching record require their
own complete source-defined original payment before construction and are held
until their actual retirement/reap. An actual first original may fund an
existing persistent structural stage once; later events do not refinance it.
Unknown, duplicate, replayed, collided, oversized, stale, canceled or foreign
preludes follow explicit bounded refusal/discard behavior before native body
allocation. Discard creates no replacement account or renewed deadline.

Ordinary Local/S3 Jobs preserve their existing protocol and semantics. This
change adds no lane, socket, FD, task, actor, pool, queue, account or allowance;
the original active-four, outstanding-64 and Host/Worker byte ceilings remain.
The selected two-ended frame/version/bounds and correlation contract must be
specified and implemented together, hashed into the shared build identity and
checked on a fresh coherent artifact. No partially implemented prelude may be
silently treated as ordinary input or enable a native source.

Required verification includes actual producer-to-observer raw-wire binding,
partial reads/writes, concurrent ordinary/native Jobs, ack versus snapshot
identity, cancellation/deadline/replay/collision/unknown inputs, quota refusal
before constructors, exact source ownership through last aliases and physical
free before credit, fresh compiled behavioral mutants, and the paired native
Reader workflow. Bulk retained-result responses have a separate actual caller;
their tests cannot stand in for RunJobs event ownership. The existing eight
whole-Reader qualification gates remain closed until the complete source and
caller chains pass.


## Selected private v1 frame shape

The source codec selects a 1,024-byte zero-rights reverse prelude and a separate
208-byte in-band raw prefix. The prelude uses magic `PRJBEV01`, version 1,
16-byte shared build identity, the same frozen 144-byte metadata descriptor,
connection/source-correlation epochs, event sequence, channel ordinal, explicit
ACK request, unchanged absolute deadline, exact body length/SHA-256 and complete
bounded Worker epoch/source/Job identities. Reserved bytes and unused ID tails
must be zero. This independent magic is not a retirement kind or retirement fact.
The outer receive must verify zero SCM rights; parsing the embedded descriptor
with its metadata grammar does not assert another FD or genuine receipt.

The in-band prefix uses `PRJRAW01`/version 1, native versus descriptively
registered-ordinary class, ACK versus snapshot kind, channel ordinal, event
sequence, exact body length, explicit request, full Job ID and SHA-256 of the
same 1,024-byte prelude. A rejected ACK may have no Job; a snapshot must name its
actual Job and no request. A native prefix matches its reverse prelude field by
field and hash, rather than selecting the next DATA frame. An ordinary marker
has no native sequence/prelude hash but still requires independent actual
ordinary registration; the marker is never authority to avoid payment.

Preserve the existing 64 KiB protobuf-body limit. The private raw message bound
is 208 plus that body limit; the existing five gRPC framing bytes are separate.
The extra structural bytes are actually paid and counted against unchanged
original stream/aggregate ceilings. They do not create extra budget and are not
subtracted from the previous legal protobuf body range.

The pure bounded codec's three tests pass for exact prelude/prefix binding,
ordinary selector grammar, malformed sizes/padding/build/metadata and ACK versus
snapshot identity. This selects the data representation only. Actual producer
prepayment, structural staging, one-record observer backpressure, unique original
lookup, message-affine encoder/decoder ownership and native qualification still
must be implemented and tested before private mode activation.
