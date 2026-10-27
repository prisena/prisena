# Finite four-peer overlap — source-only proposal

Status: proposed, unbound and unexecuted. This is the next small owned local fixture
slice of task826: exactly two ordinary stock readers and two GSS readers whose
valid read connections overlap on the same actual NameNode, DataNode and storage.
No application HDFS enablement or new credential/security policy is proposed.
[Source map](prisena-hdfs-overlap-source-map-20261028.json) records actual frozen
source identities and candidate extraction spans; no target was imported or run.

## Concrete shape and public seam

Use a new `integration/dual-listener/overlap/` sibling. Existing `normal/` H105 and
the passed `tcp-reuse/` 67 inputs stay byte-for-byte unchanged. The original H seed
runs once, actually exits, and leaves its closed six-block 346300-byte oracle file.
Only then do four fresh child processes read that same owned HDFS path.

The immutable H consumer has one public entry point: its entire seed/write/read
`main`. Its actual valid GSS reader is a private nested `GssClient`; there is no
public read-only helper to invoke. Re-running the H main is not the four-reader
operation. Reflective/private access or widening the old class is unnecessary.
The smallest controlled seam is a new excluded `OverlapGssReader` public main
which contains the exact inventoried private GSS session body and its framing,
checksum/protection helpers, plus a new bounded read-only phase driver. Preserve
all original H bytes and record the selected derivative spans and every context
edit. Do not copy the H writer/readiness/reopen/range-loop orchestration.

That session continues to call actual public JGSS, Hadoop Sender/protobuf/checksum
APIs under the explicit UGI/JAAS Subject. It has one actual owner thread, initiator
credential, context and socket. Existing mechanism, privacy/integrity, peer, frame,
packet, CRC and aggregate checks remain exact. Token/credential bytes stay inside
their owning child; no token/context/Subject/peer object enters a DTO or new grant.
This is the existing isolated fixture credential model, not a product Reader model.

A new `OverlapStockReader` derives the passed E reader's public filesystem owner,
closed-file witness, oracle and exact-once close/retention pattern. Construct and
save `DistributedFileSystem` before `initialize`; avoid the cached `newInstance`
owner alias. Defer `fs.open` until GO, so READY does not depend on proving open's
lazy DataNode behavior. Keep short-circuit/domain traffic disabled and the exact
absent raw domain path expected by `Configuration(false)`.

## Fixed common barrier and data operation

Parent registers all four owner records, then creates and retains all four Popen
results before waiting for any READY record. Roles are fixed: stock-1, stock-2,
gss-1, gss-2. All use the same explicit fixture principal/keytab policy in separate
processes. Each performs finite oracle validation, explicit login and a public NN
closed six-block/stock-endpoint witness. Before `READY`, no stock input or GSS
session is constructed and no child opens a DataNode peer.

The normal private protocol per child is:

| Phase | Child fact | Parent action |
| --- | --- | --- |
| PREPARED | Fixed `READY` marker after successful oracle/login/NN witness | Wait until all four actual children are READY and still alive |
| START | Consume exactly `GO\n` | Record first GO attempt time; issue GO once to each child |
| HOLD | Complete exactly one valid oracle-matched data read; report fixed `READ_HELD` | Observe all four held children and the two bounded group censuses |
| CLOSE | Consume exactly `FINISH\n` and EOF | Issue FINISH once to each child before the common deadline, then close each stdin once |
| RETIRE | Normal public finish/close/logout and fixed bounded structured result | Actually wait each reader, then stop the unchanged services normally |

Each stock reader makes one full positioned `readFully(0,65536)` on one public
input and verifies independent bytes plus unchanged position. As observed in the
passed TCP cohort, a completed full-block peer can be held in the stock cache;
parent must observe the real live peer here rather than infer it from the stream.
Each GSS reader makes the existing H valid first-block range `(17,1025)`, verifies
oracle/CRC and returns after its single real READ/status write. It holds its live
session at `READ_HELD`; FINISH then performs the existing normal EOF/close path.
This primary variant issues no further READ for the observation or FINISH phase.

