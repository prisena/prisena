# Ordinary TCP reuse: source-backed positive design

This is design/source preparation only. No Java, compiler, logger, authentication,
service or fixture is run; the worktree and executed H inputs are unchanged.
H's public-stream reuse does not prove ordinary TCP reuse. No application,
NN20, native credential/source/funding or distribution acceptance follows.

## Exact logging route

The frozen Hadoop classpath contains SLF4J1.7.36 with slf4j-reload4j1.7.36 and
reload4j1.2.22 (the duplicate common/HDFS reload JARs have the same hash).
There is no Log4j2 api/core, so `%tid`/`%threadId` is not an available Log4j2
feature in this cohort. See runtime-cohort-reference.json for exact JAR SHA-256.
Official annotated tags resolve to reload4j commit
fb382fdf9ef0aa36478fec04e75a1e583e1e3c78 and SLF4J commit
e9ee55cca93c2bf26f14482a9bdf961c750d2a56. This is version-source provenance,
not a source-to-vendor-binary reproduction or signature verification.

[PatternParser](reload4j/src/main/java/org/apache/log4j/helpers/PatternParser.java)
308–313/362–367 maps `%t` to LoggingEvent.getThreadName.
[LoggingEvent](reload4j/src/main/java/org/apache/log4j/spi/LoggingEvent.java)
389–392 lazily reads Thread.currentThread().getName; it has no numeric thread-ID
field. DataXceiver184–194 renames its current thread, so the name is not a stable
worker discriminator.

The selected plain FileAppender is synchronous:
[Reload4jLoggerAdapter:188–189](slf4j/slf4j-reload4j/src/main/java/org/slf4j/impl/Reload4jLoggerAdapter.java)
→ [Category:805–810/383–384/199–210](reload4j/src/main/java/org/apache/log4j/Category.java)
→ [AppenderAttachableImpl:52–60](reload4j/src/main/java/org/apache/log4j/helpers/AppenderAttachableImpl.java)
→ [AppenderSkeleton:209–232](reload4j/src/main/java/org/apache/log4j/AppenderSkeleton.java)
→ [WriterAppender:142–156/302–303](reload4j/src/main/java/org/apache/log4j/WriterAppender.java)
→ public Layout.format(event), all direct calls on the caller. FileAppender
extends WriterAppender at45; no queue/executor is inserted by this route.
This relies on a fixed configuration with only that appender for the named
logger, additivity=false, no AsyncAppender/remote appender/reconfiguration.

WriterAppender305–312 independently renders Throwable text when
Layout.ignoresThrowable() is true. The proposed fixture Layout MUST return false
and omit all Throwable/MDC/NDC/context/renderer access. Its only accepted message
is the existing nonnull String from BlockSender's exact clienttrace call; public
LoggingEvent.getMessage returns that object directly at300–304, so non-String
objects are rejected without invoking arbitrary rendering.

## Client selection and thread identity

The dedicated reader alone sets its private Configuration's public key
`mapreduce.task.attempt.id=prisena_tcp_reuse_v1`.
[DfsClientConf:232/618–619](hadoop/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/client/impl/DfsClientConf.java)
reads that key; [DFSClient:341–343](hadoop/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DFSClient.java)
constructs `DFSClient_<taskId>_<signedRandomInt>_<threadId>`.
The target prefix is exactly `DFSClient_prisena_tcp_reuse_v1_`; require the bounded
signed-int/positive-long suffix. H seed remains NONMAPREDUCE and its GSS sender
remains prisena-normal-public, so their normal trace rows are ignored.

The source-bound new Thread per admitted peer is in PrisenaTransferService160–162;
the pending worker is private, started once and cannot be recycled. StockWorker
runs one DataXceiver over its admitted immutable Peer. However JDK17 getId is NOT
final: its private tid field is final, while the public API permits ID reuse after
thread termination. Equal numeric IDs plus two isolated socket snapshots are not
alone a continuous-lifetime proof. See the independently frozen JDK source facts
at /private/tmp/prisena-jdk17-thread-identity-source-20261028/PRIMARY_FACTS.md and
packet SHA dda1166e87d18e674d10b43b50d093043603cf93743949d5966919bab7df820d.

