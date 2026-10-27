**Actual normal proof passed on2026-10-27.** The separately recorded
[verification](verification.json) binds the exact31-input packet and actual
receiver artifact. The healthy Java initiator observed final empty Hadoop
SUCCESS, two READ/ack pairs and stream reuse,1025-byte output in three protected
records and33-byte output in two records. Actual token maximum503 stays within
the selected512-byte client receive cap. Both worker joins and all eight process
waits/normal exits, source/artifact/class-origin stability and private/container
cleanup passed. This qualifies the receiver transport/parser module only, not
DataNode listeners, HDFS storage/token authorization, ordinary coexistence or
application/full authentication/resource/delivery gates. The source contract
below records its pre-execution review stage; current results live in the
[verification ledger](../TESTING.md).

# Normal public GSS DataTransfer receiver proof

**Normal consumer input definition; no consumer compilation or authentication
execution yet.** Actual receiver compile-B prerequisites are bound separately.
Actual outcomes belong in a separate verification record after the complete
source/artifact/controller cohort is reviewed and frozen. This tests the real
[receiver module](../README.md), not a replacement GSS implementation or the
earlier standalone metadata consumer.

## Selected public seam and normal oracle

One real server worker creates explicit ACCEPT_ONLY credentials and a fresh
standard-Kerberos context within its explicit JAAS Subject scope. That same
worker transfers exclusive ownership to `PrisenaGssDataTransferReceiver`, calls
`negotiate()`, uses its public `readReadBlock()`, `readClientReadStatus()` and
`streams()`, and closes it before
retiring the credential. No server context alias is used after transfer.

A second real worker owns the explicit initiator and independently encodes
Hadoop magic and generated SUCCESS envelopes over one owned loopback TCP61190
connection. It consumes the actual final server GSS token, sends the actual
null/zero client result as an empty SUCCESS adapter response, checks the
integrity-only auth-conf offer, sends an exact four-byte auth-conf selection,
and requires the terminal empty Hadoop SUCCESS before application records.
Client identity/mechanism/safe service flags and every actual client-side
MessageProp are checked; the receiver's own provider metadata and message
checks execute through its public seam. There is no acquiring delegation getter
or secret inquiry. No additional external query keeps an alias of its context.

The approved finite client receive cap is512 protected-token bytes; the server
uses the existing65536 cap. Two generated READ_BLOCK requests contain fixed
fictional public fields and no block token. The first request spans three real
confidential records; its CHECKSUM_OK ack follows the received public response.
A second request/response/SUCCESS ack reuses the same receiver and returned
streams. Logical parsing stays
behind the receiver's public methods; no escaped parser handle is retained.
The server writes1025 fixed public
bytes in one call, requiring at least three actual records of at most512 token
bytes, then a33-byte response using both single-byte and array writes. Independent
literal SHA-256 values and byte literals are the response oracles. The client
half-closes output; the receiver observes stable clean record-boundary EOF.

Both actual workers must join after context/credential cleanup. Main owns the
listener and peer sockets; socket closure or interruption does not stand in for
join. An incomplete worker retains its Subject/login obligations and fails the
fixture. Normal success requires no forced wakeup or interruption. Cleanup and
failure-path code is conservative but no fault/death/timeout behavior is qualified
by a normal run. Socket timeouts bound these local I/O operations; they do not
interrupt every possible provider/native operation or prove byte funding.

## Reuse and execution gate

The planned private KDC setup reuses exact hash-pinned ordinary definitions from
the audited [healthy fixture](../../../hdfs-jdk-metadata/positive/FIXTURE.md)
and [module artifact gates](../../../hdfs-jdk-metadata/green/README.md), never
their `main` functions or historical tool collectors. Source inputs, the actual
new receiver/framing compile JAR and its receipts, exact Hadoop classpath,
runtime/tools, module JARs, class origins and the snapshot manifest must bind
before a compiler or native helper is invoked. Pending artifact fields cannot
be replaced with a previous module result or a compiler error called RED.

The runtime remains the exact historical Temurin17.0.18+8 image plus reviewed
module overlays solely for this finite fixture. The [maintained Java candidate
research](../../../../docs/research/hdfs-maintained-jdk-candidates-20261027.md)
is separate; no shipping baseline is selected. Preserve the existing private
loopback-only KDC, explicit profiles/principals/keytabs, native MEMORY admin cache,
non-prompting per-instance JAAS, Subject-only policy, default in-memory replay
cache and stripped environments. Credentials/raw provider diagnostics stay only
in owned private container tmpfs and are removed only after actual child waits.

