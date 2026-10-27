# Actual two-TCP DataNode development source

This excluded source tree implements the first concrete two-listener DataNode
derivative for the accepted controlled Java and DataNode route. Source preparation
alone supplies no compiler, authentication, server, coexistence, native-resource
or application result. No shipping Java version, executable bundle, launcher
trust or production deployment is selected here. The application remains S3-only.

The exact six original-to-derivative conversions are in
[source-changes.json](source-changes.json) and
[controlled-two-tcp.patch](controlled-two-tcp.patch). They change actual DataNode,
DataXceiverServer, TcpPeerServer and ShortCircuitRegistry sources and carry the
already controlled DataXceiver/Receiver handoff unchanged. The two new concrete
classes are [PrisenaDualTransferServer](src/org/apache/hadoop/hdfs/server/datanode/PrisenaDualTransferServer.java)
and [PrisenaLeasedPeer](src/org/apache/hadoop/hdfs/server/datanode/PrisenaLeasedPeer.java).
There is no callback factory, fake GSS participant, fixture-only listener or
alternate receiver implementation.

## Explicit development cohort

Enabled startup requires the new configuration key
dfs.datanode.prisena.gss.development.enabled=true. If supplied, that raw enable
value must be exactly true or false; malformed values do not silently disable
the GSS role. Its explicit GSS bind is a
numeric IPv4 address at dfs.datanode.prisena.gss.bind.ipv4 and an unprivileged
port1024..65535 at dfs.datanode.prisena.gss.port. The stock port must also be
unprivileged and different. Neither address nor service name is inferred from
a peer, NameNode advertisement or host-based GSS name.

dfs.datanode.prisena.gss.principal must be a complete service/host@REALM and
exactly equal the explicit ordinary DataNode Kerberos principal. The existing
DataNode keytab configuration must be explicit. Empty values, ISO control characters (including internal ASCII/C1 controls),
implicit _HOST and configuration interpolation are refused. Kerberos and the
existing javax.security.auth.useSubjectCredsOnly=true policy are required;
sun.security.jgss.native=false is also required explicitly. No property, global
Subject, provider order, profile or login is installed by the new worker path.

This cohort requires all domain socket, short-circuit and domain-data traffic
configuration disabled before either bind. A configured domain path is refused
even if its traffic flags are false. The enabled DataNode constructs the actual
disabled ShortCircuitRegistry constructor: it creates no shared-memory factory
or domain watcher. Domain compatibility and watcher handoff are not qualified.

The single existing admission controller has fixed combined16/GSS8 limits and
no waiting queue. The ordinary maximum receiver configuration must explicitly
be16; changing it to another value requires a newly qualified cohort/restart.
Both kernel backlogs are separately bounded1..128 and have finite1s accept
wakeups. The required explicit
dfs.datanode.prisena.gss.handshake.read.timeout.ms is1..10000ms; the actual GSS
worker sets it on its NIO Peer before any credential, context, receiver or
negotiation call. The actual DNConf operation and keepalive read timeouts must
also be1..10000ms at startup. The immutable GSS leased-peer adapter checks every
later setReadTimeout call against that range, including DataXceiver's post-
negotiation/reused-operation resets;0/infinite cannot silently replace it.
The existing NIO write timeout must be1..10000ms. These are development
source limits; they supply no whole-JVM/native byte funding.

Only one enabled group may exist per JVM. Its static retained owner prevents a
replacement from discarding a failed startup, uncertain close or live transfer.
It is released only after the actual acceptor joins, controller drain, known
listener closes and empty canonical registration map. This restricts the
development cohort and is not a multi-DataNode-in-one-JVM acceptance.

## Actual startup, roles and data path

DataNode validates the explicit policy before its existing SecurityUtil.login.
Immediately after that successful existing login, it captures the keytab-based
Kerberos login UGI once, verifies its exact principal and passes that retained
object through construction. Neither acceptor nor worker rediscovers a login
identity. The [credential audit](CREDENTIAL_SOURCE_AUDIT.md) states the source-backed
non-null login invariant and its global-reset qualification gap.

Every enabled constructor initialization after that capture, including all work
following startDataNode, stays inside the same rollback transaction. A late
cache/OOB/other constructor failure stops and joins the retained group before
the failed construction can discard it. The stock-only cleanup boundary is
preserved. The enabled public runDatanodeDaemon separately covers its complete
actual service-start body with rollback. This includes isDatanodeUp/readiness,
IPC and plug-in startup after construction, covering both standard createDataNode
and direct instantiate+run callers without a duplicate factory rollback.

DataNode retains the concrete group before either bind. The group retains fresh
unbound TcpPeerServer owners before binding, then constructs one canonical
DataXceiverServer and two private role-specific acceptors. Bind/initialization
and Thread.start are serialized against stop. Both acceptors wait behind one
gate until both starts return; partial startup stops the whole group and never
falls back to an ordinary-only listener. An indeterminate Thread.start remains
uncertain even if a later observation looks inactive.

