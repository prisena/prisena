# Avro Object Container File support and minimal Module Interface

- **Status:** Research, non-normative; no capability is implemented or accepted by this note
- **Researched:** 2026-08-23
- **Scope:** Standalone local/S3 Avro Object Container Files (OCF), Paimon
  Avro physical children and whole-table Query, and the smallest honest
  `prisena-avro` Interface
- **Source policy:** Primary sources only: Apache Avro 1.12.0, the exact
  `apache-avro` 0.21.0 source in `Cargo.lock`, Apache Arrow/Avro 58.4.0,
  Apache DataFusion 54.1.0, the pinned Paimon revision
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`, this repository, and accepted
  Prisena decisions #175/#176

> **Decision follow-up:** Wayfinder resolutions #181, #184, and #188 supersede
> this note's generic `use_avro` research option with staged Open plus named
> projection/Preview/Introspect/Query/Paimon operations. They also require the
> checked Arrow Avro fork and writer-Schema Physical File Rows beneath
> Paimon-owned table mapping. This file remains source research, not the
> implementation contract.

## Verdict

Avro OCF is a viable next file-format Module, but neither of the current row
reader paths is safe or source-correct enough to expose unchanged.

- OCF has a faithful native hierarchy: Header, writer Schema, and ordered Data
  Blocks. It must not be represented as Parquet Row Groups/Pages or ORC
  Stripes/Streams.
- Local Open can walk the file sequentially. Guarded S3 Open can use exact
  ranges, but OCF has no footer block index: the implementation must walk every
  block's count/size framing from the front and jump over each stored payload.
  This is feasible, but the 100,000-Block contained-remote gate already fixed by
  #176 decides whether the request count and elapsed time are acceptable.
- DataFusion 54.1.0's Avro source obtains the object with `ObjectStore::get`,
  materializes the entire remote stream, and declares byte-range
  repartitioning unsupported. It is useful semantic evidence, not an accepted
  guarded S3 provider.
- Paimon's pinned Avro data reader explicitly reads `0..file_size`, collects
  every `apache_avro::Value`, and only then chunks Arrow batches. It can query
  Avro-backed tables semantically, but it does not meet Prisena's bounded
  source/working-memory contract.
- `apache-avro` 0.21.0 and Arrow Avro 58.4.0 both need hardening before hostile
  files reach production. The latter is the better Arrow-batch basis, but its
  OCF Header/Block decoders and codec paths still lack the caller-owned limits
  and sync validation Prisena requires.

The recommended design is one deep `prisena-avro` Module with **two behavioral
entry points**: `capture_avro` and one sealed, typed `use_avro` dispatcher. This
is deliberately a format-native Interface, not a runtime file-format registry.

## 1. Authoritative OCF structure

The Avro 1.12 specification defines an OCF as a Header followed by Data Blocks.
The Header is exact `Obj\x01`, an Avro-encoded `map<bytes>` containing required
`avro.schema` and optional `avro.codec`, and a random 16-byte sync marker. A
Data Block is a long object count, a long stored-payload size, that payload,
and the same 16-byte marker. The size/count/marker combination allows a reader
to skip a block without deserializing its rows and detect corruption
([OCF specification](https://avro.apache.org/docs/1.12.0/specification/#object-container-files)).

The metadata map itself is block-framed. Positive counts contain that many
entries; a negative count is followed by a byte size and then `abs(count)`
entries; zero terminates the map
([map binary encoding](https://avro.apache.org/docs/1.12.0/specification/#maps)).
Consequently, a retained Header cannot be reconstructed honestly from a
decoded `HashMap`: Prisena must preserve the signed block form, declared byte
size, encoded entry order, exact key/value extents, and terminator. Duplicate
keys are rejected rather than accepting implementation-dependent overwrite
behavior.

The first structure arena is:

```text
Avro file
├── Header
│   ├── magic: Obj\x01
│   ├── metadata map blocks and entries
│   │   ├── avro.schema (required exactly once)
│   │   ├── avro.codec (optional at most once)
│   │   └── bounded user metadata
│   └── 16-byte sync marker
├── Writer Schema
│   └── named and nested fields
└── Data Blocks (physical order)
    ├── declared object count
    ├── stored byte length and exact extent
    ├── matching sync marker
    └── retained stored-prefix evidence
