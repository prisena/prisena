# One GSS reader for finite mixed-peer overlap

Status: source-only, unbound and unexecuted. This folder contains a proposed
excluded fixture derivative. Nothing here has been imported into a target,
compiled, authenticated or run. No compiled hash, positive execution result or
application authority is asserted.

The new public main is `prisena.fixture.OverlapGssReader`. It accepts exactly five
arguments: local oracle path, owned closed HDFS path, explicit client principal,
explicit keytab path and the fixed role `gss-1` or `gss-2`. Neither role changes the
protocol, source selection or target mapping.

## Original source seam

`fragment-inventory.json` records complete H/E original source hashes, bytes and
modes and each selected original byte span, hash and output location. The complete
original H `Facts`, uncertain-owner retention helpers, framing/protection helpers,
`verifyOracle`, `locations` and private `GssClient` body are unchanged. This includes
its existing public JGSS/Hadoop calls, actual Subject inspection, initiator
credential/context creation, caller thread checks, confidentiality/integrity and
peer checks, valid handshake, finite protected framing, actual READ_BLOCK,
packet/CRC validation, status write, normal EOF finish and exact-once uncertain
creation/dispose cleanup. The source does not widen or reflect the old private
class, invoke H's main, or introduce new GSS/Subject/credential getters.

The new source has its own public class name and private constructor; its original
nested `GssClient` name and all current-owner references remain unchanged. A
separate `DriverFacts` holds new phase and hierarchy-owner facts so the complete
original `Facts` fragment remains unchanged. Its unused original writer and
multi-range fields are never exported or asserted by this main. Anticipated class
shape is main, Facts, DriverFacts, GssClient and the session's existing two anonymous
stream classes: six classes, not an observed compiler result.

The local oracle reader is the exact passed E oracle body, with the single
`retain(input)` call renamed to this class's existing H helper
`retainUncertain(input)`. The selected E oracle/closed-shape and filesystem-owner
patterns are read-only derivative precedents; their full-file read orchestrator
is not copied. The new driver adds public file-status/closed-file and exact block
size/name checks around unchanged H `locations`, which continues to witness six
real replicated NN blocks, their actual token shape and the advertised stock
endpoint. No token or credential bytes leave their owner.

There is no writer, readiness retry, reformat, reopen operation, old range-loop
orchestrator, extra diagnostic READ or new range scheme. The one application
request is the existing valid first-block range at offset 17 and length 1025.

## Control and actual read

Configuration is default-free through the unchanged fixture helper. It selects
only the two explicit XML sources, checks the explicit NN loopback URI19100,
stock19966 and mapped GSS19968, both privacy settings, checksum policy and the
actual explicit fixture service/principal realm. Short-circuit and domain traffic
remain disabled and the empty domain path is absent in `Configuration(false)`.
Java Subject-only Kerberos, Java provider, referrals and exact private krb5.conf
properties are checked. The explicit login is the existing
`loginUserFromKeytabAndReturnUGI` fixture model. `UGI.doAs` synchronously runs the
entire filesystem/session lifecycle on the main owner thread.

The filesystem owner is assigned from `new DistributedFileSystem()` before its
`initialize`, following passed E rather than a cached `FileSystem.newInstance`
alias. No public input is opened. After the oracle and explicit login, a closed
six-block/stock-endpoint NN witness completes. Only then does the child report a
plain fixed `READY` line. This is before constructing `GssClient` or opening a
DataNode peer.

The first private command grammar is fixed and finite:

- `GO\n`: three bytes, starts the one valid data operation.
- `FINISH\n` and EOF: seven bytes, normal early withdrawal before data.
- Immediate EOF: normal early withdrawal before data.

All other input is refused without exposing raw input. Every actual non-EOF
control byte is counted; the ten-byte normal command budget is fixed. After GO,
the new private session owner is stored before its `open` call. The original
session negotiates and completes exactly one valid real `readBlock` at `(17,1025)`.
The returned bytes must equal the independent local oracle slice; its existing
packet and CRC checks have already run, and exactly one READ/status write is
required. Only then does it report a plain fixed `READ_HELD` line.

At READ_HELD the owning process and session remain alive while the main thread
blocks for exactly `FINISH\n` plus EOF. FINISH calls the unchanged normal
`finish()` before the single unchanged `close()`. The leaf adds no two-second
claim or timing adjustment. The parent owns the common first-GO deadline,
four-client ordering and passive group census. A marker is not socket evidence.
The client status write does not assert server ACK consumption.

## Ownership and failure

The lifecycle saves each returned caller owner before its next resource-creating
call. Attempt flags precede login, filesystem initialization, session creation,
open, finish and close operations. Original `GssClient` handles its partially
created credential/context/socket, including unknown creation/dispose, on the
actual owner thread. Its close is called once; any thrown close retains the
session and prevents hierarchical FS/logout cleanup from retrying uncertain
resource effects. A constructor uncertainty is explicit even when no owner was
returned; it likewise prevents an enclosing FS/logout close claim.

An uncertain FS initialization, session creation or retained child prevents
filesystem close. An uncertain filesystem close prevents logout. Known clean
owners close once, then explicit login logs out once. Unknown owners remain
strongly retained until actual process retirement, which is separately required
from the parent and is not inferred by these leaf facts. The original bounded
four-slot retention array covers the local oracle input, private GSS session,
filesystem and login owners.

The owning failure is kept privately, preserving its original class and stage;
subsequent cleanup failures are attached privately. Only the class name restricted
to `[A-Za-z0-9_.$]{1,256}`, or fixed `unreported`, enters the output. No message,
stack, keytab, principal, service name, credential, token, context, record, peer
object or raw authentication/service log is exported.

A clean early withdrawal has `passed=false`, `cleanlyWithdrawn=true`,
`earlyWithdrawn=true`, no GO/session/open/read/held/GSS-finish/GSS-close, an actual
EOF, clean filesystem close and logout, no owning failure or uncertainty and exit0.
It is a normal cleanup outcome and never supplies successful data or census
qualification. All other nonpassing/uncertain outcomes exit1. A parent can never
accept a leaf merely because it exited0.

## Exact structured contract

[SCHEMA.json](SCHEMA.json) declares all62 exact field names/types, finite stages,
normal success and early-withdrawal predicates, fixed bounds and false scope
flags. There is exactly one `PRISENA_OVERLAP_GSS ` prefixed structured record. Its
ASCII line including prefix is checked at4096 bytes before output, stdout is
flushed and an output error disqualifies exit0. The source contains only fixed
JSON structure and bounded prevalidated strings, booleans and integer counts.
`firstBlockName` is a bounded public NN alias, not a block token. The record is
private fixture evidence and is not a WebView/product DTO.

Successful data facts require one oracle-matched1025-byte range at offset17,
one actual READ/status write, actual negotiated and normal EOF/close facts, both
phase markers, exact ten command bytes, and clean FS/logout retirement. Packet,
checksum, protection record and token-size facts come from the unchanged original
session counters. A partial operation can retain its actual counters but cannot
pass. A complete result never qualifies the parent's four established peers,
transport generally, actual NN20, full authentication/source/native closure,
funding, product Reader credentials or application acceptance; all those flags
are fixed false.

H105 and the passed TCP67 sources and ledgers are untouched. The source-only
freeze inventories only the four deliverable files; `author.py` in this temporary
folder is an authoring utility and is not a proposed fixture input. New cohort,
strict compilation, runtime class/source-origin admission and independent review
remain root-owned work before any valid normal target execution.