For the enabled ordinary DataNode constructor, both acceptors and the first
BlockPoolManager.refreshNamenodes call are deferred together until every
constructor field is initialized, still inside the same rollback transaction.
Their order is both-start, require-running, first-refresh. startDataNode contains
only the original stock-only refresh when this feature is disabled. No legacy
DataXceiverServer daemon or domain acceptor is constructed/started on the enabled
path, so neither bypasses the transfer start gate. Original HTTP/admin and other
DataNode auxiliary services retain their upstream lifecycle; this source is not
a whole-process producer gate or a subclass/MiniDFSCluster qualification.

Both acceptors are started before the enabled branch calls
BlockPoolManager.refreshNamenodes. The original ordinary SASL receiver and its
supported operations remain the stock worker path. Only the stock streamingAddr
is assigned/advertised; no NameNode record advertises the GSS port. Explicit
client endpoint/SPN mapping remains a separate client-source contract.

Each immutable accepting role admits its actual raw Peer before creating the
per-peer adapter, Runnable, GSS credential, context or DataXceiver. The GSS worker
uses the completed real receiver and DataXceiver.createGss; the stock worker uses
DataXceiver.create. Both pass the very same canonical server. Consequently
balance/read/write/transfer throttlers, their volatile replacement fields,
reconfiguration and outgoing-transfer references are not copied into a second
allowance set. GSS retains the prior complete bounded READ-only admission before
metrics and storage handlers. Block-token, storage, checksum and throttler bodies
are unchanged; their actual token-policy/coexistence qualification remains open.

The admitted adapter supplies only wrapped input/output/channel aliases. Closing
any of those or the Peer requests PendingTransfer.requestPeerClose; it never
independently closes an admitted raw peer. A raw unadmitted rejection is closed
by the controller, and an uncertain rejection remains retained by the group.
DFSUtilClient already attempts Socket close when peer conversion fails, but
does not return that close outcome. The focused TcpPeerServer therefore retains
the Socket as uncertain and never retries close; a later apparently successful
close cannot erase that unknown first outcome. Such conversion failure refuses
clean group cleanup. After actual acceptor joins, the group re-observes the
server's persistent conversion-close status; a listener close that returned
before a late conversion failure cannot authorize releasing the retained owner.
This observation performs no further close. No adverse conversion test is claimed.

Canonical peer registration tracks successful active-metric increments. An
unregistered, duplicate or already removed peer cannot decrement that counter.
The enabled canonical closeAllPeers does not clear maps or reset metrics;
individual worker finally paths remove their registration exactly once.
Thread finally, stream close, map removal and business counters do not retire
the separate controller lease. Only the existing actual worker join can refund it.

## Captured Subject, protection and lifetime

The actual controller worker enters capturedUgi.doAs before any explicit standard
Kerberos ACCEPT_ONLY credential/context creation and stays inside that scope
through receiver construction, DataXceiver.run and finally cleanup. The local
GSSManager selects the explicit Java Kerberos provider for the explicit mechanism
and principal-name OID. This changes only that manager's provider preference.
Finite provider/module/property and experimental enum observations do not prove
the complete accepted Java bundle, signatures, effective policy or distribution.

A Subject GSSCredential already present at creation is refused instead of
borrowing/discarding its shared acceptor SPI. The check and creation use the
public private-credential set lock; the controlled process must not publish
foreign GSS credentials or mutate its provider/login policy concurrently.
Existing keytab/TGT objects remain borrowed from the captured DN Subject and may
be refreshed by its existing login owner. No immutable keytab snapshot, hidden
allocation bound, native erasure or complete source closure is inferred.

The real receiver enforces actual context20/32 metadata, identities, auth-conf
selection, message privacy/QOP and read framing. Its raw endpoint is never used
for the original trusted/privileged/SASL downgrade branches. The existing GSS
participant owns context disposal; the worker separately owns its explicit
credential and disposes it only after known context disposal. Construction or
disposal uncertainty is retained under the group and stops new admission.
A context constructor that did not return cannot authorize disposing its
possibly borrowed credential. Provider-internal partial allocation/cleanup and
all credential roles/expiry remain qualification gates.

## Actual stop observations and limits

Stop prevents admission, closes both listener owners without swallowing close
errors, closes/wakes tracked peers, interrupts owned threads and actually joins
both acceptors and controller workers. Joins share a5s observation budget; native
close/provider calls are not proven interruptible or bounded by that budget.
The enabled DataNode refuses to report completed shutdown or tear down storage
when transfer cleanup remains incomplete/uncertain. It does not manufacture zero
active/read/write/other counters. Existing OOB advice and writer eviction still
use the canonical map; restart/OOB behavior has no runtime acceptance here.

This owner covers its actual acceptor threads and admission-controller workers.
It does not establish that every original BlockReceiver/PacketResponder/outgoing
producer, JVM/native allocation or alias has quiesced merely because a worker
joined. Their complete actual source graph, close outcomes and shared funding
remain open. Original helpers still suppress some errors; no stopped adverse,
fault, sanitizer or hard-death validation is retried or replaced.

The new sources need their own fixed source/cohort compiler control and ordinary/
GSS runtime qualification. Earlier receiver/JDK normal proofs do not qualify
this DataNode startup, role wiring, Subject acquisition, shared service, ordinary
client coexistence or shutdown. No source here supplies application HDFS,
remote attestation, client Host/Reader authority, source revisions, SQL ranges
or native delivery acceptance.
