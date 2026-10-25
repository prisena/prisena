# Explicit flat copied-output source ledger

This describes unexecuted source for `RangePreparedParquet::reader_flat_owned`,
not a production row capability or completed P/W/native qualification. The
existing `reader`, borrowed visitor and captured-owned routes retain their
existing behavior. The caller explicitly selects the new output strategy.

## Why a separate strategy

The generic owned cursor prepays `scan_allowance + arrow_allowance` for every
emitted batch. Its Arrow envelope prices the entire current Row Group's decoded
values, dictionary/expanded data and reader state. That envelope is safe for an
arbitrary retained generic batch but expensive per256-row output. A real Delta
ordinary `COUNT + SUM` failed under the unchanged64MiB helper limit when its
executed plan included `RepartitionExec RoundRobinBatch(12)` before DeltaScan;
the first LIMIT7 window succeeded. Neither default8192 nor an explicitly frozen
512 engine batch setting eliminated that failure. The source observation is
queue retention; no CoalesceBatchesExec was in the actual failing plan.

The new strategy keeps checked scanning, Page/level/codec admission and the
complete generic decoder working reservation. It does not reduce an upstream
allowance. Instead it copies each emitted batch's admitted six flat scalar
kinds into helper-controlled Arrow builders. Every copy is covered by one
additional whole-group reservation established before the first Arrow batch
`next`, and shared by the cursor and all emitted leases. This avoids inferring
aggregate upstream decoder capacities or zero-copy sharing from a single batch.

## Prior group formula

Let R be the real checked Row Group row count, B the accepted batch size
(1..=256), K=ceil(R/B), D the selected direct root field count, E the checked
Page preflight's total expanded binary bytes for those fields, S the existing
scan allowance, and A the existing whole-group Arrow allowance. No row count
comes from Delta statistics or an assumed file ordinal.

`group_copy_bytes` reserves:

- E once across all string/binary fields;
- `K * D * size_of::<ArrayRef>()` for exact-capacity output column Vecs;
- per selected field, K concrete array/control contributions below;
- per field, `R + 64*K` for validity bitmaps (an upper for bit-packing plus
  the published MutableBuffer rounding to a multiple of64 bytes);
- Boolean values: another `R + 64*K`;
- Int32 values: `4*R`; Int64 and Float64 values: `8*R`;
- Utf8/Binary offsets: `4*(R+K)`, one extra i32 offset for each batch.

The cursor adds `S + A + arc_bytes::<GroupOutput<Permit>>()`. S+A retains one
complete schema/checked-owner alias envelope for the entire group's output
lifetime. It is deliberately separate from the unchanged current decoder
working permits. Previously retained group envelopes and the lease-account
control are included in the same64MiB joint test before the new reserve.

Every copied unit must have exactly `min(B, rows_remaining)` rows. An unexpected
short/empty batch refuses before copying; therefore no more than K nonempty
copies can consume this group envelope. Last-group EOF still verifies all
original row/value counts. Unsupported nested paths refuse before Arrow
construction, and unexpected Arrow types refuse without materializing copies.

## Concrete copy call tree and allocation requests

Sources are published Arrow/Parquet59.3.0 and pinned Rust1.98.1 on64-bit macOS.
No dependency, inventory or upstream source is changed.

- `arrow-array/src/builder/primitive_builder.rs::with_capacity` requests exactly
  R_batch Int32/Int64/Float64 value slots and a lazy NullBufferBuilder. All append calls
  fit the prior exact capacities; no collector or Vec growth is used.
- `boolean_builder.rs::with_capacity` creates a BooleanBufferBuilder and lazy
  validity builder. `arrow-buffer/src/builder/boolean.rs::new` converts bits to
  bytes; `buffer/mutable.rs::with_capacity` rounds to a multiple of64 bytes.
- `generic_bytes_builder.rs::with_capacity` requests exactly R_batch+1 i32
  offsets and the sum of non-null input cell lengths. Each cell is copied
  unchanged; null cells copy no payload. Their total across the group is at
  most E, as already established by checked plain/dictionary Page preflight.
- Each builder `finish` transfers its owned buffers, never `finish_cloned`.
  `ArrayDataBuilder::add_buffer` temporarily grows its empty Vec<Buffer> to
  Rust's minimum four slots; this is explicitly covered per output array.
  `GenericByteBuilder::finish` resets its emptied offset Vec with one push:
  four i32 slots, separately included even for the other scalar kinds.
- Each completed concrete array gets one `Arc::new`. The upper uses its actual
  public concrete type, plus Arc's two counters/alignment through the existing
  `arc_bytes` helper. No boxed ArrayBuilder, DataType heap payload, nested child
  array, dynamic cast or normalization is introduced.
