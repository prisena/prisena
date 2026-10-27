# Separate ordinary-TCP container controller candidate

This is an **unbound, source-only draft**. It has not been imported, compiled,
run, authenticated or connected to any service. It changes no worktree file and
does not change H's sources, snapshots, results or qualification. Its first
admission gate rejects `EXTRA_COHORT_SHA256='UNBOUND'` before private state,
dynamic definition loading, compilation, credentials or subprocess creation.
Only a separately frozen/reviewed cohort and host may make it executable.

## Immutable base and separate owned inputs

Use two read-only mounts. `/input` is EXACTLY the original H snapshot:105 files
plus its original20547B input manifest, SHA256
`b0e31e872b5657b90c24552f6c11f6401ee421c7439a60606a5b22c7082a654c`.
No new file belongs there: H.input_checks deliberately rejects extras. The
base driver is `69613bd499347b37d6140c10625ab41f420aa7e2b5d9668b888092108d4b805f`,
and its cohort is
`bf7316112f5d1476f13b1ba150095f07a27865b21e302f976e6076b7ea08eb13`.
The host reconstructs H's original insertion-order manifest bytes and verifies
these identities, rather than using a new collector order with an equivalent
JSON object. H source files and producer receipts/artifacts retain their modes.

`/reuse-input` contains this new driver, `run_fixture.py`, a new `cohort.json`, its own manifest,
the two new public Java sources, and explicitly selected source/legal evidence.
It has no implicit recursive source inclusion. Its bound cohort `repositoryInputs`
maps every extra selected input except fixture.py/run_fixture.py/cohort.json to its explicit
repositoryPath and exact SHA/bytes/mode;
the private host also binds its own executed source externally and the new
container driver. This follows H's acyclic hash chain: host DRIVER_SHA binds
the inner driver; inner COHORT_SHA binds the cohort; the cohort binds only
non-driver input facts. Both drivers still have manifest facts and are checked
before/after, but neither is recursively hashed by its own cohort.
The complete two-snapshot
sum, including both manifests, remains at most8MiB. No ambient loader or pyc is
used. Verified H bytes are compile+exec'd into a non-main ModuleType; H.main is
never invoked and H globals are never modified. H helper/configuration imports
retain their original byte checks and non-main execution.

The new cohort must bind the exact base/module/server/image/tool/JAR facts,
ordinary reader/Layout source freezes and primary-source packets, logging
properties hash, expected extra class-name set and selected runtime origins.
It must include exact source-backed socket-cache defaults: capacity16,
expiry3000ms; configurationChanged=false. It must retain5s DN keepalive,
all base roles and privacy settings. No experimental class hash is invented:
the real strict javac output is measured and its exact class set checked, then
all compiled bytes are compared before/after execution.

Primary source packets already available for review (not runtime acceptance):

- SLF4J1.7.36/reload4j1.2.22 route:
  `/private/tmp/prisena-ordinary-tcp-logging-source-20261028.json`,
  SHA `e1f0aa954bff08612432c7d0ecadd3b54f477295afdeab1bd2d84350639f7c1d`.
- JDK Thread identity:
  `/private/tmp/prisena-jdk17-thread-identity-source-20261028.json`,
  SHA `dda1166e87d18e674d10b43b50d093043603cf93743949d5966919bab7df820d`.
- Cache constants and block display:
  `/private/tmp/prisena-ordinary-tcp-supplement-source-20261028.json`,
  SHA `b3b62bba16215df5c0a1aecbe872c4bab2a441077d73e08083bb361422a41d2d`.
- New reader source freeze:
  `/private/tmp/prisena-hdfs-tcp-reuse-consumer-draft-20261028/source-freeze.json`,
  SHA `ed19ae93ca90a8789a536c6140d9b1407eb2081ebea842a49295a8450a55d2e7`.