```

There is no file-level statistics/footer index in the OCF contract. DataFusion
therefore reports unknown file statistics for Avro
([`AvroFormat::infer_stats`](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-avro/src/file_format.rs#L132-L140)).

### Schema semantics

Binary Avro values contain no field names or per-value types and require the
writer schema. A reader schema may promote compatible primitives, match record
fields by name, ignore writer-only fields, and supply reader defaults; missing
required reader fields and incompatible unions are errors
([Avro schema resolution](https://avro.apache.org/docs/1.12.0/specification/#schema-resolution)).

For a standalone first version:

- retain and display the exact validated writer schema;
- derive the Query Arrow schema from it;
- do not add a user-selectable reader-schema feature; and
- preserve schema/name/logical-type metadata as evidence even if the engine
  projection strips some metadata for Arrow compatibility.

For a Paimon child, the pinned table schema is the reader schema. The bridge
must perform explicit Avro resolution and checked conversions. The current
Paimon reader's name lookup turns an absent field into null and uses narrowing
`as` conversions for several integers
([pinned `AvroFormatReader`](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/avro.rs#L120-L310));
that behavior is not sufficient proof of Avro/Paimon schema-evolution parity.

### Codec contract

The specification requires `null` and raw `deflate`; `snappy`, `bzip2`, `xz`,
and `zstandard` are optional
([required and optional codecs](https://avro.apache.org/docs/1.12.0/specification/#required-codecs)).
DataFusion 54.1.0 enables all five compressed codecs on Arrow Avro
([workspace dependency declaration](https://github.com/apache/datafusion/blob/54.1.0/Cargo.toml#L90-L101)),
whereas pinned Paimon enables `apache-avro` only with Snappy and Zstandard in
addition to its built-in null/deflate path
([Paimon manifest](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/Cargo.toml#L97-L103)).

The product must publish a closed codec matrix. The recommended compatibility
target is all six specified codecs, but each is admitted independently through
bounded decompression, checksum/error tests, and an exact codec label. An
unknown or disabled codec is `unsupportedCodec`; it never falls back to null.

## 2. Local and guarded S3 feasibility

### Open-time Structure capture

The Header has no leading total length. A bounded parser must acquire front
ranges until the zero metadata-map terminator and 16-byte Header marker are
complete. From there, each Data Block reveals the next location:

1. decode checked count and stored size at the current offset;
2. retain the exact framing and bounded stored prefix;
3. jump to `payload_end` without reading the complete payload;
4. read and compare the 16-byte marker; and
5. continue at the next framing offset until exact object EOF.

This gives local and S3 the same semantic parser behind two honest Adapters.
It is an inference from the specified block layout, not a claim that OCF has a
random-access index. Remote cost is at least proportional to Block count unless
adjacent framing reads can be safely combined without violating admitted-byte
limits. The fixed #176 1k/10k/100k contained-remote production gate is therefore
material, not ceremonial.

Open retains a complete admitted Block directory but decodes no logical rows.
Every framing offset uses checked arithmetic; every sync marker must equal the
Header marker; and exact EOF must coincide with a complete block. Trailing
garbage, partial framing, a negative count/size, an overlong varint, or an
extent outside the Revision is malformed.

### Preview and Introspect

The retained cumulative Block counts let Preview locate a candidate Block for
a row offset. A live read still validates and decodes from that Block's first
record, because OCF has no within-Block row offset index.

- File Preview starts from the earliest Block needed for the requested bounded
  window.
- Schema-field Preview decodes the same rows with an audited top-level/nested
  projection; projection may skip values but never skips a Block because of a
  SQL predicate.
- Data-Block Preview is bounded to one addressed Block.
- Data-Block Introspect returns framing, stored/uncompressed sizes, codec,
  declared count, sync evidence, and the already admitted stored prefix.
- `Data Block > Stored payload` re-presents that prefix with zero new I/O.
- Physical entries stays unavailable unless a later decision proves a useful,
  bounded Avro-native record-position model. It must not fabricate Parquet Page
  positions or ORC chunks.

### Streaming Query

Query must fetch, decompress, and decode one Block quantum at a time into
bounded Arrow batches. Each actual scan receives a fresh reader; self-join
readers share the Run ledger and first-failure channel. Planning and
`ExecutionPlan::execute` perform no source I/O; first stream polling starts I/O.

The first version is sequential and reports file repartitioning unsupported.
This matches DataFusion's own source declaration
([`supports_repartitioning`](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-avro/src/source.rs#L163-L170))
without adopting its whole-object remote behavior.

Every SQL filter is reported `Unsupported`, and an unexpectedly supplied filter
is rejected. DataFusion retains the exact residual `FilterExec` above a complete
unpruned Avro stream. Projection pushdown is separate and may be enabled only
after skipped-field/schema-resolution fixtures pass. Provider LIMIT hints are
ignored; an engine Limit may stop later polling without changing the evidence
that the provider itself is complete and unpruned.

## 3. Current decoder and provider gaps

### `apache-avro` 0.21.0

Prisena currently resolves `apache-avro` 0.21.0 through Paimon
([lockfile](../../Cargo.lock)). Its `Reader` reads the Header automatically,
decodes metadata through a generic map, exposes only writer schema/user
metadata, and keeps physical Blocks private
([source](https://github.com/apache/avro-rs/blob/0f87fd5fcd57557b3831bed7a4540d7c63517dec/avro/src/reader.rs#L59-L117)).
It therefore cannot produce exact retained Header framing or a Block arena.

It has a process-global, first-set allocation ceiling whose default is 512 MiB
([allocation setting](https://github.com/apache/avro-rs/blob/0f87fd5fcd57557b3831bed7a4540d7c63517dec/avro/src/util.rs#L27-L32)),
but that is not a per-attempt ledger. Block compressed bytes are resized from
the declared size before decompression
([block reader](https://github.com/apache/avro-rs/blob/0f87fd5fcd57557b3831bed7a4540d7c63517dec/avro/src/reader.rs#L119-L164)),
while decompression allocates fresh, potentially unbounded output; Snappy also
slices `len - 4`, and several optional-codec paths contain `unwrap`
([codec source](https://github.com/apache/avro-rs/blob/0f87fd5fcd57557b3831bed7a4540d7c63517dec/avro/src/codec.rs#L139-L214)).
It must remain the Paimon manifest dependency unless separately replaced; it is
not the recommended standalone data decoder.

### Arrow Avro 58.4.0 and DataFusion 54.1.0

Prisena's current Arrow family is 58.4.0, although the optional DataFusion Avro
feature is not currently enabled ([workspace and lockfile](../../Cargo.toml)).
Arrow Avro provides Arrow-native OCF batches, writer/reader schema resolution,
and projection, so it is the stronger basis. Its exact 58.4.0 sources still
have blocking safety gaps:

- Header metadata has no caller limit; signed key/value lengths are cast to
  `usize`, and bytes are appended until framing finishes
  ([Header decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/header.rs#L188-L345)).
- a Block reserves its advertised stored size directly
  ([Block decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/block.rs#L78-L126));
- compressed output is accumulated into unbounded vectors, and a Snappy block
  shorter than four bytes panics while taking the CRC suffix
  ([compression](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/compression.rs#L49-L126));
- the high-level Reader retains Block sync bytes but does not compare them with
  the Header marker before decoding
  ([Reader loop](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/mod.rs#L1360-L1397)); and
- the streaming VLQ decoder has no explicit ten-byte/shift-overflow failure
  ([VLQ decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/vlq.rs#L24-L45)).

DataFusion's `AvroSource` adds projection and schema adaptation, but for a
remote `GetResultPayload::Stream` it calls `bytes().await` and then constructs
two readers over the complete object
([source](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-avro/src/source.rs#L188-L244)).
Schema inference has the same full-object TODO for remote streams
([format](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-avro/src/file_format.rs#L107-L129)).

Consequently the implementation prerequisite is an immutable audited Arrow
Avro patch/fork (preferably upstreamed) or an equivalent checked decoder that:

- accepts Prisena's already checked Header/Block framing without reparsing it;
- uses caller-owned compressed/decompressed/Arrow workspace reservations;
- validates sync and checksums before publishing rows;
- offers cancellation checkpoints and deterministic first failure;
- never stages a complete remote object; and
- creates a private DataFusion provider over fresh purpose-bound readers.

Wrapping the current readers in a byte-limited `Read` does not bound
decompression, Arrow builders, parser recursion, or allocation panics and does
not satisfy this prerequisite.

## 4. Paimon composition: preserve accepted decisions

Pinned Paimon dispatches `.avro` through `AvroFormatReader`
([format dispatch](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/mod.rs#L161-L229)).
That reader says OCF is sequential, reads the full file range, collects all
records as `apache_avro::Value`, and then applies row selection/residual filters
and emits chunks
([reader](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/avro.rs#L42-L113)).
The Paimon TableProvider classifies/passes supported filters into its
`ReadBuilder`, which may use planning/file statistics before residual filtering
([provider](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/table/mod.rs#L404-L515)).

Prisena already classifies an Avro manifest child but retains it as an
undrillable known format ([`DataFileFormat`](../../crates/prisena-paimon/src/lib.rs)).
This is compatible with the current honest state: whole-table Query may be
semantically available through Paimon while physical drill-in is
`notImplemented`.

Do not reopen the accepted Paimon ownership decisions:

- [#176](https://github.com/prisena/prisena/issues/176#issuecomment-5374700656)
  fixes independent ORC/Avro family admission: 64 MiB final retained, 128 MiB
  working high-water, 64 MiB metadata source reads, 128 MiB contained-remote
  wire bytes, a 15-second family sub-deadline, 100,000 Avro Blocks per Session
  and subject, bounded Schema/metadata/parser recursion, and production
  1k/10k/100k local plus contained-remote matrices. Until it passes, Avro
  structure, Live detail, and Physical Preview stay the specified terminal
  `notImplemented` result with no prefix arena on the production path.
- [#175](https://github.com/prisena/prisena/issues/175#issuecomment-5374701772)
  fixes the same-pass typed Paimon Query Scan observer and Window/Run-Tab-owned
  evidence lease. Avro must contribute through that accepted transaction; it
  must not parse plans, replan, or create another Run registry.

`prisena-paimon` keeps table semantics. Each unique active Avro identity is
captured once under the parent Open/Retained Account and gets at most one File
Reference/heavy arena. Nested navigation uses that arena. Opening the child as
a separate Target creates a new Session/account. Whole-table Query remains one
pinned Paimon provider; it is never implemented by unioning leaf providers.

The current Paimon Avro row reader must nevertheless be replaced or bypassed by
a required, no-fallback bridge to the accepted `prisena-avro` decoder before a
Paimon Avro Query lane is claimed. The first bridge advertises all SQL filters
as `Unsupported`, rejects unexpected pushed filters, sends no data predicate or
provider LIMIT hint into the pinned reader, and leaves DataFusion's residual
above the complete logical Paimon stream. This adds a decoder-safety gate; it
does not change #175's Account ownership or #176's retained-structure policy.

## 5. Recommended minimal Interface

### Interface shape: two behavioral entry points

The following is representative Rust, not final lifetime spelling:

```rust
pub async fn capture_avro<R: AvroRandomAccess>(
    request: AvroCaptureRequest<'_, R>,
) -> Result<CapturedAvro<R>, AvroFailure>;