No malformed input, failed authentication, replay/order/tamper, sanitizer,
fault-injection, abnormal sequence or stopped validation is included. Success
would prove this real receiver seam on the finite normal cohort; it would not
prove actual DataNode wiring, HDFS storage or token authorization, ordinary-client
coexistence, complete credential/native/source closure, funding or application
adoption. Final source/schema/payload review remains required before any run.

Origin checks are scoped to the eight exercised receiver/framing classes, five
existing JDK/provider classes, and seven exercised Hadoop/protobuf classes:
IOStreamPair, the READ_BLOCK/ack/SUCCESS generated messages, ExtendedBlockProto,
relocated CodedInputStream and ByteString. Five resources must resolve uniquely
in the exact328 hashed JARs. Only CodedInputStream and ByteString permit the
existing two copies of `hadoop-shaded-protobuf_3_25-1.5.0.jar`, in the explicit
`common/lib` then `hdfs/lib` order. Both exact image paths must have pinned SHA-256
`b3182ff49abd6c3ee0f0504bcea027434e7f2dfd7b5cc7111c6292ba3e9f3b8e`,
and each pair of class-resource bytes must compare equal. The receipt records
both candidate paths/JAR hashes/class-entry hashes and that byte comparison.
It selects the first explicit candidate before checking the actual class-load
trace; different bytes, unknown duplicates or an unexpected actual source URI
refuse the proof. No generic duplicate allowance or fallback is introduced.
The selected class-entry hash and source URI remain measured. The inlined magic
constant does not imply DataTransferSaslUtil was loaded. This finite class set
does not establish complete loaded-class or native closure.

## Frozen-input and ownership plan

The selected snapshot has31 files plus its generated manifest: five own execution
definitions, nine exact borrowed helper/source/evidence inputs, eight module-B
inputs, the exact ordered328-JAR Hadoop cohort metadata, and eight actual new
receiver compiler/source/JAR inputs. `receiverBuild.status` is now bound to the
actual successful compile-B records:63 frozen source inputs, original15-class
controls,12 owned classes,12 unchanged DataNode/Server classes and a60960-byte
receiver JAR with18 non-directory entries. Its hash is
`7d84dd4fdb345677fd73638efbc5332b858f6c73cd1c20b5710ed991c77932eb`.
The source/receipt/parent/JAR facts were independently read and checked before
binding; no compiler or authentication was invoked by that binding operation.
The complete bindings live in `cohort.json`. They qualify only that finite
compile, not normal receiver behavior. Both controllers refuse any pending or
incoherent artifact state before Docker dispatch or helper import/native work.
Replacing any artifact requires a new reviewed source freeze.

The outer controller takes explicit absolute local paths and creates a fresh
input-only snapshot and private Docker configuration separate from output. The
selected image is
`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`.
The intended container is read-only with network-none, no published ports,
2 CPUs,768MiB,96 PIDs,64MiB `/tmp` and32MiB private `/state` tmpfs. Snapshot input
is at most4MiB and sanitized host output at most1MiB. The outer deadline is180s
with a5s kill interval; Java is supervised for45s, and its two workers have a30s
normal join deadline plus5s cleanup join. These controls do not establish native
allocation accounting or all-outcome retirement.

After actual child waits, the inner owner checks source/runtime/Hadoop/class
stability, removes only the private state/code directories it created and emits
one bounded `fixture-result.json`. Raw diagnostics and credentials are never
host output. Outer retirement requires actual owned-label inspection, wait,
remove and explicit no-such-container confirmation; uncertain cleanup cannot
be reported as absence. No cleanup fault or forced-death scenario is tested.

The Java consumer emits only the fixed48-field
`prisena-receiver-normal-v1` schema: observed normal negotiation/read/record
counts, token maxima, actual worker/close return flags, and fixed stage/exception
class/numeric status fields. It emits no context handle, credential, token,
principal-derived secret, exception message/cause or provider log. The inner
record's `receiverNormalObserved` is true only after validated public success;
complete authentication, storage/token authority, native closure and product
adoption remain false.

After all actual bindings and controllers are reviewed, the proposed invocation
is as follows. The paths are operator inputs, not historical machine defaults;
this command has not been executed:

```bash
python3 spikes/hdfs-dn-coexistence/integration/normal/run_fixture.py \
  --docker-cli /absolute/path/to/docker \
  --docker-socket /absolute/path/to/docker.sock \
  --module-build-output /absolute/path/to/verified-module-build \
  --receiver-build-output /absolute/path/to/verified-receiver-build \
  --output /absolute/path/to/fresh-normal-output
```
