# Public first-block reread consumer draft

This is an uncompiled, unexecuted throwaway candidate. It writes no repository
file and changes none of H's source, configuration, inputs or verification
records. Its Java result always reports `ordinaryTcpReuseQualified=false`,
`actualNn20Qualified=false` and `applicationAcceptance=false`.

The candidate observes two complete public positioned-read calls on one public
`FSDataInputStream`. Actual reuse of a TCP connection requires the parent's
independent passive transport observations and genuine ordinary DataNode READ
row correlation. Equal bytes, an unchanged stream position, or a fresh
BlockReader source path alone cannot supply that qualification.

## Four explicit arguments and fixed fixture authority

The arguments are the read-only local oracle path, the already-created fresh
owned HDFS path, the explicit fixture principal and the fixture keytab path.
The HDFS path retains H's bounded
`/prisena-tests/coexistence-<1..64 ASCII letters/digits/hyphens>/proof.parquet`
shape. This class never creates, overwrites, deletes, appends to or changes a
file. The parent must create/close the one owned file first and supply the
bound private-fixture arguments. It must not reuse an unrelated existing file.

The local oracle is one absolute regular non-symlink file of346300B. It is read
with a346301B maximum and checked against SHA256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
The parent retains H's read-only input snapshot and source/mode/hash gates;
local path checking in this class is not a complete hostile filesystem race
admission mechanism.

Within the explicit fixture UGI, the class uses public `getFileStatus`,
`isFileClosed` and `getLocatedBlocks(path,0,346300)`. It requires a closed
replication1 file, NN length346300, block size65536, six contiguous non-striped,
non-corrupt blocks (five65536B and final18620B), each advertised by the single
stock DataNode at127.0.0.1:19966. The first block must be65536B. A bounded public
`blk_<long>` name is saved solely to correlate the parent's genuine READ rows.
No block token identifier/password or credential content is read or exported.
The NN objects are post-response shape witnesses in an owned finite fixture,
not preallocation bounds for an untrusted production metadata provider. Only
the first HDFS block is read by this class; the metadata shape does not reread
or prove the remaining five blocks' content.

## Configuration, identity and original classes

The class shares package `prisena.fixture` and calls the immutable H helper
`NormalServiceControl.configuration(new String[0])`. That package-private seam
loads only `/state/hdfs-conf/core-site.xml` and `hdfs-site.xml` using
`Configuration(false)`. The helper source must be an explicit frozen compiler
input in the new cohort; it is referenced here rather than copied or edited.

The consumer checks the existing literal `hdfs://127.0.0.1:19100` authority,
Kerberos, RPC/data privacy, CRC32C/512B checksums, stock transfer19966 and H's
explicit disabled short-circuit/domain-socket paths. It requires H's Java
Subject-only/non-native/no-referrals properties and exact private
`java.security.krb5.conf=/state/fixture/krb5.conf` property. It changes no
endpoint, timeout, algorithm, identity or resource cap; its sole private
Configuration diagnostic selector is described below.
The explicit keytab/principal pair goes only to public
`loginUserFromKeytabAndReturnUGI`; the returned non-proxy keytab UGI must match
the supplied principal, and owns a private process-only TGT as in H. No default
cache/environment/keytab lookup API or Subject/ticket/secret getter is used.

Filesystem construction deliberately differs from H's original
`FileSystem.newInstance`: this class calls the original public
`new DistributedFileSystem()` and saves that actual owner **before** public
`initialize(uri,conf)` while inside `ugi.doAs`. The pinned FileSystem source's
`newInstance/getUnique/getInternal` path adds instances to its automatic-close
cache by default, whose shutdown hook can call `fs.close()` again. Avoiding that
alias matters when a prior close or initialization is uncertain. The direct
public constructor/initialize path does not register this owner in that cache.
No fake provider, subclass, reflection, private hook, wrapper socket or custom
BlockReader is introduced. The parent must bind actual stock Hadoop/JDK class
origins and no-overlay client classpath in a separately reviewed cohort. This
draft does not prove complete DFSClient/ClientContext/internal source closure,
background activity quiescence or resource funding.

## Two full positioned reads and private barriers

After the closed-file witness, exactly one public stream is opened. Its public
initial position must be0. The first call is `readFully(0L,new byte[65536])`;
all65536 returned bytes must equal the local oracle's first block, and public
`getPos()` must still be0. Only then is the exact marker
`FIRST_READ_RETURNED\n` emitted and flushed. The class blocks for the exact
nine stdin bytes `CONTINUE\n`, without requiring EOF yet.

The second independent65536B array is passed to the same public stream's
`readFully(0L,...)`. Full equality and unchanged public position are checked
again before emitting/flushing `SECOND_READ_RETURNED\n`. The class then
requires exactly `FINISH\n` and EOF. Normal stream/FS/UGI retirement begins
only after this final parent instruction and EOF.

