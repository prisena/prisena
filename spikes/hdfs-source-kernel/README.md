# HDFS source wire and semantic kernels

**Implemented isolated wire preflight, borrowed closed-file shape and detached non-secret content; no application or checked-client adoption.**
This dependency-free, excluded Rust crate is the first finite implementation
slice for [source qualification](https://github.com/prisena/prisena/issues/788),
under the selected [HDFS source contract](../../docs/HDFS_REMOTE_READING.md)
and [ADR-0226](../../docs/decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md).
It is outside the application workspace and does not change the root dependency graph.

## Public interface and ownership

`NnLogicalLength::check(advertised_u32)` checks the untrusted NN logical payload
length **before** a caller allocates or reassembles that payload. Its private
constructor caps it at 8 MiB. The network four-byte length prefix is excluded;
the delimited RPC header, body delimiter and application body are included.
This is separate from the 1 MiB GSS-record cap; no GSS record or network
reassembly implementation exists here.

`preflight_get_located_file_info(length, logical_bytes, expected_call_id)`
checks one already-assembled logical payload of exactly that advertised size.
It expects a delimited `RpcResponseHeaderProto`, then one delimited
`GetLocatedFileInfoResponseProto`, with no trailing logical bytes. It returns
`WireCheckedResponse<'a>` borrowing the original immutable header/body/status
slices and fixed count statistics. Constructors and backing fields are private;
there is no owning wire copy or `Debug` representation of token-bearing data.
The lifetime cannot outlive the input. Errors contain a typed category,
static context, field number and byte offset, with no input bytes.

The `no_std` library has no allocator, unsafe code, runtime dependency, I/O,
logger, credential lookup, service dispatch or background task. Its fixed
schema traversal uses bounded stack state. Tests and the optional fixture
oracle use ordinary host allocations and I/O; those are not library behavior.
The caller still owns and pays for the input buffer. This slice neither proves
nor enforces Job funding or overall source/native ownership.

## Implemented wire/count checks

- RPC required call ID/status, exact expected call ID, singular-field
  duplication, numeric wire types and success-only status. Error metadata on
  declared success and router state are refused. Error-status handling and
  client-ID/Generation/authority coherence remain separate work.
- Known message graph: response, file status, permission, located blocks,
  located block, extended block, DN info/ID and token. All known singular
  fields reject duplicates. Required protobuf fields retain raw presence;
  additionally status `locations`/`fileId` and extended-block `numBytes` must
  be present rather than silently materialized from defaults.
- 262144 field occurrences, counting unknowns and duplicates before refusal;
  65536 repeated elements. Unknown occurrences conservatively consume an
  element too. Packed and unpacked repeated scalars count values, including
  mixed chunks. An empty packed chunk consumes field work but no value.
- 4096 located-block wire occurrences, 8 elements in each supported per-block
  array, and 32768 DN-location occurrences. The optional separate `lastBlock`
  consumes another block occurrence and all its copied locations/tokens;
  this conservative finite wire cap may refuse before the eventual semantic
  vector's independent maxima coexist.
- 8 MiB aggregate leaf string/bytes data without double charging nested
  message envelopes; unknown length-delimited payloads are opaque bounded
  leaves. Fixed-width unknown values are skipped without allocation. Groups
  and invalid wire types are refused. Known traversal has maximum depth 6;
  the 16-depth guard is present, but an artificial depth-17 known graph was
  **not** executed. Unknown bytes are never guessed to be nested messages.
- Generic known metadata fields are capped at 4096 bytes; DN host/IP at 255.
  Known token identifier/password/kind/service caps are 4096/1024/1024/1024;
  their aggregate is at most 4 MiB, including each separate wire occurrence.
  Known protobuf strings require UTF-8; schema `bytes` remain bytes.
- Explicit scalar checks prevent selected signed64 lengths/times/offsets
  (and file ID) from overflowing, enforce 16-bit replication/permission/ports,
  uint32 conversions, bool/enum ranges and representable int32 children counts.
  Block ID and GS remain opaque full uint64 bit patterns at this stage.
- Encryption/EC declarations and striped-block fields are refused. The separate semantic module below
  checks type/flags/construction, zero IDs/GS, replicas and complete coverage.
  Authorized bindings and source/Job correlation remain unimplemented.
  A syntactically checked file status is **not** a file witness.

This preflight token alone authorizes no existing `prost` materialization.
Exact owning capacities, the 16 MiB decoded ceiling, original/fresh/copy funding,
unique authorized DN-binding limits and a private owning observation constructor
remain unimplemented. The separate semantic module below now checks the selected
32-byte password shape and exposes private borrowed access views; it grants no
unpaid owning materialization or source authority.
Unknown fields are safe only as skipped input under the frozen schema cohort;
a changed downstream decoder/schema requires requalification.

## Fixture oracle and verification

The two checked-in `.hex` frames were worked from the exact official Hadoop
3.5 schema, independently encoded with `protoc 33.4` and compared byte-for-byte.
They contain public synthetic IDs and a publicly known 32-zero-byte dummy
password, never an authentic block token. They are not recorded server replies.
`empty-file` is a 45-byte logical response with a 37-byte status;
`one-block` is 182 bytes with a 172-byte status. The latter omits optional
`lastBlock`; it is a wire fixture, not an accepted complete file observation.
The header is call 7/SUCCESS. The absent-file literal is six bytes.

[schema-inventory.json](schema-inventory.json) binds all five original Hadoop
schema files to commit `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`, and the
reviewed `hdfs-native 0.14.6` archive/VCS identity. No upstream implementation
or schema is copied into this crate. The original source licenses/manifests
remain untouched; these identities grant no dependency adoption.

From the repository root:

```sh
CARGO_TARGET_DIR=/private/tmp/prisena-hdfs-source-kernel-target \
  spikes/hdfs-source-kernel/check.sh
python3 spikes/hdfs-source-kernel/verify_oracle.py \
  --schema-dir /absolute/path/to/exact-five-schema-files \
  --protoc /absolute/path/to/protoc
```

The oracle checks all source hashes before using the official header/status
encoders. Its tiny outer wrapper follows the verified exact response field-1
declaration. It never calls the Rust implementation. [TESTING.md](TESTING.md)
records real red/green steps and the finite verification;
[verification.json](verification.json) binds the tested sources, tools and oracle.

**Unrun/unimplemented:** actual NN/DN exchanges, Java/NN-generated replies,
GSS protection, request encoding, error-response projection, `getListing`,
bound owning source observation/revision checks, mutation fences, DN packet
and range reads, source/task/socket drain, allocation/payment admission,
Job/account-zero, Worker confinement, application integration and native
Parquet/Preview/SQL acceptance. Task 788 remains open.


## Borrowed semantic closed-file shape

`closed_shape_scratch(&checked)` reports the required count of caller-supplied
`BlockShapeSlot` and `u16` ordering slots, their actual compiled alignment and
the sum of their required element bytes using checked arithmetic. It uses the
conservative wire-occurrence count, including the separate lastBlock. It does
not quote allocator headers, arena padding or excess caller capacity. Supply
properly aligned typed slices, pay their actual complete allocations and retain
that payment separately. The observed macOS arm64/Rust1.98.1 slot layout is
360 bytes/alignment8 and order element2 bytes/alignment2: three slots require
1086 element bytes; 4096 slots require1482752. These are this compiled layout,
not a wire ABI or whole-process/native allocation measurement.

`observe_closed_file(checked, block_slots, duplicate_order)` consumes the
immutable preflight token and returns `Absent` or `ClosedFileShape` borrowing
both original wire and caller scratch. It checks scratch capacity before any
mutation. Scratch can change on a semantic failure, but no partially admitted
shape escapes. It allocates no owning copy, performs no I/O and supplies no
source authority. The shape and private access/token views have no Debug or
serialization implementation. Errors contain typed/static context, field,
status-relative offset (0 when no individual occurrence is identified), and
main-vector ordinal where known; no source/token bytes are formatted.

Selected strict requirements are a narrower exact Hadoop3.5 producer cohort,
chosen under the owner's standing recommended-configuration/implementation
delegation, not literal owner-selected Rust method names:

- Regular file, no symlink field; raw flags/replication/blocksize presence.
  Only ACL flag is allowed; encryption/EC/snapshot/unknown flag bits are refused
  independently of the optional declarations already refused by preflight.
  FileID is nonzero. Declared replication is1..32767 (positive Java short),
  independent of the <=8 returned locations; positive blocksize is signed64.
- Explicitly closed state. Status and located lengths match. Empty files
  have zero lengths, no vector blocks and no lastBlock; lastComplete=false
  is accepted. Nonempty files require true lastComplete, a nonempty full vector,
  contiguous positive lengths from0 to exact visible length with checked
  signed64 totals, and an actual separate lastBlock matching only the tail's
  pool/ID/GS/offset/length. Missing tail is refused for this live producer.
- Nonempty pool and nonzero blockID/GS; opaque high-bit uint64 patterns remain
  intact. Duplicate detection uses pool+ID regardless of GS/offset/length.
  The separate tail is never appended to the content vector. The existing
  4096 wire-block-occurrence cap therefore permits at most4095 main blocks
  plus the required tail, subject to all earlier limits. No cap was raised.
- Each main/tail copy has corrupt=false,1..8 locations, nonempty advertised
  IP/host/UUID, nonzero transfer port and no duplicate replica UUID. This
  validates metadata shape, never endpoint authenticity or authorization.
  Cached-array count matches locations; storage types/IDs are absent or match
  locations, with absence preserved. Empty explicit storageID and PROVIDED
  storage are unsupported in this ordinary-replica cohort. Packed/unpacked
  scalar chunks and all protobuf field orders retain their values.
- Block token kind is exactly HDFS_BLOCK_TOKEN, identifier nonempty and password
  exactly32 bytes; empty service is accepted. These are selected shape rules,
  not proof that an actual NN token is authentic, uses the selected server key
  configuration or grants this local Job/path. Tokens and replica/access data
  remain private to future Host/Reader callers.

`content()` yields only non-secret FileID, visible length, mtime and ordered
block tuples. `same_file_content` compares those fields, excluding owner, atime,
replication, replica order/storage/cache and token bytes. `access(ordinal)`
yields borrowed token and advertised-replica views; it does not resolve or
connect. Direct status path may be empty by design and supplies no requested
full-path authority. `Absent` is the successful RPC's missing fs; only a later
properly correlated source owner may classify it as confirmed source loss.
Different valid private access metadata in the redundant tail is accepted.

The shape constructor visits each selected known message once, bounded by the
already frozen8MiB logical/262144 field/65536 element wire envelope. It does not
recursively interpret unknown bytes. Packed-value work is bounded by the
existing eight-value per-block array cap. Duplicate checking uses iterative
in-place heapsort over the caller's order slice: O(B log B) comparisons, no
recursive sort or allocation; a conservative comparison ceiling is
4*B*(ceil(log2(B))+1) for B<=4095, each pool comparison bounded by4096 bytes.
Replica UUID duplicate work is at most28 comparisons per block occurrence,
each bounded by4096 bytes. Content equality is linear in the finite vectors;
indexed getters visit only the selected slot and bounded UTF-8 fields. Small
fixed per-block eight-element state and the separate tail are local; the large
index storage is caller-provided. This source bound is not elapsed-time,
cancellation, Job funding, actual heap/RSS/stack measurement or native-work
accounting. The future source owner must run synchronous parsing appropriately
and enforce its own deadlines/payment/stop obligations.

[semantic-source-inventory.json](semantic-source-inventory.json) pins the six
exact consulted Java files and literal expected shapes. Two new public synthetic
semantic text/hex fixtures include raw flags and a redundant tail with different
public dummy token bytes. Their worked golden bytes are independently checked
by pinned official protoc33.4; historical wire goldens remain unchanged.
For exact cached Java verification add both flat source directories to the oracle:

```sh
python3 spikes/hdfs-source-kernel/verify_oracle.py \
  --schema-dir /absolute/path/to/exact-five-schema-files \
  --protoc /absolute/path/to/protoc \
  --semantic-source-dir /absolute/path/to/first-java-cache \
  --semantic-source-dir /absolute/path/to/second-java-cache
```

The optional source flags verify all six identities; without them the output
explicitly reports that Java inputs were not verified in that invocation.
Encoding success is not an authentic Java/NN response or semantic completeness
proof. The17 new public unit tests and three additional compile-fail contracts
qualify only this finite borrowed module. The previous15 wire tests and original
lifetime doctest remain. See [TESTING.md](TESTING.md) and the new semantic slice
record in [verification.json](verification.json).

**Still unimplemented/unqualified:** owning decoded16MiB allocation/capacity
admission, original/fresh/copy payments and last-alias release; binding exact
Connection Revision/path/NN namespace/Binding/Job/Generation/epochs/readiness;
RPC client-ID/error/source correlation; exact advertised-to-connect/service
allowlist and64 authorized DN bindings; actual Reader/Host loading/private
transport/controller, service authentication/privacy, NN/DN exchange, packet/
range quarantine, initial/post/final fences, mutation behavior, actual drain,
account-zero and native Parquet/Preview/SQL. Raw-buffer and scratch lifetimes
are not budget owners. A semantic shape is not a bound witness, atomic snapshot,
content digest or assurance that intermediate mutation was detected. Source
qualification remains open; this parser work supplies no indirect evidence
for the interrupted separate SASL validation.

## Detached non-secret content in caller storage

`plan_content_copy(&shape)` creates a private single-use `ContentCopyPlan` over
one already admitted immutable `ClosedFileShape`. `requirements()` quotes the
main-vector block-slot count, exact summed UTF-8 pool bytes (copied once per
main block without interning), used element bytes, actual typed-slot alignment,
and compiled inline witness-wrapper bytes/alignment. `component_bytes` is the
checked sum of used elements plus the wrapper; a quote over16 MiB is refused.
The wrapper is inline layout, not a claim that a heap wrapper was allocated.
The existing8 MiB raw/aggregate-leaf limit and4096 block-occurrence limit remain.
The redundant separate tail is never copied as a content-vector element.

`plan.copy_into(block_slots, pool_bytes)` consumes the plan and exclusive mutable
caller slices. Both complete required capacities are checked before any write;
refusal leaves both destinations and the original shape unchanged. Oversized
and strict-subset destinations are supported; only exact used prefixes change.
Success returns `DetachedFileWitness` with immutable used destination prefixes.
Its lifetime depends only on those destinations: the original token-bearing
wire, semantic scratch and ordering scratch may then be overwritten and freed.
There are no mutable/raw accessors, source-storage aliases, Debug/serde, token
access or replica access. Opaque `ContentBlockSlot::EMPTY` provides initialized
caller storage; Copy/Clone and equality permit storage handling, never creation
of an admitted witness. Each getter's block view borrows its witness.

The copy contains the non-secret FileID, visible length, mtime and every ordered
main-vector tuple `(pool, block ID, GS, offset, length)`. The two comparison
methods compare exactly those values, including complete vector length and order,
against a fresh admitted shape or another detached witness. Owner/atime,
permissions/ACL/replication/blocksize, tokens and all replica/storage/cache data
are excluded. A comparison never updates the original witness or chooses a new
baseline. Full opaque high-bit block/GS values and exact UTF-8 pool bytes survive.

This is a detached content component, **not a bound original source witness**.
It allocates nothing, invokes no prost decoder and accepts no fabricated funding
or Job grant. The caller must pay all actual backing allocation capacities,
unused typed/byte storage, controls, padding and allocator overhead before
allocation, retaining original payment through last aliases. All simultaneous
raw/original/fresh/scratch/copy ownership still needs the actual controller's
complete observation16 MiB decoded ceiling, Job128 MiB and aggregate256 MiB
checks. The component quote alone enforces none of those joint accounts.
The measured macOS arm64/Rust1.98.1 content slot is40 bytes/alignment8; inline
wrapper56/alignment8. The worked two-block fixture requires4 pool bytes,
84 used element bytes and140 component bytes. The4095-block fixture with2-byte
pools requires172046 component bytes. These are finite compiled measurements,
not a wire ABI, allocator charge, native allocation or process/RSS bound.

The plan is private and borrows an immutable privately constructed shape.
Its exact initialized vector count, in-status pool spans and previously checked
UTF-8 make its internal `expect` an invariant assertion, not an error path for
malformed user input. Summed capacities and all fallible arithmetic/limit checks
precede destination mutation. No partially copied witness escapes. Work is
O(blocks + copied pool bytes), bounded by the existing shape/preflight limits.
The16 MiB/overflow refusal branches are present but are not independently forced
past their bounds through this narrower admitted cohort; no bound was relaxed
to manufacture such a test.

Ten new public unit tests and eight additional compile-fail contracts qualify
only this copy component. Source overwrite/free, shortage without mutation,
strict-subset/suffix preservation, complete comparisons, independent original
baseline, UTF-8/high bits and4095+tail are covered. Independent rustc replays
also confirm the eight new snippets fail for their intended ownership,
missing-access or Debug causes. No credentials, native library, authentication,
network, range/NN fence, source binding, Reader/Host role or application behavior
was exercised. [The source task](https://github.com/prisena/prisena/issues/788)
remains open; full token-bearing owning observation, actual funding, private
transport, mutation/drain/account-zero and native Parquet/Preview/SQL remain
unqualified. The interrupted separate SASL validation remains stopped.