One fixture-owned public Layout may retain ONE WeakReference<Thread> on its first
target event and compare get()==Thread.currentThread() on the second. This observes
the actual object, neither extends the worker/Subject lifetime nor grants close,
start, join, credential or admission authority. A cleared/mismatching reference
refuses qualification. Require the actual class to be plain Thread, matching the
source construction; numeric getId is diagnostic only. Same actual Thread object
cannot terminate/restart between those two callbacks and cannot switch to another
admitted Peer on the frozen path. No thread name, private getter, synthetic
resource identity/counter, server patch or provider replacement is used.

## Positive read/observation sequence

After H-style seed creates/closes the oracle file, launch one separately owned
original-Hadoop public reader. It obtains the real closed block metadata and
performs exactly TWO positioned readFully(0,65536) calls on its own input stream,
checking each full first-block buffer against the independent local oracle.
DFSInputStream1210–1298 creates/closes a BlockReader for each positioned fetch;
BlockReaderRemote307–315 caches only status-sent peers, otherwise closes them.
A seek on a retained stream alone is not evidence of a second READ.

Use two bounded private phase markers/barriers. After each read-complete marker,
parent snapshots the actual client/DN PID-owned sockets before allowing the next
phase. Require exactly one corresponding stock connection per role and matching
reversed 4-tuples; compare each endpoint's own inode across phases (client inode
is not equal to DN inode). Keep the total barrier/observation interval strictly
below the existing cache expiry and5s DN keepalive; proposed per-phase1s and total
2s, with no timeout extension. Source-specific cache configuration must be frozen
and checked; inability to observe the held peer is refusal, not a cache bypass.

Read DataXceiver169–173/645–647 and BlockSender839–843 together: trace uses the
same Peer endpoint strings and emits in sendBlock finally BEFORE readBlock's ACK
handling673–686. Trace alone therefore does not establish successful bytes/ACK.
Two target READ rows on the same actual Thread+Peer, together with both public
full-read/oracle completions, demonstrate first status consumption before the
second READ. The last ACK is a separate client-status-write/cache observation:
public reader.close must return and the cached client socket must remain held;
no private status getter is introduced and no direct server final-status observer
is claimed. If server consumption of the last status is demanded independently,
leave it unqualified rather than inventing another event or adding an extra READ.

The BlockSender trace byte counter includes data+checksums, not all wire framing.
For the frozen first block it is65536 +128*4 =66048, distinct from65536 logical
bytes. Source BlockSender totalRead formula is the basis for that expectation;
SASL/packet headers and underlying wire-source bytes are not covered by it.

## Minimal new configuration and bounded output

New DN-only logging property points to a private, source-bound properties file
via log4j.configuration=file:<absolute private path>. LogManager60/89/103–119
selects it; PropertyConfigurator103–109/681–688/745–775 defines named logger,
additivity, FileAppender and Layout. No dynamic watcher/reconfiguration or async
appender is selected. Retain existing normal diagnostics separately.

The trace appender is an exact FileAppender, Append=false, BufferedIO=false,
ImmediateFlush=true, Encoding=UTF-8, writing a precreated0600 file in the same
owned private STATE. Only the exact DataNode.clienttrace DEBUG logger reaches
this fixture Layout. Check source/JAR/class origin for every relevant logging
class plus the new Layout; original server/module/Hadoop JARs remain unchanged.

Layout accepts only a printable-ASCII String≤2048 with no CR/LF, exact known
clienttrace separators, HDFS_READ, empty read volume, stock loopback source19966,
loopback destination, bounded numeric fields and identifiers, and the dedicated
client prefix. It emits canonical bounded JSON metadata only, never the original
message. Exactly2 target rows are allowed; any invalid target or third target
emits one fixed refusal and thereafter remains refused. Known H seed rows are
ignored; unexpected matching-scope data cannot be treated as a grant.

Keep private trace≤16KiB, each line≤2048, and export only two validated typed rows,
file bytecount/SHA, actual phase/socket facts, read/oracle/cleanup flags and a
narrow inferred-ACK scope. Parse/export after actual client/service waits; source,
config, classes and complete artifacts must be checked before/after. Keep all
original process, log, memory/state, stop/wait/cleanup and no-fallback/privacy
predicates; update only a newly reviewed finite cohort, never H's records.

Weak-reference identity, row counters and this Layout are diagnostic-only.
ordinaryTcpReuseQualified stays false until the complete new source/artifact/
configuration/normal-run proof passes. It never qualifies NN20, native Reader,
full credential/source/producer/funding, multi-DN, restart or application support.