The pinned FSDataInputStream public overload delegates to the underlying
positioned-read interface. The pinned ordinary DFSInputStream non-hedged path
fetches the block range, obtains a BlockReader for that call and closes it in
`finally`. Thus a second full positioned call is a suitable candidate for
exercising a fresh BlockReader over a cached peer. The Java class does not
observe or count those internal readers, prove which path actually ran, or
report any socket reuse. The original graph, fresh JVM and inherited ordinary
(non-striped, non-short-circuit, non-hedged) path still need the parent's
source/cohort checks. Standard Hadoop internal retry behavior is neither
reimplemented nor claimed absent.

The barriers are private parent-to-child control, not user messaging. Reading
stdin is blocking. This class implements byte-count bounds, **not** a timer or
interrupt guarantee. A proposed parent design is at most2s per passive capture
and CONTINUE/FINISH dispatch, within H's5000ms ordinary DataNode keepalive;
that is a proposal for the new controller and is not an observed timing result
or a Java-enforced deadline. Parent lifecycle deadlines/actual process waits
remain mandatory, and a timeout/kill cannot become a normal reuse pass. No
malformed-control, failed-authentication, resource-pressure or fault variant
is proposed or executed.

The sole new private Configuration field is the public
`mapreduce.task.attempt.id=prisena_tcp_reuse_v1`, set before keytab login and
filesystem initialization. Exact source confirmation supplied to this draft
identifies `DfsClientConf:232` reading that key with default `NONMAPREDUCE`, and
`DFSClient:341–343` forming `DFSClient_<taskId>_<randomInt>_<threadId>`. The
expected prefix `DFSClient_prisena_tcp_reuse_v1_` selects genuine ordinary READ
diagnostic rows narrowly; this class never obtains the private client-name
field. H's seed XML/configuration remains unchanged. This is a diagnostic
selector, not a credential, provider, endpoint or crypto-policy setting.

The parent's public synchronous Log4j layout/actual-thread identity and passive
socket correlation remain **pending design/review**. This class adds no logging
setter, observer hook or invented actual identifier. The exact original `DfsClientConf` and public logging API inventory is now
frozen by `/private/tmp/prisena-ordinary-tcp-logging-source-20261028.json`, SHA256
`e1f0aa954bff08612432c7d0ecadd3b54f477295afdeab1bd2d84350639f7c1d`.
The later compiler/runtime cohort must bind that inventory and independently
review the new layout/parser candidate. A single public block name can be joined to bounded genuine rows after
the final report. The parent must prove that the two real READs belong to the
same actual ordinary connection; their prefix or barrier presence alone is
insufficient. Java reports65536 logical payload bytes per returned read. The
selected stock BlockSender trace counts66048 data-plus-CRC bytes for that full
block; those fields must remain distinct and neither is a TCP-byte counter.

## Ownership, close uncertainty and result publication

The explicit close order is input, filesystem, UGI logout. Each call is attempted
at most once. If an input close throws, its actual object is statically retained;
FS close and UGI logout are skipped and those owners retained. If public input
creation throws after being attempted, FS/UGI owners are likewise retained
because no input handle returned. Uncertain FS initialization/close retains
its actual owner and UGI and skips hierarchical cleanup. Uncertain logout
retains its UGI. No fallback cleanup, close-all, shutdown hook registration,
logout retry or credential reacquisition is added. The local oracle InputStream
also closes once; a throwing close retains that actual object.

The first actual failure is kept in `owningFailure`; later cleanup failures are
attached without replacing it. Nothing prints its message, arguments, path,
stack, suppressed details, tokens, keytab or key material. Static retained
owners are a finite four-slot holder for the local oracle or public
input/FS/UGI lifetimes until the parent's actual process wait. A lost factory
handle is marked uncertain; the holder cannot recover an object that never
returned. Passing Java flags do not prove actual process exit or OS retirement.
Parent exit/wait/container absence and producer resource ownership are separate
evidence. The normal return avoids `System.exit(0)` so actual child completion
remains visible to that controller; failures exit1 after a sanitized report.

The final own stdout line has prefix `PRISENA_ORDINARY_TCP_REUSE ` and fixed
schema `prisena-ordinary-first-block-reread-v1`. It reports booleans for the two
public returns/oracle matches, barrier commands, close-attempt/return/uncertainty,
public positions, public block name, finite logical-read byte counts, controlled
phase labels and one bounded actual exception class. No class-produced line
exceeds4096 characters. Dynamic strings are bounded ASCII (validated block
name/exception class and fixed phase labels), so no raw source/config/path is
interpolated into manual JSON. `passed=true` describes those public read and
close facts only; `ordinaryTcpReuseQualified` is alwaysfalse. A PrintStream
publication failure gives exit1, and the parent must require the complete valid
line plus actual normal exit0. Third-party Hadoop/JDK stdout/stderr is outside
this class-owned line bound and must remain bounded/private under the new
parent cohort rather than exported as raw diagnostics.

## Before any execution

This source has not been imported, compiled, authenticated or run. Java17
`--release17 -proc:none -implicit:none -Xlint:all -Werror`, explicit helper/API
inputs, exact class sets/origins and a fresh complete source/artifact cohort
still require independent review and an actual source-only compilation.
Compiler and runtime controllers are not supplied or executed by this draft.
Actual parent-side passive socket/thread/READ correlation is unfinished. No
ordinary TCP reuse, HDFS application adoption or completed authentication/source
closure follows from this authored candidate.