pub fn use_avro<U: AvroUse>(
    subject: &RetainedAvroSubject,
    request: U,
    context: U::Context,
) -> U::Future;

pub trait AvroUse: private::Sealed {
    type Context;
    type Output;
    type Future: Future<Output = Result<Self::Output, AvroFailure>>;
}
```

`CapturedAvro<R>` is an unpublished staging capsule containing the pure subject,
the independently remeasured `RetainedAudit`, and the caller's unchanged source
Adapter. Extracting those values is data movement, not a third behavioral
entry point. Core still performs final Revision validation, drain,
`CaptureRuntime::seal`, process admission, and atomic Session publication. The
Avro Module has no publication authority. Paimon consumes the same capture
inside its parent transaction rather than sealing a child account.

`AvroUse` is sealed and implemented only for compiler-visible Avro-native
requests:

| Request | Associated context | Output | Source I/O |
| --- | --- | --- | --- |
| `Overview`, `SchemaPage`, `MetadataPage`, `BlocksPage`, `RetainedValueWindow` | `()` | exact typed retained projection | none |
| `Preview` | core-owned non-committing Preview context | provisional bounded rows | exact addressed Blocks |
| `IntrospectBlock` | core-owned non-committing Introspect context | provisional Block Detail | exact addressed Block |
| `BindQuery` | cloneable core-owned Run context | consumed opaque `AvroQueryBinding` | none until first provider poll |
| `BindPaimonRead` | Paimon Run child context | required bounded child reader | none until Paimon polls |

Associated context/output types prevent a Preview request from receiving a Run
ledger and prevent callers from downcasting a universal result. This one
function concentrates Avro use ordering while native request types retain their
own invariants. It is not `FormatAction`, not serializable, and not implemented
by Parquet/ORC/Paimon.

The external source seam is intentionally tiny:

```rust
pub trait AvroRandomAccess: Send + Sync {
    fn len(&self) -> u64;
    fn read_exact_range(&self, range: Range<u64>) -> AvroRangeFuture<'_>;
}
```

The two planned production Adapters are an opened-file local reader and core's
revision-guarded S3 exact-range operation. The repository's current path-based
local replacement limitation remains a release gate; this design does not
claim descriptor-relative no-follow traversal already exists. A scripted
in-memory Adapter drives the same Interface tests. The trait contains no path,
URL, bucket, object key, credential, lease, signer, cache, arbitrary method, or
caller-chosen range budget.

### Usage

```rust
let captured = capture_avro(AvroCaptureRequest {
    source,
    provenance,
    policy: frozen_avro_policy,
    capture: &open_attempt.runtime,
}).await?;