- New Layout source freeze:
  `/private/tmp/prisena-hdfs-tcp-reuse-layout-draft-20261028.json`,
  SHA `0ea871b0305bf2d986b7611bd8be47d13d7b86f701041d48c5194770ea7459a5`.

## Normal process owner and proof sequence

The controller adapts H's bootstrap sequence because H.main intentionally owns
an indivisible full start/run/stop lifecycle. Calling it and then attempting to
reuse its stopped storage owner would be incorrect; changing its globals or
callbacks would invalidate the exact H proof. The candidate keeps that finite
sequence explicit while reusing its source admission, producer checks,
runtime facts, Children, strict class facts, Java arguments, seed public result,
class origins, javac export and sanitized diagnostics. It starts no service
until the new and original public Java sources pass one annotation-disabled,
warnings-denied strict compile. Before that gate it creates only private STATE,
CODE, empty-source and a fresh0700 STATE/compiler-home for javac's HOME. It does
not precreate configuration.prepare's empty-home directory. The separately
declared compiler-home is private non-secret fixture state, removed only after
all actual waits. After compile/class-set success, it loads the configuration
definitions and creates the original runtime empty-home, configuration, first
TLS random secret/private files and logging files. Runtime HOME remains exactly
/state/fixture/empty-home. All fixture RNG/credential/TLS secret creation follows the
strict compile; no preparation exception can publish invented configuration facts.
The new cohort explicitly declares compilerHome as
`{path:"/state/fixture/compiler-home",mode:"0o700",fresh:true,secret:false}`.
An early compile failure may omit nonsecretConfiguration/loggingConfiguration;
their optional receipt fields must not be synthesized.

Use H's exact configuration and normal KDC/format/NN/DN wrappers. DN alone gets
one additional `-Dlog4j.configuration=file:/state/fixture/reuse-log4j.properties`.
The properties are an exact source constant, checked against the new cohort,
written0600 to private tmpfs and compared after execution. Both original endpoint
sets and PID-owned IPv4 loopback restrictions remain exact. The original H
consumer then performs its genuine ordinary write/close/full readback and seven
same-GSS-connection READ/ACK proof. No source or oracle expectation is generated
from a trace row. Only after its public pass does the dedicated reader start.

The dedicated `Probe` owns a real raw, unbuffered stdin PIPE with service=false.
It registers its actual Popen owner before fallible post-start work; it does not
pretend to be a STOP service or change an inherited owner flag. Known command
attempts are recorded before each write; a failed/partial send is never retried.
Its record joins the combined child ledger, while its actual owner stays outside
H.live: H.retire_all would otherwise retry a retained stdin close after wait.
The probe has a separate real bounded termination/reap owner and exactly one
attempt to close stdin, so an uncertain FINISH EOF is never normalized by retry.
The first command is exactly `CONTINUE\n` (9B), the second exactly `FINISH\n`
(7B) followed by stdin close/EOF. The source-bound reader reports exactly
FIRST_READ_RETURNED and SECOND_READ_RETURNED after each normal public full
65536B positioned read/oracle match; each read preserves stream position0.

1. Await FIRST for at most30s; no socket/peer source is touched by that wait.
2. In at most1s collect exactly one accepted trace row and client/DN PID-owned
   stock TCP observations, then issue the one CONTINUE.
3. Await SECOND and collect exactly two accepted rows and a second socket pair.
   The whole first-marker-to-second-observation window is at most2s; each
   observation is at most1s/200 polls. These are strictly below unchanged3s
   cache expiry and5s server keepalive. There is no delay/timeout waiver or
   extra READ to obtain evidence.
4. Send FINISH+EOF, require the actual reader wait0 and its complete validated
   public result. Correlate the two actual observations and actual block name.
5. Check selected additional class origins. Consume real DN shutdown and NN
   stop/join return markers, wait both actual processes0, then use the existing
   planned KDC SIGTERM and actual wait0. Every child, source, tool, class,
   input, state-removal and host/container check remains independently required.

