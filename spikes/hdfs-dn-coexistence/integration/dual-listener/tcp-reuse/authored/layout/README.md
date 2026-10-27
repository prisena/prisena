# One fixture-only synchronous trace Layout candidate

Authored Java source only, not compiled, imported, loaded or executed. No H or
other worktree file was changed. This diagnostic class grants no credential,
resource, transfer or lifecycle authority, and never sets TCP reuse qualified.

The primary synchronous reload4j/SLF4J/client-label source packet is
/private/tmp/prisena-ordinary-tcp-logging-source-20261028.json, SHA
 e1f0aa954bff08612432c7d0ecadd3b54f477295afdeab1bd2d84350639f7c1d.
The separate JDK17 Thread facts packet is
/private/tmp/prisena-jdk17-thread-identity-source-20261028.json, SHA
 dda1166e87d18e674d10b43b50d093043603cf93743949d5966919bab7df820d.
Cache defaults/block display supplement is
/private/tmp/prisena-ordinary-tcp-supplement-source-20261028.json, SHA
 b3b62bba16215df5c0a1aecbe872c4bab2a441077d73e08083bb361422a41d2d.

Class: prisena.fixture.TcpReadTraceLayout, extending public reload4j Layout.
It accepts only a plain LoggingEvent for the exact
org.apache.hadoop.hdfs.server.datanode.DataNode.clienttrace logger at DEBUG.
Wrong logger/level is ignored. Its message must be a String of at most2048
printable ASCII characters; no CR/LF/control, renderer/MDC/NDC/Throwable access.
ignoresThrowable returns false so WriterAppender cannot separately append raw
Throwable text. Known H seed NONMAPREDUCE and prisena-normal-public rows are
ignored. Unknown matching-scope input or invalid target yields one fixed refusal
and all subsequent output is silent; no raw input or exception text is emitted.

Dedicated client Configuration alone sets
mapreduce.task.attempt.id=prisena_tcp_reuse_v1. The resulting exact prefix is
DFSClient_prisena_tcp_reuse_v1_. Accepted suffix is Java signed int plus positive
long creator-thread ID; both numbers are range checked. Original H seed stays
unchanged. Actual client ID is diagnostic correlation, not credential authority.

Accepted canonical JSON fields (no other fields):
schema, valid, targetOrdinal, threadId, plainThread, sameFirstThread,
serverHost, serverPort, clientHost, clientPort, blockSenderTransferBytes, offset,
clientId, serverId, blockIdentifier, durationNs, tcpReuseQualified.
Schema is prisena-ordinary-tcp-read-trace-v1. valid/plainThread=true;
tcpReuseQualified=false always; targetOrdinal1 then2 only. Thread ID is a
positive long and diagnostic only. The only retained identity is ONE
WeakReference<Thread> to the first actual caller. sameFirstThread compares its
public get() result with the current actual Thread object; parent requires true
for row2. The actual caller must be plain java.lang.Thread, matching the frozen
new-Thread-per-peer source; no Thread action or strong retained alias exists.
A cleared/mismatching weak reference cannot supply identity qualification.

Server is exactly127.0.0.1:19966; client is exactly127.0.0.1:1..65535.
blockSenderTransferBytes is0..131072, offset0..65536, durationNs0..Long.MAX_VALUE.
serverId uses1..64 ASCII letters/digits/underscore/hyphen; blockIdentifier uses
1..256 letters/digits/underscore/dot/colon/hyphen. These fixed alphabets contain
no JSON metacharacters. The exact DN_CLIENTTRACE_FORMAT separators and empty
read-volume field are required. Parent separately requires offset0, two equal
actual block IDs mapped to Reader public blockName, exact client ID, independent
65536-byte oracle matches and source-specific transferBytes66048 (=data+CRC),
not65536 logical bytes or all wire framing.

A refusal is exactly one JSON line with keys schema,valid,reason,
tcpReuseQualified; values are the same schema,false,target-trace-refused,false.
A third target row refuses; row counting is only bounded diagnostic collection,
not an admission/resource counter. Each output line is at most2048 ASCII bytes.
Keep the private trace file at most16KiB and require exactly two valid target
rows/no refusal in the final parser after actual waits.

Required separate frozen runtime setup: one actual synchronous FileAppender,
additivity=false, BufferedIO=false, ImmediateFlush=true, Append=false,
Encoding=UTF-8, private precreated0600 file; no async/remote appender or dynamic
reconfiguration. Require actual loaded class origins for the Layout, SLF4J
adapter and original reload4j classes, plus full JAR hashes before/after. This
candidate itself does not configure appenders or open files. It is not valid
with an asynchronous route merely because its method is synchronized.

Two public full-block positioned reads and real phase/socket/oracle proof are
still mandatory. First status consumption can follow only from the second
actual READ on the same proven worker/Peer. Last client status-write/cache held-
socket evidence is separate; the trace finally row is not server final-ACK proof.
No private getter, fake provider/grant, server patch, extra READ, timeout waiver,
auth/privacy change, fault/negative/stress path or stopped validation is added.
