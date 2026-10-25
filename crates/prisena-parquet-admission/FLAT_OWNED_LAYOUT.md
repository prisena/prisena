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
allowance. Instead it copies each emitted batch's admitted five flat scalar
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
- Int32 values: `4*R`; Int64 values: `8*R`;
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
  R_batch Int32/Int64 value slots and a lazy NullBufferBuilder. All append calls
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
Arrow next; all five nullable scalar types including empty values and64KiB
binary/65535-byte UTF8; failure/cancellation after an output; every observed
copy checkpoint; explicit nested refusal; and independent allocation-request
peaks for the large primitive and all-scalar cases. They are **not yet run**.
Both feature modes, strict warnings, all existing caller gates and actual
ordinary/native/default-settings integration must pass before qualification.