Failure cleanup first releases only known outstanding nominal probe commands.
A known first barrier can receive its still-unattempted CONTINUE, and the parent
may briefly observe SECOND to release its still-unattempted FINISH. Unknown sends
are never repeated. Actual reader wait precedes normal/error service retirement.
If a phase cannot be settled, H's existing bounded termination/reap path remains
a **failed** result. State stays until all actual waits return. No marker/map/
counter grants worker termination, resource refund or all-outcome drain.

## Bounded socket and trace observations

Each PID FD table has at most256 entries; numeric FD names and returned link
strings are bounded (4096 chars). Keep only socket inodes; refuse duplicate
socket aliases. Read each PID namespace's `/proc/<pid>/net/tcp` with one65537B
read and reject more than65536B, more than512 rows, long/non-ASCII rows or
noncanonical fixed fields. Read FD ownership before/after the table and require
the actual table of owned sockets and entry count to remain unchanged.

Select exactly one client-owned ESTABLISHED connection to127.0.0.1:19966 and
exactly one DN-owned reversed endpoint tuple. These ends have distinct inodes;
never compare a client inode to a DN inode as an identity test. Across phases
require each endpoint's own actual inode/PID/tuple/state unchanged. Source-
bound same-worker proof closes the lifetime ambiguity of two isolated numeric
snapshots: the Layout compares one WeakReference to the first actual plain
Thread object with Thread.currentThread() on row2. Equal numeric IDs alone do
not qualify identity. The frozen server creates one actual Thread/immutable Peer
per admitted worker and cannot reuse that object for another Peer.

The exact named DN logger is
`org.apache.hadoop.hdfs.server.datanode.DataNode.clienttrace`, DEBUG with a plain
synchronous FileAppender only; additivity=false, Append=false, BufferedIO=false,
ImmediateFlush=true, UTF-8, private precreated0600 file. There is no async/remote
appender, dynamic reconfiguration, Log4j2 token or provider/server replacement.
The Layout returns ignoresThrowable=false and never renders Throwable/MDC/NDC.
Its diagnostic state cannot acquire/close/join/retire any server owner.

Trace is at most16KiB/2048B per line, exactly1 then2 valid target rows and no
refusal. The parser requires the exact17-key schema and original true/false
semantics, stock endpoint, same dedicated client ID, exact data+CRC transfer
bytes66048 and offset0. It matches the full ExtendedBlock display
`<pool>:blk_<id>_<generationStamp>` to the reader's public `blk_<id>` name;
those two strings are not identical aliases. Actual serverId/full block/client
identifiers must agree between both rows. The final two rows are reread after
actual service waits and must equal phase2; no third event/refusal is ignored.

Both public full-buffer oracle matches plus the same actual worker/Peer and
second READ imply first ACK consumption before that second operation. Merely
logging sendBlock's finally does not imply byte success or any ACK. Last-client
ACK write/flush and independent server consumption both remain unqualified;
neither is required to establish two actual READs on the same proven worker/Peer.
No private status/peer getter is used.

## Runtime receipt and host contract

Outputs are exactly `fixture-result.json` (<=1MiB/0600) and the unchanged H javac
export `normal-javac.stdout` / `normal-javac.stderr` (<=1MiB each/0600). On a failed
early stage only the declared bounded subset may exist. No raw reader/service/
authentication/trace/configuration/keytab/token bytes leave private state. H's
existing sanitizedServiceDiagnostics and publicJavacDiagnostics schemas retain
their unchanged fields. Reader stdout is only parsed for its one fixed41-key
public result; stdout/stderr raw streams have length/SHA metadata only after wait.

The runtime schema is `prisena-ordinary-tcp-reuse-runtime-v1`. Required initial
fields are schema, passed, stage, children, baseNormalConsumerObserved,
tcpReuseEvidenceObserved, ordinaryTcpReuseQualified, allOwnedChildrenWaited,
credentialStateRemoved, forcedChildTerminationObserved and the always-false
qualification fields: actualNn20Qualified, fullAuthenticationQualified,
fullSourceNativeClosureQualified, fundingQualified, readerCredentialBoundaryQualified,
applicationAcceptance. Optional success/stage fields are:

baseInputBefore, extraInputBefore, runtimeBefore, nonsecretConfiguration,
loggingConfiguration, consumerClassesBefore, keytabMetadata,
actualKdcPidOwnedSockets, actualServicePidOwnedSockets, basePublicConsumer,
baseClassOrigins, firstObservation, secondObservation, phaseTiming, publicReader, correlation,
extraClassOrigins, allOwnedChildrenExitedZero, sanitizedServiceDiagnostics,
publicJavacDiagnostics, readerPrivateLogMetadata, runtimeAfter, baseInputAfter,
extraInputAfter, consumerClassesAfter, finalTraceMetadata.

Failure-only fields are failure={type,code}, probeRetirementFailureType, probeActualReapFailureType,
retirementFailureType, diagnosticFailureType, postcheckFailureType and
stateRemovalFailureType. Codes are fixed controller refusal labels; other
exceptions export class name plus `noncheck-exception`, never messages/causes.
Failure must leave passed/ordinaryTcpReuseQualified=false. If immutable H
diagnostic helpers partially fail, their bounded partial schema may survive but
cannot grant success. Host must independently validate bounded receipt shapes.

Each observation is exactly `{rows,trace,sockets}`. trace is SHA256/bytes/mode.
sockets has client/dn entries containing local,remote,state,inode,pid,fdCount,
tcpTable={bytes,sha256,rowCount}. Export no unrelated FDs or table rows. rows
uses the Layout's exact17-key DTO. publicReader uses its exact41-key DTO and
all its own qualification flags remain false.

phaseTiming has exactly firstObservationMillis, secondObservationMillis
(nonnegative integers below1000), firstToSecondObservationMillis (below2000),
cacheExpiryMillis=3000 and dnKeepaliveMillis=5000. These are actual monotonic
intervals rounded down only after the stricter unrounded deadline checks.

The correlation DTO has exactly these true fields:
sameActualWorkerWeakReferenceObserved, sameClientSocketInodeObserved,
sameDnSocketInodeObserved, sameReversedFourTupleObserved,
twoFullLogicalReadsOracleMatched, firstAckConsumedBeforeSecondReadInferred.
Its three false fields are lastClientStatusWriteQualified,
lastServerAckConsumptionQualified and privatePeerOrStatusGetterUsed.

Container ordinaryTcpReuseQualified can be true only for its finite complete
normal proof after all actual waits, no termination/timeout, normal service
markers, byte/source/tool/class stability and private-state removal. The host
must AND that result with its own exact fixed-image/resources/commands, all CLI
waits, normal Docker exit0/no OOM/dead/error, actual wait/remove/exact absence,
owned Docker-config removal and both source/snapshot/CLI identities before it
publishes a final qualification. The host result itself is at most1MiB and all
owned output at most4MiB. Unchanged bounds are3GiB/2CPU/512PIDs, state384MiB,
tmp128MiB,360s timeout plus10s kill-after, no network and read-only root.

Selected runtime origins must cover H's original set plus the reader/Layout,
SLF4J adapter and original reload4j Category, AppenderAttachableImpl,
AppenderSkeleton, WriterAppender, FileAppender, Layout, LoggingEvent,
LogManager and PropertyConfigurator. No JAR/module/server artifact changes;
classpath/module order and exact base runtime identities remain unchanged.

No full NN20/authentication/credential/source/native/funding/Host-Reader,
multi-DN/shared-pressure/restart/distribution or application gate is qualified.
This accepts no new algorithm, policy, credential handoff or production write.
No malformed/auth-failure/fault/death/sanitizer/stress/stopped test is designed
or executed. H remains its original finite historical result.
