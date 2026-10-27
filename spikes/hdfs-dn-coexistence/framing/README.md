# Excluded DataNode byte and Protobuf framing

This is the first source module for [Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826)
under [ADR-0230](../../../docs/decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md).
It is not wired to a DataNode, listener, participant, Worker or application.
It executes no authentication, GSS/SASL exchange, credentials, KDC, Hadoop service
or data-network traffic. The compiler uses the local Docker Unix Engine API;
the owned pure compiler container has network disabled. The separate stopped
SASL validation is outside this directory and was not read or retried.

## Public interface

[PrisenaGssReadInput](src/org/apache/hadoop/hdfs/protocol/datatransfer/prisena/PrisenaGssReadInput.java)
consumes the actual version28/op81 READ_BLOCK wire form and returns the actual
Hadoop3.5 `OpReadBlockProto`. `Optional.empty()` means clean EOF before the next
version's first byte; partial version/op/prefix/body EOF is terminal. Its
`readClientReadStatus()` reads the actual trailing ack with an independent
logical-message bound. The caller decides when an ack is required. A future
immutable GSS-role adapter must call both methods and preserve the existing
`DataXceiver.readBlock` token/block/READ/expiry/password checks. Stock
`Receiver`, `PBHelperClient`, SASL classes and advertisement are not changed.

[PrisenaGssFrames](src/org/apache/hadoop/hdfs/protocol/datatransfer/prisena/PrisenaGssFrames.java)
reads real delimited control envelopes and four-byte network-order protected
record frames. It writes SUCCESS envelopes with an opaque supplied payload,
already-wrapped records, or one fixed `GSS handshake refused` failure envelope.
There is no SASL wrap/unwrap callback, private getter or fake provider. Incoming
controls require SUCCESS and refuse cipher options, handshake-secret and
access-token-error fields before generated parsing. Failure output accepts no
exception or peer diagnostic text. Unknown wire fields remain bounded.

One instance owns shared inbound/outbound control-byte reservation and explicit
`beginEvaluation()` admissions. Reservations precede body allocation/read and
prefix write; failures are not refunded. Its monotonic deadline is metadata for
a future real peer controller. No provider evaluation or deadline interruption
happens here. `checkDecodedRecord()` is a post-provider length check only;
it neither allocates nor decrypts and cannot constrain the provider's earlier
allocation. Empty decoded data is allowed; empty encoded records are refused.

These synchronous readers/writers are caller-confined, borrow stable input and
output streams/byte arrays for each call, and leave stream closure to the caller.
An I/O/framing/protobuf refusal makes that instance terminal, with fixed errors
and no resynchronization or stock fallback. Partial output on an actual I/O
failure cannot be recalled. No allocation/release-fault or hard-death claim is
made. Trusted callers must wire the real security confirmation before exposing
application bytes; constructing this module grants no authentication authority.

## Selected finite cohort V1

[PrisenaGssLimits](src/org/apache/hadoop/hdfs/protocol/datatransfer/prisena/PrisenaGssLimits.java)
is immutable. Its long-valued constructor validates positive values before
narrowing and refuses values above each ceiling, including overflow-sized values;
it never clamps. Lower caps may refuse earlier, including an aggregate smaller
than the per-envelope cap. These are excluded component restrictions selected
under the owner's implementation delegation, not new product configuration or
literal human numeric answers.

| Dimension | Ceiling |
| --- | ---: |
| Encoded control envelope body |65536 bytes|
| Combined inbound/outbound control bodies |262144 bytes|
| Evaluation admissions |8|
| Handshake deadline metadata |10000ms|
| Encoded protected record |65536 bytes|
| Decoded protected record, after provider allocation |65536 bytes|
| Each logical request or ack body |65536 bytes|
| Each message's cumulative encountered wire tags |4096|
| Nesting, root=1 |16|

Envelope/record/logical length prefixes are excluded from their body counters.
Every wire tag counts, including duplicate, unknown, nested and END_GROUP tags.
A fixed stack scans known embedded schemas and matched unknown groups; unknown
length-delimited bytes stay opaque. Scalar varints include legitimate ten-byte
negative int64 encodings. Each contained interval is checked before advancing.
The request/ack or control body is admitted and scanned before generated
Protobuf strings, ByteStrings, messages, unknown fields or lists are materialized.
This bounds the source shape and work at this interface, not total JVM/native
memory or hidden provider allocation. Explicit generated-parser size/recursion
limits are also set; root depth1 maps to parser recursion limit0.

Encoded and decoded limits are distinct. Wrap overhead means a future sender
must obey the actual negotiated RAW_SEND_SIZE and peer receive limit; a64KiB
plaintext chunk is not automatically a64KiB encoded record. This module does
not implement chunking, strict20/context-flags confirmation, live record I/O,
worker admission16/8, listener lifecycle, shared throttlers, DomainSocketWatcher,
request payment, native closure, Host/vault/Reader or application adoption.

## Source and compile identity

[source-inventory.json](source-inventory.json) binds seven unmodified cached
primary context files to Hadoop commit
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`, their modes, exact hashes and original
repository paths. They include the full transitive `acl.proto` schema import.
The original Hadoop distribution [LICENSE](upstream/LICENSE.txt) and
[NOTICE](upstream/NOTICE.txt) are copied verbatim from the exact image and checked
against it. Original Apache notices and even original whitespace are preserved.
This is a finite context-source inventory, not the complete Hadoop source tree.
There is no upstream source patch. New Java source is a separate Prisena module;
this repository has no owner-selected distribution license (root README).
Do not apply Apache licensing to new Prisena files by inference.

[cohort.json](cohort.json) pins the exact cached linux/arm64 image, explicit
ordered328-JAR classpath and four actual JDK17.0.18+8 tool hashes. No config
folder, implicit dot, wildcard, ambient HADOOP/JAVA option or historical
replacement SASL JAR enters the classpath. Actual JAR `javap` output confirms
the relocated CodedInputStream and generated parseFrom interfaces before use.
JAR legal entries and distribution/JDK legal files are inventoried before and
after. The new JAR contains only the seven distinct Prisena module classes and
its manifest, no test or original Hadoop/SASL class.

See [TESTING](TESTING.md) and the compact [verification](verification.json).
Full source snapshots, inventories, command outputs and failures remain at the
exact local receipt paths; summaries do not transfer older GSS proof acceptance.