The conservative group deadline starts at the first GO write attempt, not when a
later buffered marker happens to be observed. All four held markers, both complete
group censuses and all FINISH writes must finish within 2 seconds. Each census has
at most 1 second. These are smaller than stock cache expiry3000ms and DN keepalive
5000ms; existing GSS socket/handshake limits remain unchanged. JVM startup/login/NN
work is before common GO. Actual four-client handshake/read/observation timing is
unverified until a separately frozen positive execution passes. Slow normal work
remains a failed case; this proposal does not widen timers to make it pass.

The alternative of a partial sequential stock read followed by a normal completion
on FINISH is not selected. It needs an additional public-reader source/ownership
argument and a different data protocol; the full positioned variant is simpler
and already has a source-bound finite precedent.

## Passive group census

Compose the passed E bounded `fd_sockets(pid)` and `proc_tcp(pid)` primitives in a
new four-owner observer. Preserve 1024 FD entries, 4096 link characters and 64KiB
TCP-table bounds. Inventory the exact E source; a controlled extraction of these
pure read helpers avoids invoking any old entry point, input gate or lifecycle.
No normal/TCP source globals are modified and no private server getter is used.

For each complete census: collect all four client FD maps and the actual DN FD
map; read one bounded shared namespace TCP table through the known DN PID; repeat
all five FD maps and require unchanged identities/counts while the four child
processes remain alive and held. Select exactly one ESTABLISHED DN peer per client
PID using its actual FD inode. Two must target stock19966 and two GSS19968; all four
client tuples must be distinct. Resolve all four reverse ESTABLISHED endpoints to
actual DN-owned FD inodes in that same table. Require the expected loopback
addresses and the same unchanged DN PID used for the seed/service.

Take a second complete census in the same deadline. Its last single DN TCP-table
read must contain all four distinct client endpoints and all four PID/FD-owned
reverse DN endpoints together; a union of per-reader polls is insufficient. All
four actual child processes must remain held and alive, with no FINISH attempted
before this final census returns. Each client/DN endpoint inode and tuple must
remain stable between captures; each client inode is distinct from its reverse DN
endpoint inode. Retain bounded metadata and selected socket facts only. The entire DN can own unrelated NN/service sockets; do not manufacture a
claim that every DN socket is one of these four. The FD/proc captures are bounded
observations during a source-controlled held interval, not an atomic kernel census.

The precise qualification is **four ESTABLISHED mixed peers after valid reads**
during that finite observation window. It does not show all payload reads execute in the same CPU interval, or
qualify combined live memory, cumulative funding, source authority or general load.
No layout/thread/counter instrumentation is needed for this presence milestone;
the earlier same-thread TCP reuse result remains a separate result. The existing
controlled DN one-thread-per-immutable-peer source can support a finite worker
interpretation, but no private lease/resource counter is inspected or qualified.

## Ownership, reporting and retirement

A four-entry `OwnedReaders` group extends the E separate-probe pattern. Its owners
are separate from H.live so H cleanup cannot retry uncertain stdin closes. Append
their actual records to the combined child list; successful execution expects the
16 unchanged H bootstrap/seed children plus four readers =20 actual exit-zero waits.
Track each command attempt before write, returned byte count, close attempt before
call, marker order and actual wait independently. Unknown partial writes or close
results are never retried through another owner layer.

The first bounded command parser can accept FINISH+EOF at known READY as an early
normal cleanup close with no data read; it never counts as data success. After GO
returned, FINISH is the one planned close command, including when awaiting a held
marker during cleanup. Do not issue GO or an extra READ just to obtain diagnostics.
Retain unknown owners and actually reap processes; any forced retirement, timeout,
unknown close or missing witness disqualifies the run.

The stock leaf closes its public input, filesystem and explicit login once, using
E's hierarchy skip/retention rules on uncertainty. The GSS leaf stores its session
before open, calls finish and close once on the owning thread, and keeps the H
session's creation/dispose uncertainty rules. Unknown GSS close prevents enclosing
filesystem/logout cleanup from pretending a complete close. Main-thread UGI.doAs
continues to supply the same actual Subject and JAAS invariants as H.