let (subject, audit, source) = captured.into_parts();
core.validate_final_revision(&source).await?;
let account = open_attempt.runtime.seal(audit)?;
core.admit_and_publish_avro(subject, source, account).await?;

let blocks = use_avro(&subject, BlocksPage { offset: 0, limit: 100 }, ()).await?;
let preview = use_avro(&subject, Preview { scope, offset: 0, limit: 100 },
                       core.preview_context()).await?;
let binding = use_avro(&subject, BindQuery, core.run_context()).await?;
```

### What the implementation hides

- checked varints, map-block framing, duplicate detection, exact extents and
  sync comparison;
- Schema JSON/graph limits, named-type resolution and Arrow mapping;
- codec selection, bounded decompression and checksum verification;
- Block directory/cumulative-row lookup and retained-prefix accounting;
- projection-safe record decoding and reader-schema resolution;
- Preview/Introspect Block scheduling and first-failure selection;
- the private DataFusion `TableProvider`/`FileSource`/`FileOpener`; and
- the Paimon child reader bridge.

Callers know only typed request ordering, terminal availability, resource and
revision guarantees, and returned evidence. Tests cross the same Interface.

## 6. Dependency categories and seam placement

| Dependency | Category | Treatment |
| --- | --- | --- |
| OCF framing, arena, paging, accounting | In-process | Keep inside `prisena-avro`; pure/adversarial tests use `capture_avro`/`use_avro`. |
| Opened local file and guarded S3 operation | Local-substitutable from the leaf | Two real `AvroRandomAccess` Adapters plus scripted memory; no universal storage Interface. |
| Arrow Avro decoder/codecs | True external | Immutable audited patch/fork or accepted upstream release; keep decoder seams private and test observable Module outcomes. |
| DataFusion execution | In-process external library | Return one opaque binding to core; `prisena-query` stays format-blind. |
| Paimon provider | True external plus repository-owned composition | `prisena-paimon` owns the required bridge and same-pass contributor; no leaf-provider union. |
| Capture/Session/remote authority | Existing repository Modules | Reuse `CaptureRuntime`, typed-policy-bound `FileOpen`, purpose operations, and final admission; do not duplicate them. |

There is no justification for an injected decoder trait with one implementation.
The audited decoder is a private implementation detail. `AvroRandomAccess` is a
real seam because local and guarded S3 genuinely vary.

### Deletion test

If `prisena-avro` is deleted, exact Header-map framing, schema/name resolution,
Block walking, sync/checksum validation, codec bounds, cumulative-row lookup,
Preview, Block Introspect, retained payload, provider construction, and Paimon
child decoding reappear across core, Paimon, Tauri commands, and tests. The
Module therefore earns leverage and locality.

Deleting only the sealed `AvroUse` trait would spread request/context/output
pairing and error ordering across those callers. Deleting the static frontend
Inspection Format Host is a separate change and does not justify moving native
evidence into a universal tree.

## 7. Invariants and typed failures

Required invariants:

1. One capture binds one exact local File Revision or guarded Object Revision.
2. The retained subject owns no source, lease, credential, operation, provider,
   mutable live availability, or final-admission handle.
3. Open records every admitted Header/Schema/Block node or a terminal family
   outcome; structure projection performs zero I/O.
4. All signed lengths/counts, offsets, cumulative rows, allocations, and
   decompressed sizes use checked arithmetic and the frozen policy.
5. Every Block marker matches the Header marker before the Block becomes
   trusted; every checksum is verified where the codec defines one.
6. No decoder allocation occurs before reservation. Worker permits and guards
   live inside the real blocking work and drain before final admission.
7. Preview/Introspect/Run reuse the Session's exact source authority through a
   fresh purpose operation and reader; they never adopt current mutable
   Connection state.
8. SQL predicate pruning is disabled. Projection never changes row truth.
9. Paimon Avro failure never drops a child or returns a partial table. Before
   #176 passes, its retained family result remains the specified
   `notImplemented`; before the safe Query bridge passes, Query is withheld.

Minimum typed failures include:

- `notAvro`, `malformedHeader`, `malformedMetadataMap`,
  `duplicateMetadataKey`, `missingWriterSchema`, `invalidWriterSchema`,
  `schemaLimitExceeded`, `unsupportedCodec`;
- `malformedBlock`, `countOverflow`, `extentOutOfBounds`, `syncMismatch`,
  `checksumMismatch`, `decoderHardeningUnavailable`;
- canonical resource/deadline/cancellation/worker/drain failures from
  `CaptureRuntime`;
- `revisionChanged`, `sourceUnavailable`, `staleNodeReference`,
  `schemaResolutionFailed`, `decodeLimitExceeded`; and
- Paimon terminal reasons that distinguish family gate not passed, decoder or
  fixture missing, child unavailable, and same-pass observer unavailable.

Errors crossing IPC contain safe source/evidence identities, not arbitrary
paths, object keys, credentials, decoder debug dumps, or raw payloads.

## 8. Required gates before implementation can be exposed

The Paimon structure gate is already fixed by #176 and is not re-decided here.
Standalone local/S3 policy is separate and must be calibrated against the real
`prisena-avro` implementation; passing the Paimon family gate does not
automatically admit standalone Sessions.

At minimum the implementation map must require:

- positive/negative/multi-block Header maps, zero terminator, duplicate keys,
  overlong varints, `i64::MIN`, truncated extents, trailing garbage, and sync
  mutations;
- bounded flat/deep/recursive/named/aliased/default/union/logical schemas and
  incompatible reader-schema cases;
- null/deflate/Snappy/Bzip2/XZ/Zstandard valid, corrupt, checksum, and
  decompression-bomb fixtures for the claimed matrix;
- exact/one-smaller tests for every count, source/wire, working, retained,
  recursion, deadline, reader and worker axis;
- no-pruning truth traps, unexpected-filter rejection, projection/skipper
  corruption tests, self-join shared-ledger tests, and first-poll I/O tests;
- local replacement and guarded S3 Version-ID/ETag/If-Match/range/full-object-
  fallback/redirect/cancel/revoke/drain matrices;
- Paimon append, primary-key merge, deletion-vector and schema-evolution Avro
  fixtures through the same required bridge and #175 observer; and
- native macOS/WKWebView plus shipping-exclusion gates. Browser Mock alone is
  not native evidence.

Until those gates pass, this document is architecture research only. Prisena
must not claim standalone Avro, Avro child drill-in, or release-accepted Paimon
Avro Query support.
