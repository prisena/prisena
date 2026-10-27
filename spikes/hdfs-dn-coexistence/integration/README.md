# GSS DataTransfer integration sources

These separately named Java sources implement the GSS participant, Hadoop
control receiver and confidential streams for
[Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826).
This guide owns their source contract; source preparation alone supplies no
compiler, runtime or listener result. Actual verification belongs to the separate
[ledger](TESTING.md). No listener, DataNode bootstrap, captured-UGI factory,
credential import or application capability is installed by these sources.
These four new classes do not replace the stock Hadoop SASL classes. The separate
[Hadoop dispatch derivative](derivative/controlled-read-dispatch.patch) changes
the actual Receiver helper and DataXceiver dispatch. Its paired compiles pass
within the [finite compiler record](compile-verification.json); it remains
unwired to a running DataNode.

The separate [two-TCP DataNode development derivative](dual-listener/VERIFICATION.md)
now composes these sources with actual shared listener/admission/worker plumbing
and passes its own fixed compiler controls. It still has no running DataNode,
shared-storage, ordinary-client coexistence or application acceptance. Its result
is separate from this receiver's prior compiler/normal evidence.

## Public interface and ownership

`org.apache.hadoop.hdfs.protocol.datatransfer.prisena.PrisenaGssDataTransferReceiver`
implements `Closeable`:

```java
public PrisenaGssDataTransferReceiver(GSSContext acceptor,
    String exactAcceptorPrincipal, PrisenaGssLimits limits,
    InputStream input, OutputStream output) throws IOException;
public void negotiate() throws IOException;
public IOStreamPair streams() throws IOException;
public Optional<OpReadBlockProto> readReadBlock() throws IOException;
public ClientReadStatusProto readClientReadStatus() throws IOException;
public void close() throws IOException;
```

A trusted admitted worker supplies one fresh, never-evaluated, unestablished
acceptor created with explicit standard-Kerberos ACCEPT_ONLY credentials under
the captured DataNode UGI. The receiver creates no GSS context or credential,
performs no login/default lookup and installs no global Subject, provider, JAAS
or property change. The existing `javax.security.auth.useSubjectCredsOnly`
property must already be explicitly `true`; the constructor reads and requires
that policy instead of setting it. Exact installed/provider/module origins and
the external context/credential creation path must be source-qualified separately.

The successful constructor transfers exclusive context ownership. Every
receiver allocation and argument check precedes the final participant ownership
assignment. On constructor refusal the caller still owns and must dispose the
context. Public state checks require an ExtendedGSSContext, acceptor side,
unestablished and non-protection-ready state. Public GSS has no proof of unique
aliases, a previously unused context or the supplied credential's origin; these
are explicit trusted bootstrap obligations, not properties inferred from those
booleans. Neither caller nor another thread may reuse/mutate/dispose the context
after transfer. No context, credential, key or helper handle escapes this module.

Construction, negotiation, stream use and close occur on the same actual worker
thread, within the retained captured-UGI `doAs` scope. There is no cross-thread
ownership-transfer method or acquisition callback. The DataNode bootstrap
must create the context/receiver and call `DataXceiver.createGss(...).run()`
inside its admitted worker; constructing a receiver on the acceptor thread and
passing it to another worker is unsupported.

Negotiation is a separate call on an already returned owner. Any failure leaves
that owner available to `close()` in the caller's finally. All later operations
refuse after protocol/provider/I/O failure; there is no resynchronization or
stock/lower-protection fallback. Errors contain fixed local text, without raw
provider/peer messages or causes. Refusal does not start another error-envelope
write that could obscure the original failure or extend a blocked handshake.

Raw streams and the Peer remain borrowed. The external peer/lifecycle owner must
set actual socket deadlines, close/wake blocked I/O on stop and join the real
worker. Closing the receiver or either protected stream disposes the context;
it does not close the borrowed raw streams/Peer or refund a worker. Successful
dispose is idempotent. A thrown dispose error retains an uncertain context owner,
does not automatically retry and must not be reported as clean native retirement.
The external explicit credential owner must outlive successful context disposal;
failure cannot be silently treated as permission to erase its obligations.
The receiver drops its retained decoded-record reference on close. None of this
proves key/data erasure, hidden alias release or all-outcome native cleanup.

## Actual protocol implementation

The private `PrisenaGssParticipant` owns the same actual context throughout.
Before the first `acceptSecContext`, a finite definite-DER InitialContextToken
header check requires the exact standard Kerberos OID. It inspects no AP-REQ
fields and prevents an alternate-mechanism token from selecting a provider
before the established-mechanism check. It uses no internal JDK header class.
The currently selected trusted JDK context/credential source remains a required
prerequisite; this small header check is not a generic ASN.1 or ticket parser.

The receiver consumes Hadoop's original four-byte DataTransfer SASL magic and
uses the existing `PrisenaGssFrames` for bounded SUCCESS control envelopes.
It admits each accept/control-wrap/control-unwrap before that provider call and
checks the framing owner's monotonic deadline before and after blocking work.
The mutual-Kerberos route requires the actual final nonempty server token, then
the actual client's empty SASL adapter response. It never calls the established
GSS acceptor with that empty response.

