# Fixed overlap leaf validators — source-only draft

Status: unbound source only. `contracts.py` was authored as text; neither it nor
`overlap_codec`, a target fixture, Java, Docker or a credential operation was
imported or executed. No worktree or earlier normal/TCP input was edited. This
module is an excluded fixture protocol validator, not a Rust/WebView wire type,
JSON Schema interpreter, process owner or application source authority.

## Public API and module admission

`validate_leaf(value, role, require_success=False)` returns the same dict after
complete fixed validation. It does not normalize, coerce, drop, add or project a
field. `role` must be the actual parent's owned label `stock-1`, `stock-2`,
`gss-1` or `gss-2`; the record must echo it exactly. A leaf source may report an
empty role before valid arguments; such a record cannot satisfy a known parent's
role echo and is refused. This is not permission to rewrite a missing echo.

`parse_leaf(path, role, require_success=False)` returns
`(validated_dict, private_file_fact)`. The fact contains only `sha256`, `bytes` and
`mode` from the admitted codec. The caller must own this exact child's private
output path and must actually wait that child before calling parse. A pathname,
READY/result marker or fabricated exit DTO cannot establish this precondition.
The function has no process handle and cannot supply a wait, exit, force/timeout
or complete retirement witness. Those remain mandatory parent/host checks.

Both APIs require an actual bool `require_success`. With it true, the actual
validated leaf `passed` must be true. Parent final mixed-peer qualification must
use that primary requirement for every reader; a clean pre-GO withdrawal may
have real exit0 but always `passed=false` and cannot qualify peer presence.

The only own helper import is the fixed admitted module `overlap_codec`, with
`Refusal`, `check`, `read_file`, `decoded`, `fields`, `integer`, `boolean`,
`identifier` and `bounded_tree`. The only standard-library dependency is `re`.
The future controllers must hash-admit the codec/contracts exact source bytes,
reject an already present fixed module name, register their owned `ModuleType`
in `sys.modules` before group imports and execute admitted source definitions.
They must not use ambient loaders, unchecked bytecode or mutate earlier helpers.
This draft has no module entry point, subprocess, filesystem action at import,
credential lookup, clock, socket or resource grant.

## Waited private file and fixed record extraction

`parse_leaf` calls the admitted `read_file` with maximum16MiB and exact mode0600.
That helper requires a nonsymlink regular file through nonsymlink parents,
checks source identity before/after reading and returns bounded metadata. The
caller supplies its owned actual path; no file path is exported by this module.

The parser scans LF boundaries using integer offsets without `splitlines`,
without collecting arbitrary log lines and without copying ignored lines. It
recognizes only line-start `PRISENA_OVERLAP_STOCK ` and `PRISENA_OVERLAP_GSS `.
Exactly one recognized record across both families must exist, and it must use
the family's prefix for the expected owned role. Another recognized record or a
wrong-family record is refused. A selected line must be LF-terminated, at most
4096 bytes excluding that terminal LF, and entirely printable ASCII. Only that
bounded line is decoded with the admitted duplicate-key-rejecting JSON helper.
No raw log, ignored line, message, stack or protected byte is returned or copied
into an error. Parser/shape errors use fixed refusal codes.

The distinct `found` flag counts a recognized record before decoding; a JSON null
record cannot reset the count and allow a second record. Null/array/primitive,
duplicate, nonfinite, unknown-field, missing-field or wrong-type records cannot
pass fixed object admission. This draft includes no malformed/adverse target
variant or target execution. These are source-level protocol constraints.

## Exact source authority

`schema-map.json` inventories the frozen stock Java/schema and GSS Java/schema,
all ordered field names and types, stages, integer bounds and qualifications.
The stock source has46 fields, GSS62. The stock contract has no local stdin byte
counter; none is fabricated. The group separately tracks10 normal stdin bytes.
The GSS source exports `commandBytesConsumed`, whose normal value must be10 and
whose bounded failure count is0 through11: its attempted eleventh byte increments
the count before its fixed bound refuses the operation.

