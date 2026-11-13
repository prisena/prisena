# Controlled HDFS DataNode coexistence

**Selected server contract; excluded sources compile and finite normal
shared-storage/TCP-reuse cases pass. Full coexistence/native qualification remains pending.** The owner explicitly allowed independent
ordinary/GSS ports with legacy algorithms restricted to ordinary clients in
[the recorded answer](https://github.com/prisena/prisena/issues/824#issuecomment-6435824727).
[ADR-0230](decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md)
records that security boundary. Internal READ_BLOCK-only dispatch, immutable
receiver and combined-resource choices are selected under standing implementation
delegation, not separate literal human answers. This guide owns their server
contract. [The implementation plan](HDFS_IMPLEMENTATION_PLAN.md) owns progress;
[HDFS Connections](HDFS_CONNECTIONS.md), [Reader](HDFS_READER.md) and
[remote reading](HDFS_REMOTE_READING.md) retain their client authority/lifecycle
contracts. Current application remote file reading remains S3; SFTP and FTPS
browsing exist only on the opt-in Storage Browser path
(`PRISENA_STORAGE_BROWSER=1`), and HDFS has no application path yet.

## Roles, advertisement and exact client mapping

One controlled DataNode retains its storage/block identity and existing stock
TCP transfer endpoint. A separately bound native TCP endpoint accepts Prisena
GSS connections. The NameNode continues advertising the stock transfer endpoint;
no second DataNode registration, advertisement rewrite, discovery extension or
capability assertion is introduced. Existing domain/local traffic and ordinary
DN-to-DN participants keep their stock path, subject to separate cohort evidence.

| Role | Accepted path and authority |
| --- | --- |
| Ordinary stock listener | Preserve the qualified upstream byte protocol, SASL configuration and supported operations. Legacy algorithms are permitted only here for ordinary Hadoop participants. Actual provider/mechanism/security settings are pinned and tested; this is not approval of every upstream/custom configuration. |
| Prisena GSS-only listener | Immutable explicit GSS receiver, standard GSSAPI/enctype20/actual auth-conf, fixed complete SPN and READ_BLOCK only. Preserve original block-token verification. No ordinary mechanism, lower protection or alternate-path fallback. |

Listener roles do not attest client software. The server cannot identify a
Prisena binary merely from a connection to the stock endpoint; Prisena's strict
client policy and qualified Reader port authority enforce its prohibition.

A Connection explicitly maps each exact NN-advertised stock endpoint to its
permitted GSS connect endpoint and complete service principal. Host-only bounded
resolution freezes canonical numeric addresses/services for that Generation;
the Reader neither discovers nor resolves another endpoint. Duplicate/conflicting
mappings and ambiguous role/endpoint configurations are refused under the
Connection contract. A successful NN observation is not GSS-port readiness or
server-binary evidence. Wrong, stale or stock mappings fail without port probing,
port arithmetic, peer hints, first-frame inference, trial authentication or
fallback. Configuration edits preserve the existing Connection Revision,
original Binding, fixed Generation and retained-Session rules.

When enabled, the new bind endpoint must be explicit, distinct from the stock
listener and compatible with the platform's actual IPv4/IPv6/wildcard binding
semantics. Do not reuse the stock privileged `secureResources` socket. Feature-
disabled mode binds no new port and constructs no controlled receiver. Exact
operator setting names, port values, default/enable behavior and bounded numeric
resource values must be frozen in the reviewed implementation/cohort; this
policy creates no deployed configuration keys or fixture-derived defaults.

## Immutable listener dispatch and service identity

Accepted connections inherit one final listener role, actual bound endpoint and
receiver policy from their accepting server. Role never depends on the peer's
IP/principal, first payload, token/service hint, requested QOP, mechanism factory,
exception or retry. The receiver uses its own accepted listener's actual port
where port-dependent behavior is needed, never the global stock advertised port
as a substitute for the GSS endpoint. Do not change NameNode metadata to make a
single process-wide receiver appear listener-aware.

Keep original ordinary `SaslDataTransferServer`, `SaslParticipant`, client and
global mechanism/provider behavior intact for the ordinary route. Introduce
separately named controlled GSS receiver/participant classes with a complete new
source/runtime-class inventory. The historical proof's replacement of those
stock classes is not the coexistence implementation. No process-global mechanism
switch, cached-provider change or JAAS/security-property rewrite activates GSS.
Common admission/lifecycle plumbing intentionally changes and needs ordinary-load
compatibility evidence even when the ordinary wire bytes remain unchanged.

Capture the existing explicit DataNode login UGI once when initializing the GSS
listener. Require its actual complete principal to equal the configured SPN,
retain that captured UGI and run each handshake under its captured subject with
identity rechecked. No second login, per-peer lookup of a potentially replaced
global login user, `setLoginUser`, ambient keytab/cache, implicit `_HOST`, global
Subject rewrite or new renewal worker is selected. Keep ordinary outgoing and
stock login behavior intact. The exact lifetime/cleanup and source API use of
that capture must be qualified against the frozen JDK/Hadoop cohort.

The two roles may use the same DataNode service key. Listener separation does
not cryptographically bind a Kerberos ticket to a TCP port and does not attest
the patched binary. A principal receives no portable legacy exception: connecting
to the GSS listener always invokes its strict policy, regardless of which other
endpoint that principal uses. A distinct SPN/Subject/key lifecycle is outside
this first contract and would need another reviewed boundary.

## GSS protection, framing and operation gate

Preserve [ADR-0225](decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)
on both Prisena links: only standard Kerberos GSSAPI/enctype20, exact admitted
identities, actual required flags/QOP, phase-specific integrity-protected SASL
layer selection and confidential/integrity-protected application records.
TOKEN/DIGEST-MD5, SIMPLE, alternate mechanisms, raw cipher/CipherOption,
trusted/privileged/local/handshake-secret bypass and proxy/gateway substitution
remain forbidden on this role. The server closes its failed connection; Prisena
retires its owning channel/Generation under the existing client lifecycle.
Ordinary compatibility cannot change that route or restore success. NN policy
is unchanged by a DataNode listener choice.

Control and protected-record framing must check finite lengths before allocation
or collection, with bounded handshake rounds, aggregate bytes, elapsed deadline,
simultaneous sessions and simultaneous raw/decoded/GSS buffers. A protected-
record cap alone cannot bound a logical READ_BLOCK protobuf request spanning
records: separately validate its complete logical length and field/count/work
before any GSS-role message materializer, `processOp` or handler allocation.
Preserve ordinary upstream dispatch/stream semantics; do not apply a new GSS
parser to stock traffic. Exact finite limits, actual provider record compatibility
and all partial/error output ownership must be frozen before implementation/
adoption; old proof limits are historical evidence, not production allowances. JDK/GSS hidden native allocation and failure cleanup remain explicit
qualification gates, never inferred from the number of accepted peers.

After each operation header is decoded and before operation timing/metrics,
`processOp` or any body handler, the GSS role permits only READ_BLOCK. Apply this
to every operation on a reused connection. Non-read operations never reach their
body handlers; no successful read can enable a later write, replication, checksum
or short-circuit operation. The stock role keeps its original supported operation
set. Freeze the exact inherited `Receiver.readOp/processOp` and `Op` sources
before changing this handoff; the preceding cached audit did not inventory them.

The ordinary READ access-token check, storage/BlockSender/checksum path and
selected HmacSHA256/256-bit-key/full32-byte-password block-token policy survive.
A GSS peer does not replace the bearer block-token check or cryptographically
bind that token to the peer, local Job or pathname. Client source/Job binding,
content observation, range quarantine and final NN fences remain independent.

## One combined resource and peer-lifetime owner

Use one DataNode-owned admission/resource owner across stock TCP, GSS TCP and
existing domain traffic. Do not instantiate a second independent allowance set.

- Atomically reserve combined receiver capacity before worker/native-handshake
  construction/start, with a separately bounded GSS subset. Admission failure
  closes the accepted peer; no unbounded worker or waiting queue is introduced.
  Account accepted-but-unadmitted sockets, kernel backlogs/socket buffers and
  partial/error buffers separately under explicit finite cohort bounds.
- Share transfer/read/write/balance throttlers, reconfiguration and existing
  outgoing-transfer references. Opening another listener does not multiply
  concurrency/bandwidth. Topology/role/SPN is immutable until restart. Lowering
  a resource cap cannot erase already-live obligations.
- Each tracked peer lease covers construction and thread-start failure,
  handshake, repeated operations and actual worker finally/exit. Release exactly
  once at actual retirement; listener map removal, close intent or interrupt
  never releases a still-live worker's ownership.
- Listener-local cleanup must never reset DataNode-global active/read/write
  counters. A closed listener, empty map or zero metric does not prove other
  listeners or workers have drained. Release and global observation must remain
  correct when either listener stops while the other still has active peers.

Counts/throttlers are not whole-JVM/native-memory accounting. A bounded byte pool,
fixture JVM limit or observed RSS alone supplies neither covering native payment
nor successful account-zero. The actual allocation graph, JDK/GSS state, all
aliases and all-outcome cleanup remain separate source/resource gates. Prisena's
Host/Reader/Format Worker aggregate and per-Job accounts remain unchanged and
cannot be replaced by these server controls.

## Startup, shutdown and partial failure

Validate enabled policy before accepting traffic. Bind/initialize the stock and
GSS endpoints under one transactional owner before starting their acceptors;
both are ready or enabled startup fails. If the second bind, captured identity,
receiver initialization or acceptor start fails, stop any started work, close
all owned partial resources in reverse order and report uncertain cleanup. No
silent stock-only downgrade or leaked second listener is acceptable. Integrate
actual readiness with DataNode initialization/registration ordering without
claiming that NameNode advertisement proves the GSS listener is ready.

Shutdown stops acceptance on all roles, closes/wakes owned peers, stops and
retires actual handshakes/transfers, then joins both acceptors and every tracked
worker before reporting clean completion. Cover restart/OOB, writer eviction,
failed initialization, reconfiguration and feature-enabled/disabled transitions.
An enabled listener's fatal invariant failure stops/drains the group; no new
listener/role replaces live old sessions. A shutdown deadline produces a failed
or indeterminate cleanup observation, never a fabricated counter zero. Surface
and qualify real close outcomes where upstream helpers currently suppress them.
No production deployment/rollback is executed by selecting this contract.

## Exact source and artifact freeze

The cached source analysis binds Hadoop3.5.0 commit
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0` and retains the old controlled proof's
patch hash `ff02e74dd95a3a3b532d28e2210c4ab7a2b9a7a56245b997f9a7e67c05f7e61e`.
[The preceding analysis](research/hdfs-datanode-coexistence-analysis-20261027.md)
retains its exact original note/source hashes and clearly distinguishes source
findings from execution. It does not inventory a new dual-listener derivative.

Current cached source has one global `datanode.saslServer`/advertised-port handoff.
Each DataXceiverServer creates per-instance throttlers, reads admission counters
before child increments, and has cleanup that resets DataNode-global counters.
Adding another instance unchanged would duplicate resources and corrupt shared
observations. Existing start/join/reconfiguration/outgoing references also target
the stock owner. These are source findings, not executed two-listener failures.
The [pinned dispatch](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataXceiver.java#L227),
[resource owner](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataXceiverServer.java#L184)
and [startup/shutdown owner](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataNode.java#L1661)
supply the source basis; [global login mutation](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/UserGroupInformation.java#L1130)
explains why the GSS role captures its explicit identity. Additional cached
inputs for the listener/resource/UGI findings are frozen below; this documentation
change performs no fresh source download or runtime validation.

| Cached Hadoop3.5.0 input | Bytes | SHA-256 |
| --- | ---: | --- |
| DataXceiverServer.java |17671|`0d89b8bfd6ec9f34834e6ab76e8167cd4424c0d3e6eba2938faf952fd8168c4d`|
| TcpPeerServer.java |3460|`e7ef810b7d00a927724bbcdd981befc0a30f31dc957ce2d3892bf131cf619cb6`|
| UserGroupInformation.java |80541|`57cff8cfc031a745276d3f78066614b44e99911e68ab0690c6a16f8c9d87024b`|

The implementation task must freeze the complete original/changed/new source
and mode/license inventory, exact derivative patch, actual classes/JARs and loaded
origins, Hadoop/JDK/provider/ordinary-client/Rust/MIT/config versions, operator
settings and coherent finite limits. Preserve upstream notices/manifests/licenses
and the historical proof inventory without relabelling or overwrite. A test JAR,
source resemblance, client build identity or successful GSS authentication does
not attest that the deployed endpoint runs the qualified patched cohort.

## Selected controlled Java runtime direction

[The exact OpenJDK source audit](research/hdfs-jdk-gss-metadata-20261027.md)
identifies supported-interface gaps behind stock SaslServer: complete actual
GSS flags/names and non-exporting protection-key type/size/role observation are
unavailable as one adequate metadata path. Some public getters/inquiries can
acquire extra credentials or return secret-bearing key objects. Neither is an
approved metadata-only workaround.

[The source-only option comparison](research/hdfs-gss-provider-options-20261027.md)
describes a controlled JDK/provider seam or a new scoped server MIT acceptor
bridge. These add runtime/artifact or native credential-lifetime boundaries
beyond a DataNode-only Java patch. [The owner choice](https://github.com/prisena/prisena/issues/830)
now records permission for a limited controlled-JDK/provider metadata prototype.
The [finite plan](research/hdfs-controlled-jdk-metadata-prototype-plan-20261027.md)
and [prototype task](https://github.com/prisena/prisena/issues/832) govern its
source/API/build and genuine positive checks. This is no production-runtime,
JNI key-handoff or application adoption. Existing strict policy and all actual
context/record/source/native qualification gates remain unchanged.

A separately frozen [healthy-context RED fixture](../spikes/hdfs-jdk-metadata/positive/FIXTURE.md)
has now established genuine public Kerberos contexts and observed UNAVAILABLE
from that same acceptor's new inquiry. Exact source/module artifacts, actual
loopback KDC sockets and child/container retirement are recorded. The successful
metadata case is now implemented and [compiled](../spikes/hdfs-jdk-metadata/metadata-build-verification.json);
its [separate healthy runtime fixture](../spikes/hdfs-jdk-metadata/green/README.md)
now passes actual strict metadata/fresh-array and one same-context confidential
message checks. This finite metadata result supplies no ordinary-client, SASL,
DataNode listener, production credential handoff or native application acceptance.

The [normal RFC4752 follow-up](../spikes/hdfs-jdk-metadata/rfc4752-positive/README.md)
now verifies the original finite proposal's missing layer offer/selection and
one confidential RFC4422 application record on those same real contexts. It is
a manually driven normal mechanism proof with actual MessageProp/peer-limit and
source/artifact/retirement evidence. It does not qualify stock SASL success-PDU,
Hadoop listener/coexistence, full authentication/resource or native product gates.
The earlier GSS-only record is preserved without relabelling.

The owner accepted the [runtime and update proposal](research/hdfs-controlled-jdk-runtime-direction-proposal-20261027.md)
through [the direct answer](https://github.com/prisena/prisena/issues/839#issuecomment-6444335025).
[ADR-0231](decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md) selects the
conditional long-term Java-base-plus-two-overlay and controlled-DataNode unit,
including operator maintenance, source/trust, enabled startup refusal, per-update
requalification and whole-unit upgrade/qualified rollback. These are accepted
requirements whose startup/distribution/update implementation and qualification
remain open. The exact experimental API/module manifest and normal proof do not
select a shipping Java baseline or qualify actual receivers, ordinary coexistence,
remote binary attestation or application HDFS. An unchanged-JDK native bridge is
not an automatic fallback; the captured UGI/service identity and no-key-export
boundary survive.

## Excluded component prerequisites

The [component source tree](../spikes/hdfs-dn-coexistence/README.md) now contains
separately named GSS wire readers with real generated Hadoop protobuf parsing
after finite schema-aware preflight. Its [framing guide](../spikes/hdfs-dn-coexistence/framing/README.md)
owns the exact component maxima, command, source/JAR/class/license identities and
finite pure-test record. This is reusable component code awaiting actual receiver
wiring; no DataNode listener, authentication, provider wrap/unwrap, shared
throttler, socket/worker drain or ordinary-client coexistence is qualified.
The declared deadline is not interruption proof, and encoded/decoded limits do
not fund or bound the provider's internal allocation. The complete selected
server contract above and evidence gates below remain open.

The [lifecycle prerequisite](../spikes/hdfs-dn-coexistence/lifecycle/README.md)
now implements one local combined/subset admission controller for opaque stock,
GSS and domain roles. It owns actual worker construction/start and caller-driven
join before retirement. Peer close, interrupt and finally do not refund a live
worker. Selected immutable component maxima are 16 combined and 8 GSS with no
admission queue; lower validated caps and bounded per-call waits are available.
Real Pipe/Thread consumers do not qualify actual Hadoop Peer/acceptor wiring,
domain-watcher handoff, shared throttlers, full socket/startup/shutdown ownership,
byte funding or failure/hard-death cleanup. These remain separate integration
gates, and the component limits are not deployed server configuration.


## Actual GSS receiver prerequisite

The [receiver module](../spikes/hdfs-dn-coexistence/integration/README.md) and
[actual Hadoop dispatch derivative](../spikes/hdfs-dn-coexistence/integration/derivative/README.md)
now compile against the exact original/source/module cohort. Owned new code has
zero warnings; only three literal unchanged DataNode diagnostics are accepted
under a source-bound policy, retaining both earlier prerequisite refusals. The
[compiler record](../spikes/hdfs-dn-coexistence/integration/compile-verification.json)
binds repeated class/JAR bytes and all actual tool/container retirement.

The [separate healthy receiver proof](../spikes/hdfs-dn-coexistence/integration/normal/verification.json)
uses the actual artifact and real contexts for Hadoop/RFC4752 completion,
confidential chunking, reused bounded READ/ack parsing, normal EOF and actual
worker/process/context/credential/socket cleanup. Runtime class origins and the
known identical protobuf copies are explicitly scoped. This is a normal module
proof using public inputs; no DataNode listener, original READ-token check,
BlockSender/storage path, ordinary-client coexistence or full resource/native/
credential/source/application/distribution gate is qualified. The selected
contract above remains required before real server adoption.

## Required evidence; none supplied by this policy

| Gate | Genuine observation required |
| --- | --- |
| Ordinary positive coexistence | Unmodified ordinary Java client against the dual-listener server's stock endpoint: independent-oracle multi-block sequential/positioned/reused reads; ordinary write/close/readback only in an explicitly owned disposable fixture. Reverse-direction stock control does not substitute. |
| Prisena positive coexistence | Actual exact20-only NN and mapped GSS-port auth-conf/identity with unchanged valid READ-token check, oracle-equal bounded/random ranges, and a closed file produced by the ordinary client. Existing historical20/19 proof is not relabelled20-only. |
| Role/operation isolation | Wrong/stock endpoint fails without fallback; every GSS reused operation is READ_BLOCK or refused before metrics/body dispatch; ordinary stock operations/token semantics remain supported. These endpoint/operation checks do not authorize retrying stopped malformed/replay/sequence validation. |
| Combined resources | Simultaneous ordinary/Prisena readers, exact/+1 combined and GSS-subset pressure, shared throttler/reconfiguration behavior, no doubled allowances and exactly-once retirement across construction/start/handshake/transfer paths. |
| Lifecycle | Busy second bind, bad captured SPN, initialization/start failure, active and idle stop, both-listener/worker join, enabled/disabled restart and actual cleanup with no global-counter reset/double release. Close intent, metrics and timeout are not stop proof. |
| Rollout scope | Owned fixture restart/upgrade/rollback with ordinary read/write/readback and fail-closed stale Prisena mapping. Multi-DN pipelines, replication/reconstruction and mixed server states need separate actual positive cohorts before any shared multi-DN claim. |
| Coherent adoption | Exact full source/artifact/license/loading/algorithm/native allocation and cleanup cohort, client source/Host/Reader/funding/final-receipt gates, real native Parquet/Preview/SQL and packaging/distribution evidence. A compatibility policy alone completes none. |

Ordinary fixture writes are testing authority over owned disposable data; Prisena
stays read-only and gains no production data-write, automatic installation or
cluster-administration grant. Shared deployment/rolling-change compatibility is
unqualified until the applicable actual cohorts pass. The platform-stopped
abnormal SASL validation remains stopped and unqualified; no new role positive
substitutes for that gate. All full modern/native/source/funding/rollout and
application acceptance obligations remain pending in their owning tasks.

[Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826) owns the derivative source/configuration freeze, implementation and finite positive verification. [Choose ordinary-client coexistence for controlled DataNodes](https://github.com/prisena/prisena/issues/824) owns the human policy resolution; neither closes application or full credential/source qualification.

## Owned-fixture acceptance and operator deployment — decided 2026-10-31

[ADR-0245](decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
D-H14, decided under the owner's 2026-10-31 delegation, keeps
[#826](https://github.com/prisena/prisena/issues/826) off the application
acceptance path on the owned fixture. Stage F uses the controlled DataNode
derivative that passed the normal cohort H, the ordinary TCP-reuse case D and
the four-peer overlap case A recorded below. Restart, rolling upgrade,
rollback and multiple DataNodes remain operator deployment qualification under
#826, so the rollout-scope gate above stays open. A deployment needs an
operator-installed controlled Hadoop 3.5.0 DataNode cohort, and its restart
and rolling upgrade are not qualified. Acceptance on the owned fixture is
evidence about the client and the Reader, not a product capability or
deployment claim; the coexistence and runtime gates of
[ADR-0224](decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md) and
[ADR-0231](decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md) still
apply to deployment and to any support claim.

The [HD-8 acceptance fixture](../spikes/hdfs-app-acceptance/README.md), merged
in [#941](https://github.com/prisena/prisena/pull/941), supplies that
derivative: its `read` profile rebuilds the controlled DataNode inside the
container and requires every class of the two JDK module overlays,
`receiver-only.jar` and `dual-listener.jar` to equal the H cohort's byte for
byte. Its [verification record](../spikes/hdfs-app-acceptance/VERIFICATION.md)
shows the rebuilt DataNode listening on its GSS port while the NameNode still
advertises the stock endpoint. No GSS READ_BLOCK client has run against it
yet; the first is the Rust DataNode transport of HD-11 and HD-12. That record
is protocol-library proof of the fixture, not application acceptance.

## Current excluded development source

[The actual two-TCP derivative](../spikes/hdfs-dn-coexistence/integration/dual-listener/VERIFICATION.md)
now passes paired original/joint/lifecycle/strict-owned compiler controls with
source-bound exact diagnostics and two disjoint production JARs. It implements
ordinary/GSS accepting roles in one actual DataNode and canonical server, captured
UGI workers, combined admission, actual peer/worker ownership and transactional
startup/stop source. The finite first source requires IPv4/unprivileged ports,
disabled domain/short-circuit traffic and fixed timeout/admission bounds. These
are development-source restrictions, not installed operator defaults or domain,
subclass, MiniDFSCluster, restart, OOB or full process-producer acceptance.

Compilation executes none of those services. The separate [first normal shared-storage cohort](../spikes/hdfs-dn-coexistence/integration/dual-listener/normal/README.md) now records successful actual NN/DN startup, unmodified ordinary Java write/close/readback and sequential/positioned public-stream reads, plus seven oracle-equal GSS READ_BLOCK/ACKs on the same connection over six real blocks. The [ledger](../spikes/hdfs-dn-coexistence/integration/dual-listener/normal/VERIFICATION.md) retains failed-first A–G and successful H with exact inputs/classes/artifacts,16 zero-exit waits, actual NN/DN stop-return markers and owned cleanup. The final finite fixture explicitly configures both HTTP filter credentials, image/edits paths, internal Jetty port19969 and positive64MiB additional-volume headroom under its unchanged384MiB state cap.


The separate [ordinary TCP-reuse case D](../spikes/hdfs-dn-coexistence/integration/dual-listener/tcp-reuse/VERIFICATION.md)
now proves one actual stock peer across two complete first-block oracle reads:
the same actual worker Thread object, stable independently owned socket inodes
and reversed tuples agree across12ms/11ms observations,38ms in total. All17
actual child waits and normal NN/DN/KDC/container cleanup pass. H's105 inputs
remain unchanged; the separate67-input cohort records its own failed-first A–C.
Its observer-only FD census is explicitly1024 entries after the original256
ceiling was exhausted; actual client/DN counts are340/383. It leaves source authority,
funding and service capacities unchanged. The source-derived first-ACK inference
qualifies neither final status write nor final server consumption.

The separate [four-peer normal case A](../spikes/hdfs-dn-coexistence/integration/dual-listener/overlap/VERIFICATION.md)
now observes two ordinary and two GSS ESTABLISHED peers after real valid reads
against the same actual DN/storage. Two censuses bind all eight reversed
PID-owned endpoints in one shared TCP table, with stable inode/FD/tuple identity.
Ordinary readers each match65536 bytes and preserve position zero; GSS readers
each match offset17/length1025. The censuses take102ms/21ms and first GO through
all FINISH/EOF writes takes409ms inside fixed2s/1s bounds. All20 actual child
waits return0 with normal service/KDC/container/private-state retirement and
stable source/runtime/class identities. H105 and TCP67 stay immutable; the new
64-input cohort includes its own exact sources, mode inventory and independent
source/runtime reviews. This finite presence observation does not qualify
simultaneous active payload reads, combined resource pressure, shared funding or
throttler behavior, general ordinary load, restart or rolling changes.

This is a normal linux/arm64 cached historical-Java cohort, not full modern/native acceptance or an operator/shipping baseline. Actual NN20 metadata, broader ordinary-load compatibility, concurrent shared-resource/throttler behavior, restart/rollout, global-login invariants, full credential/source/native allocation/funding, Host/Reader and application gates remain open. Original context sources, exact patch and the compiler record retain their own scope; no positive result retries or replaces the stopped qualification.


## Explicit T-N5 variant source route — 2026-11-08 checkpoint

The ordinary read fixture’s original five Java files, old inventories, default acceptance.py/stage_controlled source path and normal class-equality gate remain byte-identical. T-N5 is assembled only through the explicit [variant source/reproducer guide](../spikes/hdfs-app-acceptance/tn5/README.md), with six separate source-overrides and exact mappings to logical compiler inputs; no ordinary source is overwritten to select it. The persistent assembler reads pinned repository source/legal/JDK-metadata inputs and copies the exact literal compiler policy, then checks76 assembled source pins plus336 fixed image pins against all412 actual1401 inputs. The persistent compile/pack/freeze tools, fixed sandbox recipe, class contract and effective-policy-contract file are included, rather than depending on an old TMP packet.

Actual1401 A/B compiler/puremetadata and actual1403 JAR packaging already passed; their source/class/JAR bytes are reused, not rerun or learned into old normal expectations. Receiver03209fd534bcab938de8276fac200a59dddeb16583847c58606b6e261dfbeace, duale6e5cedcb22b60715d7ef63d1978c3bb5c4d47b31835dc15099f304833088c55 and actual1403code-policy identity34dbd9afb2908265afd491a1ebd66332be2b24873f79d7077ad14023e4d49ec5 remain scoped artifact facts. Fresh compiler receipts require external Root-frozen rawSHA plus the same immutable source/class contract; no self-approved bool or automatic expectation update is allowed.

Default-off startup-frozen denial occurs only after actual GSS privacy and original token checkAccess, for one exact reviewed HD16 Alice block/range. Finite input/object policy is2048ASCII,14 valid/malformed at most15 fragments,one slot,original combined16/GSS8 with ref+int per Xceiver,one bounded log,TTL<=60s,no new thread/FD/queue/port; no JVM/native/RSS hard bound or old-payment claim. Reader wire/network/grant/money and NN/KDC/keys/keytabs/TGTs/Bob/seeded namespace are unchanged. Server has no JobId/path wire attestation: exact reviewed witness mapping and exclusive actual Job/connection counters are the stated correlation. Both real Root-approved request-plan/source-review rawSHA values enter final armed identity; external review receipt remains with coordinator.

Complete new Java+both overlays+receiver/dual/lifecycle+effective policy is a distinct exact unit, without old-normal equality or single-JAR hot replacement. FullDeploymentWholeUnitReady and loaded-runtime qualification remain false; actual configured deployment bytes/origins/runId/epoch and native evidence stay UNRUN. Independent disarmed startup requires THREE separately authorized whole-DN actions: old→newDISARMED→newARMED→old. Stock/GSS/auxiliary listeners share that JVM. Exact reviewed source/compiler/JAR/policy is prerequisite, not a circular prior runtime PASS of the experiment itself. Source/doc/tool installation requires an idle boundary after the previous runner has closed and source-before/after closure is verified. The complete required twelve-command matrix is then rerun against the installed source; live DN/App remain post-CODE and specifically authorized. No implicit service action, hidden restart/re-arm or reset/reseed follows.