The server offers auth-conf only with its exact encoded receive maximum. Offer
and selection use integrity-only wrap/unwrap, actual QOP0/privacy=false and clear
duplicate/old/unsequenced/gap status. The selection must contain exactly four
bytes, layer0x04 and a positive unsigned24-bit peer receive maximum. There is no
authzid suffix or arbitrary identity mapping: absent authzid authorizes the
checked complete actual GSS source principal as itself. Protected streams become
available only after this actual selection/context confirmation and a flushed
terminal Hadoop SUCCESS envelope with empty payload. That outer reply is required
by the bounded Hadoop control client even though the completed RFC4752 mechanism
has no further GSS output token. It invokes no extra accept/evaluation. The earlier
manually driven RFC4752 fixture did not qualify this Hadoop success-PDU handoff.

Context confirmation requires actual established acceptor state, exact standard
Kerberos mechanism, the supplied complete target SPN, stable complete source
identity and the actual prototype `int[9]`. It checks schema/phase/side1, actual
20/32, role0..2, stored/effective domains, the exact replay/sequence OR coupling,
required0x3e/forbidden0x41 and no already-held delegated credential. Safe public
service getters agree with those effective bits. Later metadata must equal the
initial validated observations. No acquiring delegation getter or secret-bearing
session-key inquiry is invoked; the metadata's phase remains GSS-only.
No getLifetime or actual credential/ticket-expiry observation is supplied here.
Those validity/source/role checks remain explicit external-bootstrap and full
credential qualification gates; a successful metadata inquiry is no expiry grant.

Application wrap and unwrap check actual privacy=true/QOP0/clear supplementary
statuses before writing or exposing data. Output splits each caller write using
the same context's actual confidential wrap-size limit for the smaller of the
peer receive cap and local encoded cap, also respecting the local decoded cap.
Every actual returned token is checked against that encoded limit before the
existing framing writer emits its unsigned32-bit length prefix. The four-byte
prefix is excluded from the negotiated token cap. No raw socket stream or
SocketOutputStream fast path is returned to BlockSender.

Input retains at most one checked decoded provider record. Only raw EOF before
the first record-prefix byte is clean: a shared PushbackInputStream(1) peeks that
one byte and otherwise returns it to the exact existing framing reader. Partial
prefix/body EOF and I/O failures remain terminal. At most eight consecutive
empty decoded records are skipped during one refill; a ninth refuses rather
than allowing unbounded empty-record work in one InputStream call. The private
`PrisenaGssReadInput` is the same bounded READ_BLOCK/ack parser over that protected
input. Public `readReadBlock` and `readClientReadStatus` retain every parser
refusal under the receiver's terminal state before returning an error, so an
already-issued protected output cannot continue after logical admission fails.
No independently terminal parser handle escapes the receiver.

## Bounds, compiler inputs and remaining work

All control/aggregate/evaluation/deadline/record/logical-message/tag/depth bounds
come from the existing immutable `PrisenaGssLimits` (including its current
64KiB record/message maxima, eight evaluation admissions and10-second handshake
deadline). Magic is four additional fixed bytes; framing prefixes retain their
documented exclusion from body counters. Complete principal strings have an
additional4096-byte UTF-8 ceiling, reject control characters and implicit `_HOST`,
and require a supplied realm; the target additionally requires service/host.
These are finite implementation bounds to freeze with the actual cohort, not
production constructor allowances or literal owner-supplied numbers.

Deadline observations do not interrupt a blocked peer/provider operation.
Provider outputs are checked after provider allocation. No caller buffer bound,
thread count or framing cap supplies JVM/native allocation funding. Socket
timeouts, peer closure, actual producer/worker retirement, shared resources and
failure/hard-death cleanup remain the external Hadoop integration's obligations.

The first compile/source freeze needs these exact inputs:

- These four new sources and README; existing framing sources/limits and their
  inventoried original Hadoop protobuf/Receiver/Op/schema and legal inputs.
- Exact Hadoop3.5.0 ordered classpath, particularly `IOStreamPair`, generated
  DataTransfer messages and `DataTransferSaslUtil.SASL_TRANSFER_MAGIC_NUMBER`.
  Preserve original manifests/notices and exclude historical replacement SASL
  JARs, ambient config/classpaths and wildcard paths.
- The reviewed controlled `jdk.security.jgss` enum overlay for compilation, exact
  JDK17 source/target/system tools and explicit annotation/implicit compilation
  disablement. New owned sources require `-Xlint:all -Werror` without suppressions.
- For source review, the pinned GSSContextImpl header/credential routing and
  GSSHeader/RFC2743 InitialContextToken encoding, existing public GSSContext and
  MessageProp sources, provider metadata case and all current module/JAR hashes.
  The private JDK header implementation is source context only, never an import.

The meaningful first behavioral check is a separately frozen healthy normal
public initiator driving this actual receiver's Hadoop envelopes, standard
offer/selection/default self-authorization, final empty Hadoop SUCCESS and
confidential records, then the bounded READ/ack parser, clean record-boundary
EOF and actual successful dispose.
It must use genuine explicit contexts and the real interface, with no fake GSS
implementation, synthetic metadata/private hook or acquiring fallback. A compiler/controller setup failure cannot be called a behavioral RED; actual
runs and their limits belong to the separate verification ledger. The exact source/artifact/cohort must be reviewed
and frozen before compilation or later authentication. No adverse/sanitizer/fault/death
variant or preserved stopped-source validation is part of this work.

Actual DataNode/two-listener/bootstrap wiring, shared throttlers/admission,
READ token/storage semantics, ordinary compatibility, maintained Java bundle,
full source/native/default-path closure, credentials/erasure/funding and native
application/distribution acceptance remain unqualified. Prior JDK/RFC fixtures
remain separate evidence and do not qualify these new source bytes.