Use separate exact fixed schemas for stock and GSS leaf facts, each <=4096 bytes:
role/mode, finite stage and exception-class names, local oracle/closed block witness,
GO/read/held/FINISH/EOF observations, actual read count/bytes/oracle result and owning
close/creation uncertainty. GSS additionally reports the existing normal negotiated,
block-read/status-write and EOF/close facts. No raw message, stack, auth/service log,
block token, credential, context or protected record is exported. Leaf transport,
full-auth/source/funding/Reader/app qualification flags stay false. Parent decides
only its exact `fourEstablishedMixedPeersAfterValidReadsObserved` flag after the two socket censuses,
four real leaf results and complete owned retirement all pass.

Wait all four readers before DN/NN shutdown and planned KDC SIGTERM. Consume real
DN shutdown and NN stop/join markers, require all20 exit0 with no forced/timeout
cleanup, remove private state after waits, and independently require Docker normal
exit/wait/remove/explicit absence and source/snapshot/runtime stability. Failure
records retain only the existing bounded structured diagnostics; failed-first
execution/source snapshots remain separately preserved.

## New cohort and implementation checkpoints

Use only `/input` = exact H105+old manifest and `/overlap-input` = the new extra
snapshot, capped at128 own extra files including both drivers and cohort. Own
non-driver source inventory excludes its drivers/cohort; bind new
cohort -> inner -> host acyclically. The old passed TCP67 snapshot is immutable;
select needed exact E source files as borrowed originals inside the NEW extra
snapshot rather than editing it or changing H's exact input set. H's compiler and
module/server producer facts, image and resources remain fixed:3GiB/2CPU/512PID,
384MiB state +128MiB tmp,360s outer/10s kill-after,8MiB combined source inputs.

| Proposed new path | Purpose/origin |
| --- | --- |
| `fixture.py`, `run_fixture.py`, `cohort.json` | New group lifecycle/strict DTO; unchanged H helpers admitted by exact bytes; never call H.main |
| `client-src/prisena/fixture/OverlapStockReader.java` | E public owner/closed-shape/oracle pattern; one read and common barrier driver |
| `client-src/prisena/fixture/OverlapGssReader.java` | New public main with inventoried exact private H GSS session/helpers; one bounded range and normal finish |
| `observer.py` | Exact E FD/proc primitives plus four-owner census composition; no server/resource access |
| `borrowed/tcp-reuse/fixture.py`, `OrdinaryTcpReuse.java`, `cohort.json` | Complete original E source facts for the chosen primitive/stock derivative seam |
| `source-map.json`, `source-inventory.json` | H/E source SHA/mode/span identity, complete new inputs and intentional derivative edits |

Before any new target execution: author the small derivative/control sources;
freeze exact copied spans and all edits; explicitly admit the new Java class-name
set and actual runtime origins; independently review ownership/protocol/source
contracts. Strict javac must run before credential generation. Anticipated disk
class shape is H's eight classes plus stock main/Facts and GSS main/Facts/private
session/two existing anonymous stream classes, but no compiled class hashes or
final class-set authority exist until the actual sources are frozen and compiled.

Open implementation details are engineering checks, not new user questions:
freeze the exact bounded first-command grammar and failure DTO enums; verify group
marker polling interleaves all four owners; use conservative GO-time deadlines;
check the actual compiled anonymous-class names; confirm the source-derived GSS
copy has unchanged owner/Subject/cryptographic/close bodies; validate every chosen
runtime JAR/module origin; and measure the real four-child positive timing. No
closed-peer fallback or success label can replace a missing actual census.

Actual NN20, full authentication, complete source/native closure, combined
funding/memory, application Reader credential boundary, native macOS application
acceptance and distribution remain unqualified. This slice does not alter the
application's current S3-only remote path or choose a shipping Java distribution.
