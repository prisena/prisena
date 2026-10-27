# OverlapStockReader source-only draft

Status: proposed, unbound and unexecuted. No Java compiler, JVM, Docker, credential
operation or target entry point was run while authoring this draft. This is an
excluded fixture source proposal for the finite four-peer overlap stage; it adds
no application source, credential, read, transport or funding authority. The
existing normal105 and passed TCP67 sources are unchanged.

`OverlapStockReader.java` has the public main class
`prisena.fixture.OverlapStockReader` and one private `Facts` class. Its five
arguments, in order, are the independent local oracle path, owned closed HDFS
path, explicit principal, explicit absolute keytab path and role `stock-1` or
`stock-2`. It preserves the E public reader's exact oracle, explicit configuration,
NameNode location witness and exact-once filesystem/input/logout ownership model.
The complete original is identified in `source-freeze.json`; the managed-worktree
original and the passed E assembly original have identical17310-byte content and
SHA-256 `5cdb8c39d1f28f92bd4160134832fc3eb2fc53e492fb3830813234c377f10778`.
The draft does not inspect, copy or modify a stopped/adverse fixture.

## Oracle, configuration and authentication

The local oracle is an absolute, nonsymlink ordinary file with exact size346300.
The reader obtains at most346301 bytes through its owning input, closes it once,
and validates exact size and SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
This public oracle is never an HDFS staging substitute and is not a credential.
The finite first-block comparison uses its first65536 bytes.

Before login, the draft retains E's exact Java policy checks:
`javax.security.auth.useSubjectCredsOnly=true`, `sun.security.jgss.native=false`,
`sun.security.krb5.disableReferrals=true`, and explicit
`java.security.krb5.conf=/state/fixture/krb5.conf`. The unchanged
`NormalServiceControl.configuration` constructs `Configuration(false)` from the
two owned XML resources. Raw explicit values must be nonempty, trimmed,
control-free, non-substituted and at most4096 characters. Required settings remain
Kerberos, RPC/privacy, data-transfer/privacy, CRC32C/512 and stock DN19966. Both
short-circuit and domain-socket traffic must be explicitly false. The raw domain
path must remain null, matching the absent value in `Configuration(false)`;
`raw()` is deliberately not called for that setting.

The sole NameNode URI is `hdfs://127.0.0.1:19100`, with no user info, query,
fragment or nonempty path beyond `/`. The public mapreduce diagnostic label is
`prisena_overlap_stock_1` or `prisena_overlap_stock_2`; it is only a role label,
not a source grant or peer witness. Login uses only
`loginUserFromKeytabAndReturnUGI(principal,keytab)`. The returned actual UGI must
be from that keytab principal with no real user. Its explicit `doAs` callback
checks `Thread.currentThread()` against the captured actual main-thread object
before accessing the filesystem. `mainThreadSubjectActionObserved` means only
that check ran inside this explicit UGI callback. It does not export or inspect
private Subjects, credentials or GSS objects and does not establish all-library
credential confinement. No separate JGSS API or helper thread is introduced.

## Before READY

The draft saves `new DistributedFileSystem()` into its owner slot before calling
`initialize(nn,conf)`. It never calls the cached `FileSystem.newInstance` factory
and never obtains a second cache/shutdown owner alias.

It then performs E's unchanged public closed-file witness. The file must be an
ordinary closed replication1 file of346300 bytes, block size65536, with six
nonstriped, noncorrupt, contiguous blocks: five65536-byte blocks and one18620-byte
last block. There must be exactly one location per block at127.0.0.1 stock19966.
The actual public first block name must equal `blk_` plus its signed public block
ID and be at most24 characters. The helper reports the bounded block-name alias,
not a location/token record. No block token, credential, raw path or protected
record enters the result.

Only after oracle validation, successful explicit login and this genuine
NameNode witness does the helper emit exactly `READY\n` through the unchanged
bounded `NormalServiceControl.report`. It has not constructed or opened an
`FSDataInputStream`. There is no DataNode session constructor or extra DataNode
read in this helper before GO. READY is a preparation witness, not a held-peer
claim.

## Exact private command grammar

At READY the initial parser reads one byte, then one of the following exact
finite alternatives. It uses no line reader or arbitrary command buffer:

| Input from parent | Remaining child action |
| --- | --- |
| `GO\n` | Set `goReceived`, open one input and perform the single data operation |
| Immediate EOF | Set `earlyWithdrawn` and `controlEofReceived`; close filesystem/logout, with no input or data read |
| `FINISH\n` followed by EOF | Set `finishReceived`, `controlEofReceived` and `earlyWithdrawn`; close filesystem/logout, with no input or data read |

The parser reads only the fixed tail `O\n` or `INISH\n`. A FINISH path then reads
exactly one EOF. Unexpected bytes or missing required bytes produce the first
owning failure and never broaden the protocol. This draft contains no adverse
input variant or target test. The leaf has no control-reader timeout guarantee;
stdin is an owned private parent pipe. The parent owns the common group deadline
and complete process retirement.

After GO, the only planned close command is exact `FINISH\n` followed by EOF. GO3
bytes plus FINISH7 bytes is10 normal stdin bytes. No additional command or read is
issued to improve the parent observation or obtain diagnostics. An early EOF
after GO is not a successful completion.