- At most three Arrow immutable buffer-owner headers exist per concrete
  array: value, offset and validity. Each private `arrow-buffer::Bytes` header
  contains pointer/length/Deallocation and optionally the pool Mutex. The
  source defines an explicit public-field upper: pointer+length, enum tag plus
  **both** Standard(Layout) and Custom(Arc<dyn Allocation>,usize) payloads,
  plus `Mutex<Option<Box<dyn Any+Send+Sync>>>` matching the optional fat-pointer
  reservation field. A private-header Arc and the selected64-byte macOS Mutex
  backing box are charged for each possible header, even with `pool` disabled.
  No pool reservation/claim operation is performed or attributed here.
  `BufferViewUpper` similarly contains the published Arc/pointer/length fields.
  These field-based Layout uppers are not measured allocator metadata or RSS.
- `RecordBatch::try_new` borrows the already admitted schema and consumes the
  exact-capacity column Vec. The schema is not rebuilt; its owner/header stays
  covered by the additional S+A envelope and held prepared source metadata.

Copy byte/iteration work is charged to the existing cumulative work account
before builders. Extra checkpoints occur before columns, every64 values and
before publication. The bounded input-length scan is prepaid separately before
it runs. No work limit, error category or scalar ceiling is relaxed.

## Ownership and verification obligations

One GroupOutput holds the original reserve; its last Drop releases that
reserve before decrementing the original retained-byte account. Reader/group
EOF drops only the cursor's hold. Each emitted BatchLease keeps the same group
owner and prepared source. Generic leases retain their previous per-output
reservation. No Weak owner, new authority or new resource ledger is introduced.

The existing raw handoff contract remains: a caller extracting the bare batch
holds its returned lease until all schema/array/Buffer clones and slices are
released. The helper cannot detect arbitrary aliases. A native caller that
attaches leases to every buffer must preserve those owners through last alias.
Caller containers/adaptations need their own payment.

New source tests cover64 simultaneously retained batches across two actual
8192-row groups with duplicate declared ordinals; last raw Buffer+lease after
reader/prepared Drop; the exact real group reservation and q−1 refusal before
Arrow next; the five original nullable scalar types including empty values and64KiB
binary/65535-byte UTF8; failure/cancellation after an output; every observed
copy checkpoint; explicit nested refusal; and independent allocation-request
peaks for the large primitive and all-scalar cases. They are **not yet run**.
Both feature modes, strict warnings, all existing caller gates and actual
ordinary/native/default-settings integration must pass before qualification.


## Explicit Float64 profile extension (unexecuted source)

The named flat-owned APIs additionally admit plain unannotated Parquet DOUBLE;
legacy `reader`, `reader_with_schema`, schema-only, captured-owned and borrowed
entry points retain their original scalar admission. Private profile selection
reaches both zero-allocation schema/projection walks and `ColumnScan` before
Arrow construction or selected Page I/O. The schema product carries a private
profile bit as part of its concrete quoted owner, and schema readers check it
as well as exact prepared-member Arc identity. No equal-schema substitution or
caller-supplied public flag can select another profile.

The only payload change is DOUBLE in the existing eight-byte fixed-width
PLAIN walk. Exact `count*8` length checks apply to dictionary and data values,
with unchanged overflow/work/checkpoint, CRC, header, dictionary index, codec,
level and row-count checks. Every bit pattern is a valid f64 source value;
there is no finite-only filter, NaN normalization, cast or new scalar decoder.
The published Parquet59.3 primitive array reader already constructs Float64Array
for physical DOUBLE. The ordinary reader's closed scalar guard still refuses
DOUBLE before reaching that payload or Arrow reader.

`Float64Builder` is the published `PrimitiveBuilder<Float64Type>` specialization:
`with_capacity(R_batch)` requests exactly `R_batch` f64 slots with a lazy validity
builder; `append_option` appends at most that row count; `finish` moves its Vec
into `ArrayData` and then the concrete Float64Array. Thus `8*R` pays the group
value payload; the existing bitmap, typed `arc_bytes::<Float64Array>`, buffer
headers, transient four-slot Buffer Vec and group-owner terms pay its actual
control requests. No private layout getter or arbitrary extra margin is added.
Neutral forwarding prices the concrete Float64Array and one value plus any
validity Buffer, wrapping both in the same existing original batch/lease and
original forwarding permit. Payload bits/pointers are unchanged; caller schema
ownership remains a separate original-P obligation.

New written tests use trusted ArrowWriter output with 1025 nullable doubles in
two real Row Groups and nine 128-row-or-smaller output batches. Plain/uncompressed
and dictionary/Snappy sources include a payload-bearing NaN, positive/negative
infinity, signed zero, smallest positive normal/subnormal, finite values and nulls. Values
are compared by `to_bits` outside null positions, never float equality. Tests
also cover sliced input copies, isolated copy allocation-request components,
last raw Buffer plus explicit lease, private profile/source mismatch, exact schema reserve and q−1 before any
constructor allocation, exact prior group reserve and q−1 refusal before Arrow `next`, independently encoded
PLAIN payloads of `8*N-1`, `8*N`, `8*N+1` bytes, zero-copy native-neutral
forwarding and last value/validity aliases. All are unexecuted at this handoff.
No production table Row/Preview/SQL capability or complete native P/W bound is
claimed. Both feature modes, strict checks and actual native callers still need
verification on the integrated source.