Admission uses `fields` with the complete explicit tuple and no optional fields.
Every named boolean, including qualification flags, must have exact bool type;
Python ints cannot impersonate bools, and bools cannot impersonate integers.
Every source string has exact string type. Stage/failureStage must be from the
source's finite set; a failure class is empty or at most256 ASCII characters from
`[A-Za-z0-9_.$]`. Failure stage and class are both empty or both nonempty. A record
with an owning failure cannot be primary success. `bounded_tree` also enforces
bounded flat metadata and signed64-bit integer values.

The public block alias must be empty before its witness, or canonical `blk_`
plus a signed64-bit decimal long. The verifier rejects leading zeros, negative
zero and values outside the actual Java long range. It preserves the same
nonsecret public alias and never accepts a raw path, token, location or context
as a substitute.

Stock positions retain full signed64-bit source facts and the-1 unobserved
sentinel; failures are not silently forced to0. Logical bytes are exactly65536
iff the one public positioned read returned, otherwise0. Source-implied ordering
links login/oracle, main-thread explicit UGI callback, closed six-block witness,
READY, GO, one actual input/read, oracle equality, unchanged positions, READ_HELD,
FINISH/EOF and owning close. A finite `readFully` return is not a wire-byte,
allocation or source-funding count.

GSS scalar bounds retain every original exported counter: six closed blocks,
command bytes0..11, read offset-1 or17, logical bytes0 or1025, range/block/status
counts0..1, packets0..512, checksum chunks0..128, wraps/unwraps0..4096 and received
token maximum0..512. The result's conditional read offset/length must exactly
match `readReturned`. Oracle/range count, block/status count, session owner,
open/negotiation, held marker, FINISH/EOF, clean EOF and close facts retain their
source relationships. No session owner means no session operation or data
counter. Source-implied false/zero relationships do not grant or infer a private
resource lease, service ticket, payload overlap or last server ACK consumption.

## Success, withdrawal and owning closure

The validators reproduce each concrete Java success predicate with explicit
field expressions. `passed` must equal that predicate, not just imply it. The
successful fixed terminal stage must appear exactly for that success. The
source predicates require all genuine preparation, GO, oracle-matched valid
read, READ_HELD, FINISH/EOF, normal owning close and logout facts, no failure,
no retained unknown owner and no early withdrawal. GSS additionally requires its
actual range/block/status1 counts and positive bounded packet/CRC/wrap/unwrap/
received-token facts.

The close helper is limited to these concrete owning triples: input, GSS session,
filesystem and explicit logout. A returned or uncertain close requires a real
attempt; an attempted close must settle as exactly one of returned/uncertain.
An uncertain close requires the actual source's retained-owner flag. Source
hierarchy rules forbid an enclosing close retry after uncertain child creation
or close, and logout requires returned filesystem closure. A skipped enclosing
owner must remain retained. The module never calls close, retries a close,
creates an owner or interprets a retained value as a transferable grant.

The stock source has no `cleanlyWithdrawn` field; its distinct clean terminal
stage is checked against its actual derived clean withdrawal predicate. The GSS
source's explicit `cleanlyWithdrawn` flag must equal its own exact predicate.
An early withdrawal must have been READY, must have observed EOF before GO and
must have no input/GSS session/data/held operation. GSS consumed bytes are0 for
immediate EOF or7 for FINISH+EOF, with `finishReceived` matching the latter.
Clean withdrawal requires actual filesystem close/logout and no owning failure
or uncertainty; it always has `passed=false`. Failed cleanup can retain the
`earlyWithdrawn` fact without inventing clean retirement or the clean terminal
stage. The module does not assert process exit0 for either source; the actual
parent wait determines exit status.

Every qualification remains actual bool false, including the final mixed-peer
flag, stock TCP reuse/GSS transport, actual NN20, full authentication, full source
and native closure, funding, application Reader credential boundary and app
acceptance. GSS last-server-ACK consumption also stays false. The parent must
independently establish the two complete mixed-peer socket censuses, shared
2-second deadline from first GO attempt through all FINISH writes, actual four
reader waits and service/container retirement before deciding its one finite
presence qualification. This module never infers those facts from leaf data.

## Source-only handoff

No validator, codec or synthetic/adverse input was executed. The files are text
for independent review and later hash binding. `source-freeze.json` records exact
input/output SHA-256, byte/mode facts and the intended source relationships. A
source schema, scalar bound or static correspondence check is not a successful
compiled/runtime case, authentication acceptance or application enablement.