## One public positioned read and held phase

After complete GO admission only, `fs.open(file,8192)` produces the one actual
input owner. Its initial public position must be0. The helper allocates one
65536-byte actual read buffer and calls `input.readFully(0L,actual)` exactly once.
It records `readReturned` only when that call returns and then compares every
byte against the independent first-block oracle. It records `oracleMatched`
only after equality. The subsequent public `getPos()` must still be0.

After these actual facts, `READ_HELD\n` is emitted, and the helper waits for
FINISH+EOF while retaining its actual open input/filesystem owners. No extra
DataNode READ is made during observation or FINISH. This is the selected full
positioned first-block operation. A completed stock peer can be held by the
stock client's cache, whose expiry remains finite; an open input alone cannot
prove a live peer. The parent must observe each real live stock endpoint and the
reverse DataNode endpoint together with the two GSS peers. The parent deadline
starts at its first GO attempt, not at a later buffered marker: all held markers,
two complete group censuses and all FINISH writes must finish within2 seconds.
This draft neither implements nor qualifies that parent timing or kernel census.

## Owning close and uncertainty

The filesystem function retains E's exact creation guards and cleanup body.
It catches an actual failure only to save its fixed stage and class name, then
attempts normal cleanup through the retained owners. An actual input owner is
closed once. Before calling close, `inputCloseAttempted` is set; only a returned
close sets `inputCloseReturned`. A thrown/unknown close retains the actual input
object and marks `inputCloseUncertain`. The enclosing filesystem is then retained
and skipped rather than retrying closure through a hierarchy owner.

If filesystem initialization or input creation has an unknown result, the
corresponding creation flag is set and the actual enclosing owner, if available,
is retained. Clean filesystem close is attempted once only if creation and prior
owning closure are known. A thrown filesystem close retains that object and
prevents enclosing logout. The explicit UGI logout is attempted once only after
filesystem close returned and no uncertain owner exists. A thrown logout retains
the actual UGI. The fixed four-slot retention set also covers a local oracle
input with unknown close. No retained object is recast as a new grant, source,
DTO or transferable credential. No full Hadoop client-context/cache closure is
claimed.

Clean pre-GO withdrawal uses this same genuine public filesystem close and
explicit logout path. It may exit0 only if preparation, actual filesystem close,
logout and reporting all return without any owning failure or uncertain owner.
It still reports `passed=false`, `earlyWithdrawn=true`, all read/held/input facts
false, logical bytes0 and both positions-1. It can never satisfy the primary
success predicate. Every other failed, uncertain or unreported execution exits1.
This clean withdrawal is a planned private cleanup capability; no withdrawal
execution was performed during draft authoring.

## Exact bounded result

`SCHEMA.json` defines all46 required fields, their exact types, every finite stage,
constant-false qualifications, primary success constraints and clean withdrawal
exit predicate. No additional field is permitted. Output is one attempted ASCII
line with prefix `PRISENA_OVERLAP_STOCK `, fixed schema
`prisena-overlap-stock-v1` and final newline. The helper explicitly caps the whole
line including prefix/newline at4096 ASCII bytes. Result field names and fixed
stages are literal; role is one of two admitted labels; firstBlockName is the
bounded public alias; exception class is filtered to at most256 characters with
`[A-Za-z0-9_.$]`. No message, stack, service/authentication log or secret is emitted.
`logicalReadBytes` is65536 only after that public read returns, otherwise0. It is
neither wire bytes nor memory funding. Position values preserve actual signed
long facts, with-1 as the initial unobserved sentinel; primary success requires0.

Primary `passed=true` requires every genuine preparation, GO, data, oracle,
READ_HELD, FINISH/EOF, input/filesystem/logout and zero-position fact, no failure,
no uncertainty and no early withdrawal. The successful terminal stage is
`public-read-and-close-complete`. Clean withdrawal's distinct terminal stage is
`early-withdrawal-and-close-complete` and its passed flag is always false.
Failure records retain the first failure class and stage even when subsequent
normal owning cleanup changes the current stage.

All eight qualifications remain literal false: four-established mixed peers,
ordinary TCP reuse, actual NN20, full authentication, full source/native closure,
funding, application Reader credential boundary and application acceptance. Only
the separately frozen parent can decide the finite four-peer observation after
actual socket correlation, four real successful reader results and complete
normal retirement. A source freeze, exact class-name expectation or schema is not
a compiled hash, successful execution, native application result or policy change.

## Source-only handoff

The source inventory records the unchanged E fragments and every intentional
edit: class/name/Facts, public role, callback thread identity, barrier command
grammar, one-read driver, READY-before-open sequencing, fixed result and distinct
clean-withdrawal predicate. Raw settings/oracle/closed-shape and hierarchy cleanup
bodies remain exact. No original input, source or ledger was edited. The next
owner must independently review the complete Java/schema/protocol, freeze it into
the new overlap cohort and compile strictly before any new fixture credential
generation. Anonymous classes are not introduced: proposed disk class names are
only the main class and `$Facts`; there are no compiled hashes or class-set
qualification in this draft.
