# HDFS source wire kernel

**Implemented isolated preflight; no application or checked-client adoption.**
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
- Encryption/EC declarations and striped-block fields are refused. Semantic
  source checks still have to reject incompatible type/flags/construction,
  zero IDs/GS, missing replicas, bad coverage, unsupported bindings and other
  combinations. A syntactically checked file status is **not** a file witness.

This token authorizes no existing `prost` materialization. Exact projected
capacities, the 16 MiB owned decoded ceiling, original/fresh/copy funding,
unique DN-binding limits, exact 32-byte selected passwords, token/private-data
handling and a private owning observation constructor remain unimplemented.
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
closed-source observation/coverage/revision checks, mutation fences, DN packet
and range reads, source/task/socket drain, allocation/payment admission,
Job/account-zero, Worker confinement, application integration and native
Parquet/Preview/SQL acceptance. Task 788 remains open.
