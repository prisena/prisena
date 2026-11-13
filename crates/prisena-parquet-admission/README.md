# Bounded Parquet protocols and selected physical reading

This source-neutral crate owns the shared Page-header protocol and a separate
Compact footer-shape/count preflight. It owns no path, descriptor, source grant,
Job runtime, Session, DataFusion provider or presentation. The default feature
set stays protocol-only. The optional physical helper below serves bounded
Delta checkpoint metadata, an owned captured-source reader and an explicit
bounded complete-column range reader used by the excluded FileSource proof.
These helpers grant no application Delta row, descriptor-backed range or
large-table authority. [ADR-0192](../../docs/decisions/0192-share-bounded-parquet-protocol-primitives.md)
refines ADR-0161's parser location while preserving its source and bounds.

## Existing Page-header protocol

`decode_page_header(reader, max_header_bytes)` decodes one raw header through
published `polars-parquet-format =0.1.0` with default features disabled.
`PageHeaderProtocol::new` exposes the same protocol to the existing private
Parquet field recorder; no text-valued structure should use this Page-header
adapter, whose unknown binary skip deliberately does not require UTF-8.
The allocation-policy ceiling is
`bytes × (size_of::<usize>() + size_of::<i16>()) + size_of::<i16>()`, checked
for addressability. At 64 KiB it is 655362 bytes on arm64. Default unknown-field
skip depth is 64; the underlying protocol trait also exposes explicit skip-depth
operations. The reader's source ceiling and delivered/read-ahead accounting
remain the caller's responsibility; `max_header_bytes` alone limits allocation
accounting, not I/O. Neither this formula nor parser consumption is RSS.

`prisena-parquet/src/page_header.rs` stays the private inspection/field-recording
facade. Scanning, inline decoding, detail reads and captured evidence stay in
that leaf; its existing field recorder and original tests remain there.

## Footer preflight

`preflight_footer(bytes, &FooterLimits, checkpoint)` walks exactly one complete
Compact FileMetaData body, without file framing or its length/magic trailer.
It checks known field and list-element wire types, required fields, union/empty
markers, integer widths, nonnegative count declarations, duplicate field IDs,
UTF-8 for known text and complete bounded unknown values. Unknown nested fields
use their own opaque context rather than inheriting a known parent's field map.
Unknown binary bytes remain binary. Fixed duplicate-ID scratch has at most
128 slots per active struct depth; the scanner builds no tree/list/source buffer
and allocates no heap of its own. A caller's checkpoint can allocate separately.

The footer checks these [Apache Compact encodings](https://github.com/apache/thrift/blob/master/doc/specs/thrift-compact-protocol.md#boolean-encoding):
collection booleans accept only `1`/`2`, empty Lists/Sets retain a valid element
type, and extended List/Set form declares at least 15 elements. Parquet 59.3's
permissive zero-boolean and zero-List-header reader compatibility is excluded.
Empty Map's special `0` encoding remains valid. These checks do not establish
every Compact canonicalization rule. They apply to the new footer preflight;
the extracted existing Page-header protocol keeps its published behavior.

These conservative table-metadata ceilings may only be narrowed, including to
zero. They are not the default Parquet product's file limits.

| Axis | Ceiling |
| --- | --- |
| Footer body | 256 KiB |
| Wire depth (root zero; nested struct/list/set/map adds one) | 32 |
| Fields per struct / total fields | 128 / 65536 |
| Container items / aggregate items | 16384 / 65536 |
| One binary/text value / aggregate binary bytes | 64 KiB / 256 KiB |
| Charged work | 8 Mi steps |
| Schema elements / one num_children declaration | 2048 / 2048 |
| Row Groups / columns per Row Group / total Column Chunks | 32 / 512 / 16384 |
| Root or individual Row Group row declaration | 16384 |
| One ColumnMetaData.num_values declaration | 262144 |

Lists/sets count elements; maps count key/value pairs. Known text bytes also
participate in binary bytes. `FooterStats` counts protocol declarations,
including root rows, the sum of Row Group declarations and the sum/max column
value declarations; it does not establish equality or observed row totals.
Known text validation operates on at most 64 KiB slices in this default profile. Other loops check the
caller within 1024 charged steps, plus entry/exit. `FooterError::Interrupted(E)`
and `into_interrupted` preserve the original failure; limit/syntax errors carry
fixed classifications and offsets, not source excerpts.

The field map follows the published Parquet **59.3.0** reader, including its
conditional crypto structures and newer logical/geo/size fields. Revalidate it
against actual readers and macros on a cohort upgrade, not only an older
Thrift IDL or the header parser's format schema. The
[independent source audit](../../docs/research/parquet-footer-schema-20261022.md)
records the exact field/source inventory and compatibility limits.

## Standalone footer preflight is not metadata or row admission

This preflight is a protocol prerequisite. It invokes no upstream untrusted
metadata builder. Wire depth does not bound a flattened schema's logical depth;
num_children still needs complete topology/child-sum validation. Names/paths and
other semantic expansion, metadata Vec/builder capacities, source extents,
embedded Arrow hints, codecs, Page levels/dictionaries, expanded scalar output,
batches and complete checkpoint recipes need separate admission and resource
reservations before their constructors/readers run.

Exact interpretation compatibility is also required. Parquet 59.3's generic
unknown-field skip does not consume collection boolean bytes the same way as
the actual Compact grammar. The preflight accepts valid bounded grammar; it
makes no promise that this reader will consume every unknown extension at the
same offsets. A later materializer handoff must reject unadmitted cases or use
a reviewed checked implementation, rather than treating preflight success as
its authority. No new upstream source patch is selected here.

The existing Header-only Parquet caller is unchanged in behavior. Delta's native
metadata plugin also uses the optional checked physical reader below for its
checkpoint replay. Remaining table-row gates and source-bound native acceptance
stay in [the migration ledger](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md).

```sh
cargo test -p prisena-parquet-admission --locked
cargo clippy -p prisena-parquet-admission --all-targets --locked -- -D warnings
```

Tests use independently encoded hostile Compact inputs and real trusted writer/
checkpoint footer bytes. Malformed inputs go only through the preflight. Local
allocation probes cover valid and huge-declaration refusal paths; their zero
heap result applies to the synchronous scanner call, not upstream construction,
callback behavior, the process or RSS.


## Optional checked physical readers

The P3b-2 borrowed path under the explicit physical Cargo feature exposes
physical::prepare, PreparedParquet::schema and PreparedParquet::visit_batches.
The native Delta
metadata adapter calls it through its pure leaf, which owns instance/sidecar
closure and replay. Native acceptance is tracked separately in P3b-3b; table
Preview/Query and provider adoption remain P4/P6.

The caller supplies immutable bytes and a PhysicalControl over its current
shared working ledger. A prepared object borrows those bytes and retains a
metadata permit; it stores no path, FD, Job runtime or cancellation callback.
Each visit uses its supplied current control and fresh Page/decoder state.
Original control and visitor errors survive through into_interrupted.

Internally both captured-source readers borrow one metadata-only decoder view
and use the same selected-column loader and Page/Arrow handoff. Footer geometry
and column positions remain absolute u64 values; compact complete-column buffers
are validated against their actual origins before Page parsing. The public
captured-source entry points retain their existing size profiles, work accounts,
limits and source-ownership contracts. The explicit range facade below also
uses these seams; descriptor-backed application integration remains later work.
The [scoped factoring acceptance](../../docs/research/checked-reader-storage-refactor-acceptance-20261023.md)
records the same-reader regressions and actual Delta checkpoint native smoke.

Preparation checks PAR1 framing and a closed-profile pass of the same Compact
walker before allocating a borrowed schema/count/extent capture. Unknown
footer fields, external ColumnChunk paths, crypto and geo statistics are refused.
Flattened topology, repetition, primitive/logical consistency, sibling names and
field IDs, complete leaf paths, row/column totals and non-overlapping in-file
chunk ranges are checked before published metadata/SchemaDescriptor construction.
Encoding/column/size statistics are skipped; embedded Arrow schema metadata
never directs construction.

Selected complete chunks then pass a strict known Page-header prefix check,
the existing bounded raw decoder, CRC checks, exact stored/decoded extents and
payload validation. Snappy uses the already locked public snap raw API: declared
output length is checked before allocation, and actual output must match exactly.
This uses no private compression API, experimental feature or new Variant package.

The initial value subset is BOOLEAN, signed INT32/INT64 and binary/UTF-8
BYTE_ARRAY; PLAIN, PLAIN_DICTIONARY/RLE_DICTIONARY and BOOLEAN-only RLE.
A dictionary Page's PLAIN_DICTIONARY header is its admitted PLAIN payload alias.
Nonzero levels use RLE/hybrid streams; an unused zero-maximum level may retain
RLE or BIT_PACKED as its tag. Brotli/ZSTD/LZ4, DELTA encodings, byte-stream
split, selected INT96/fixed/decimal/extension/view types, legacy list forms and
nested repetition are unadmitted. The existing Parquet product retains its own
independent codec/type scope.

Optional Structs and canonical scalar Lists/UTF-8 key-value Maps are supported
with at most one repeated ancestor. MAP key/value projection must be complete.
Before Arrow, sibling Struct presence and Map row/entry traces must agree;
null/empty containers and null values remain distinct. Each data Page must
start on a record boundary. PLAIN lengths/UTF-8, levels, dictionary order,
prefixes/indices, padding and expanded binary output are checked before their
published value reader runs.

Private public-trait FileReader/RowGroupReader adapters contain only checked
Page buffers. Parquet's existing Arc<dyn FileReader> implementation supplies
RowGroups. Raw row/column methods explicitly refuse; there is no ChunkReader,
serialized reader or file fallback. Each internal metadata view contains one
real selected Row Group and its row count, with the validated shared schema.
FieldLevels uses no Arrow hint. Only then does try_new_with_row_groups produce
bounded batches.

A legacy absent dictionary_page_offset is accepted only when the first
observed Page at the chunk start is its sole dictionary; the first Data Page
must follow that validated dictionary exactly. Explicit dictionary/Data Page
offsets remain exact. The source declaration and observed layout remain
distinct facts; the helper does not fabricate a declared offset.

### Explicit bounded GZIP option

Existing `prepare`, `prepare_owned` and `prepare_ranges` retain the original
UNCOMPRESSED/SNAPPY subset and refuse GZIP. The additive `prepare_with_options`,
`prepare_owned_with_options` and `prepare_ranges_with_options` take
`PhysicalOptions::gzip_pages()` to opt into one GZIP member per Page. Default
options preserve the original subset. No codec option changes source authority,
physical limits/types/collections, Query funding or native policy/acceptance.

The new framing follows [RFC1952](https://www.rfc-editor.org/rfc/rfc1952.html):
magic/method/reserved flags, bounded FEXTRA/name/comment, optional header CRC16,
exact declared ISIZE, complete DEFLATE consumption and decoded CRC32.
Concatenated members are valid GZIP. The
[Parquet compression specification](https://github.com/apache/parquet-format/blob/master/Compression.md)
recommends that readers support multiple members and that writers avoid them by
default. This explicit first option is a deliberate single-member compatibility
subset, not complete Parquet GZIP support. Where a later member header is
recognizable after a valid first trailer, it refuses as
`Unsupported("gzip-multiple-members")`; otherwise exact trailing/size checks can
refuse before that distinction. Actual CRC/DEFLATE/ISIZE corruption remains
invalid.
A V2 uncompressed values segment remains exact raw bytes; the existing empty
all-null values segment can require no codec operation. Header/framing admission
and its fixed state work precede the paid Page output allocation. Caller limits
already fence both stored and decoded Page bytes (2 MiB ceilings), and output is
one fallible exact reservation under the existing joint scan allowance.

The published miniz_oxide 0.8.9 raw inflate core uses caller output and fixed inline
Huffman state; it adds no heap/scratch decoder constructor. Its existing locked
source is an optional direct physical dependency, with defaults disabled; no
package version/source/checksum or Cargo default feature changes. The unbounded
published Parquet GZIP convenience decoder is not called. Logical work prepays
header bytes/FHCRC, `size_of::<DecompressorOxide>()` initialization, per core call
new-input bytes + available output bytes + 1, and final CRC bytes. The caller
also pays/initializes output in 64 KiB units. Every core call sees at most 64 KiB
new input and 64 KiB available output while retaining prior output as its
dictionary. A full output slice can still consume bounded input containing
empty DEFLATE blocks; genuine additional output demand refuses without growing
or replacing that slice. Actual consumption/progress and exact final lengths are
checked; original callback E
survives. These are charged work units, not CPU instructions/RSS/stack or a
wall-clock bound. The fixed codec state is stack storage; allocator probes cover
heap requests separately.

[The exact fixture record](checks/gzip/README.md) binds 23 real GZIP Page streams
from all 23 Parquet members in the seven inventoried official v6 COW ZIPs. Those
are codec tests; full official schemas remain outside the existing
scalar/collection subset.
Synthetic trusted-writer tests separately exercise explicit borrowed/owned/range
APIs, V1/V2 PLAIN/dictionaries, malformed/header/trailer/CRC/size/refusal and
original cancellation prefixes. Matching source/feature/runtime and native row
gates remain separate. Existing Delta/checkpoint callers use default options and
do not acquire GZIP support through this change.

```sh
python3 crates/prisena-parquet-admission/checks/gzip/verify_fixtures.py --upstream-root /path/to/exact/hudi-rs
```

### Explicit inventoried Hudi v6 physical option (source implementation; unbuilt)

`PhysicalOptions::hudi_v6_cow()` adds the exact inventoried v6 COW scalar and
collection profile plus bounded single-member GZIP. Default options and
`gzip_pages()` retain their original type/collection subset. The new option
admits unannotated FLOAT/DOUBLE, DATE on INT32, UTC-adjusted TIMESTAMP_MICROS on
INT64, and exactly DECIMAL(10,5) stored as fixed-five-byte big-endian signed
values or the original Parquet-log INT64 little-endian signed values, alongside
existing scalars.
It does not add INT8/INT16, INT96, other timestamp units/local timestamps,
other decimal widths/parameters, casts or source metadata normalization.

The separate `PhysicalLimits::hudi_v6_cow()` metadata profile raises only footer
input, one binary/text value and aggregate binary bytes to 512 KiB. The exact
inventory has 20 large footers (maximum 438,774 bytes), including a 431,380-byte
`org.apache.hudi.bloomfilter` value; it stays opaque known text. All depth/count/
row/work and 64 MiB joint limits are unchanged. Borrowed/owned callers must pass
both named Hudi limits and options. A narrowed caller limit is never upgraded.
The named range path selects those decoder limits only for the Hudi option;
default and GZIP-only ranges retain their original metadata profile. Neutral
`preflight_footer` always retains 256 KiB/64 KiB/256 KiB and rejects wider policy.
Known-text UTF-8 checking is one bounded atomic call of at most 512 KiB in this
Hudi profile, following prepaid/checkpointed byte traversal. Metadata constructor
work/storage uses the same actual `FooterStats` terms, including all KV bytes
and constructor overlap; the larger cap is not an unpriced allocation margin.

Every PLAIN/dictionary decimal entry is interpreted in its actual physical
representation (signed big-endian fixed5 or signed little-endian INT64) and
checked within -9,999,999,999 through 9,999,999,999 before Arrow, including
unused dictionary entries. Ordinary INT64 remains an unrestricted integer;
only exact original Decimal precision10/scale5 selects the INT64 decimal walk.
Default/GZIP-only, main flat-owned and schema-only scalar admission do not gain
Decimal support. The full originally paid schema uses the same locked
parquet_to_arrow_schema(None) conversion, which maps the real INT64 Decimal
annotation to Decimal128(10,5); no cast, schema hint or virtual value is used.
Float/double and logical scalar physical widths are exact; their valid bit patterns are retained. The existing paid scan/Arrow
allowances cover the fixed-width expansion; no new unbounded decoder is called.

The INT64 decimal check adds no retained fields or allocation. Existing Arrow
allowance is exactly 64 KiB + 512*values + 8*expandedBinary + 8*dictionaryBytes
+ 64*dictionaryValues + 4096*shapeNodes + 32*shapeNameBytes, plus the original
metadata allowance before constructor entry. Decimal output still uses 16-byte
values inside that existing 512-per-value and 64-per-dictionary-entry envelope;
new input width 8 is counted by the same decoded/dictionary byte terms. No
working cap, new quote, codec or data/source allowance is introduced. New
INT64 decimal precision/extent/work/cancel/unused-dictionary/schema-mode tests
remain UNRUN pending the exact helper/native source qualification.

The additional collection forms are the legacy repeated group named `array`
whose direct scalar fields form List<Struct>, the standard three-level LIST
(`list` repeated wrapper and a required/optional `element` direct-scalar Struct)
observed in the original v6 Parquet log body, and canonical UTF-8 required Map
keys with an optional/required direct-scalar Struct value. Default/GZIP-only
options still reject the added Struct element form. Nullable `element` presence
uses the same per-entry StructSpan reduction as Map values; a null element is
not an empty container or a present Struct with null fields. One repeated ancestor
remains the maximum. Projection of these repeated subtrees is complete. Sibling
entry counts, repetition and container-definition clamps must agree. Optional
Struct presence inside a repeated collection is checked per entry; optional
Struct presence above repetition retains the root-row reduction. Null/empty
containers, null Struct values and null scalar fields remain distinct.

The canonical Struct-element addition uses existing dynamically counted
`StructSpan`/`RepeatedSpan` slots in both the allocation-free estimate and the
paid build pass. No projection layout, global cap, codec, source or provider
statistics changed. Its new real-log/trusted-reader, null/empty/element/field,
complete projection, malformed topology and sibling-trace tests remain UNRUN
until the matching new helper/native cohort is actually executed.

The option reaches full metadata topology admission before selection. An
allocation-free complete-schema walk rejects unsupported scalar/type/collection
forms before any Arrow schema or reader handoff, so selecting id cannot bypass
an unadmitted other column. The schema planning seam shares this same walk
without allocating a temporary all-leaf index vector. Checked Page scans still
validate all selected payloads/traces before the published Arrow handoff.

[The complete fixture record](checks/hudi_v6/README.md) binds all 23 full Parquet
members/8,858,682 bytes in the seven inventoried official v6 COW ZIPs. Its light
source/hash verifier passes. Added Rust source tests cover every full member
against the locked trusted reader, default/gzip-only refusals, exact/one-less
work, zero-heap shape measurement, malformed decimal extents/precision,
unused dictionary entries, complete projections and contradictory sibling
traces. These new Rust tests and the implementation are **not yet compiled or
executed**. Matching feature/compiler/original P/W, source fences, schema
identity/evolution/partition policy, native Preview/Query and semantic snapshot
acceptance remain separate; this codec/type option grants none of them.

### Originally paid Arrow schema

`PreparedParquet`, `OwnedPreparedParquet` and `RangePreparedParquet` expose
`owned_arrow_schema(control)`. The caller supplies its current original planning
control before any Arrow constructor. The method reuses the full checked shape
walk, quotes source-derived constructor overlap and the two returned Arc
allocations, and reserves that allowance before conversion. Embedded Arrow hints,
file key/value metadata and virtual columns do not direct this conversion.
Range preparation already captured the checked footer; schema construction
performs no additional source I/O. Empty physical schemas refuse.

The returned `Arc<OwnedArrowSchema<P>>` contains the SchemaRef followed by the
same original permit. It retains no prepared metadata, source, Session, Task or
runtime. The caller can erase that same Arc into Query's canonical value owner
without another wrapper or payment. A bare SchemaRef extracted from it requires
its covering owner through its last alias. This API does not attach W to raw
buffers or make generic permits into Query P; the concrete caller must supply
the original, value-only planning permit and qualify its actual cohort.

This constructor and the explicit v6 subset above are prepared source. Their
new Rust tests, requested-Layout checks and strict gates remain unrun at this
checkpoint. They establish no application Hudi Preview/SQL or native acceptance.

### Physical ceilings and ownership

Every field may be narrowed. Individual axis ceilings do not promise their
cross-product fits: construction/read scopes must also fit one joint working
ceiling before allocation. The inherited footer ceilings above remain in force.

| Axis | Shipped ceiling |
| --- | --- |
| Immutable member / footer body | 8 MiB / 256 KiB |
| Schema nodes / logical depth (root zero) / leaves | 2048 / 32 / 512 |
| Schema name / aggregate leaf path bytes / components | 1024 B / 4 MiB / 16384 |
| Root rows / Row Groups / all declared column values | 16384 / 32 / 262144 |
| Selected physical levels across all Row Groups | 262144 |
| Selected Pages / header bytes | 4096 / 64 KiB |
| One stored or decoded Page payload | 2 MiB |
| Dictionary entries / dictionary bytes | 16384 / 8 MiB |
| One scalar / expanded binary bytes | 64 KiB / 32 MiB |
| Aggregate decoded bytes, including Page headers | 32 MiB |
| Physical values per repeated row / batch rows | 4096 / 256 |
| Charged work per preparation or visit | 64 Mi steps |
| Joint helper working reservation | 64 MiB |

The source buffer belongs to the caller and is counted once by its capture
ledger. Preparation reserves capture and metadata construction before creating
them. Its two footer passes, semantic loops, bounded constructor and final
verification share a cumulative work policy. Each footer pass is clamped to
the remaining work before it runs. Visits likewise keep one cumulative work
account across projection, all selected chunks/Row Groups and Arrow units.

Visits reserve projection/Page plans and scanning storage before collecting
them. After payload preflight observes actual dictionary expansion, another
Arrow permit precedes FieldLevels, selection-view metadata, decoders and batches.
Held metadata, scanning and Arrow permits fit the single working ceiling.
Actual owned capacities are checked against those prior allowances. Each Row
Group drains before the next; Page/decoded/dictionary/expansion/work totals
remain cumulative across the file.

The visitor receives the borrowed RecordBatch and the current mutable control.
It can checkpoint and reserve semantic copies while the helper permits remain
live. The visitor is trusted application code: semantic copies use the same ledger,
and any retained Arrow buffer clones need a covering permit. A borrowed
RecordBatch does not prevent Arc cloning. Helper reservations cover no arbitrary
caller allocations. The read-stat peak is the conservative held metadata/read
policy; already-drained preparation scratch, caller copies, allocator internals
and RSS are separate. This borrowed visitor keeps its existing one-working-batch
allowance, constructor order and checkpoint behavior.

### Owned captured-source reader (P4b excluded proof)

The same `physical` feature exposes `prepare_owned`, `OwnedPreparedParquet::reader`
and `OwnedBatches`. Preparation accepts an already captured immutable
`Arc<[u8]>`, a caller-supplied `source_owner`, the same limits and the current
`PhysicalControl`. The owned preparation retains checked metadata and its
covering source owner; clones share those owners, and each `reader` starts fresh
Page/decoder state with its supplied current control. Source ownership creates
no new source authority or allocation capacity. The caller still charges the
captured source once and uses one shared ledger for overlapping scans and its
own storage. No unchecked metadata, raw async reader or serialized-reader
fallback is exposed: both reader forms share the checked Pages/RowGroups and
synchronous `try_new_with_row_groups` handoff described above.

Each yielded `OwnedPhysicalBatch` exposes a borrowed `batch()` and an exact
`first_physical_row()`. This is the global file-order row position before any
filtering: it combines the verified preceding Row Group row totals with the
current group's decoded rows. Declared Row Group ordinals, including duplicate
ordinals, never determine the position. `is_complete()` becomes true only after
all Row Groups reach verified EOF and the final file row/value totals agree;
early drop, cancellation and errors do not establish completeness. Original
control failures remain available through `into_interrupted`.

An empty physical projection refuses before Arrow rather than synthesizing rows
from footer counts. A caller serving an empty user projection, such as COUNT,
must still decode a nonempty admitted physical projection to establish row
positions; the excluded FileSource proof reads all physical leaves before its
user projection.

Before every actual Arrow batch `next`, the owned reader admits another full
checked scan/Arrow retention envelope in addition to its working batch. The
single 64 MiB helper ceiling includes checked metadata and owner storage, scan
storage, current Arrow work, the lease account and all outstanding output leases
from that scan. Retaining batches can therefore refuse the next constructor
before allocation. Ownership/control Arc storage is also reserved before its
construction. Per-Row-Group working state drains normally; retained output
leases continue to participate when a later Row Group opens. The caller's
shared ledger additionally covers source storage and concurrent scans.

`into_parts()` explicitly returns `(RecordBatch, first_physical_row,
PhysicalBatchLease)`. The lease keeps its covering permits, checked source and
metadata owners alive. A caller extracting the bare batch must retain that
separate lease until the actual returned arrays and every downstream buffer
clone have quiesced, including after producer or stream EOF. With SDK
`blocking_batch_source`, its opaque `SourceWorkingOwner` can be passed as the
covering source owner: it retains the same prior Query memory-pool charge;
cloning it grants no extra allowance. Keep leases in the current Query owner,
never an Inspection Session, and admit lease containers and caller adaptations
separately. Producer drain proves the reader stopped; it does not prove
consumers released their arrays.

This remains the finite profile above: at most 8 MiB per captured member and
16384 physical rows, with the same pinned type/codec subset and 256-row batch
ceiling. The independent deltalake-core `checks/` FileSource proof exercises
this route outside the application dependency graph. Application Delta rows,
production descriptor-backed ranges, broader data profiles and large-table
support remain later admission/integration gates in [the migration ledger](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md).

### Borrowed checked footer evidence (source candidate, uncompiled/unrun)

`RangePreparedParquet::footer_evidence()` borrows the SAME already checked
metadata, immutable length and footer-body geometry. It performs no source
callback/read, checkpoint, reservation, schema constructor, owner clone or heap
allocation. The returned `FooterEvidence`, `FooterSchemaNode`, `FooterRowGroup`
and `FooterColumn` have private fields and hold only borrows/scalars. Every
nested name, path component and logical annotation remains tied to the prepared
owner, whose original metadata/source permits remain live. Caller copies and
encoded presentation still require their own prior payment and current checks.

The view gives physical schema names/IDs/repetition/type/annotations and local
Row Group/Column Chunk declarations, with optional ordinals and offsets kept
optional. Out-of-range local indices return `None`; an index is not an opaque
member identity or a way to bind another source. Schema annotations are the
published checked representation (a converted annotation can be derived from a
logical one), not reconstructed raw Thrift field presence/order. The encoding
iterator exposes the published fixed-bitmask set, not original list order or
duplicates. The Row Group compressed-size sum is derived from chunk declarations;
all row/value/size declarations remain separate from observed decode/I/O counts
and table-logical rows. ColumnMetaData's deprecated offset is labelled with its
historical ambiguity, never promoted to a Page boundary or a read capability.

Encoding, column and size statistics were deliberately skipped by the existing
constructor. `FooterStatisticsCoverage::NotCaptured` therefore never means the
original source lacked statistics. Page headers/indexes/extents, full raw fields,
Bytes and physical Preview are not added here. This is a first footer interface
for P7-B, not the complete table-member inspection path, Session/grant/Required
binding or plugin/native acceptance. No default/physical feature, dependency,
metadata constructor, admitted profile, source or allocation bound changes.
New tests use real two-Row-Group/two-column writer files with statistics and
field IDs/optional repetition, empty files, zero-allocation/control/I/O checks,
local index isolation and the original last owner. They are written but UNRUN;
both ordinary helper feature modes and affected/native gates remain pending.

### Explicit flat Row Group output ownership (source candidate)

`RangePreparedParquet::reader_flat_owned` selects an additional owned-output
mode; `reader` and captured/borrowed defaults keep their prior behavior. It
admits only selected root Boolean, Int32, Int64, Float64, Utf8 and Binary fields on
64-bit macOS; other platforms explicitly refuse this additional mode. Nested
shapes refuse before Arrow construction. The source, framing, selected Pages,
levels, codecs, metadata, batch-row, work and 64 MiB joint ceilings are unchanged.
Plain unannotated Parquet DOUBLE is admitted only through this explicitly
selected profile. It shares the existing exact eight-byte PLAIN preflight and
dictionary/level/codec checks and the same published Parquet Float64 decoder;
all Float64 bit patterns remain source values. No virtual/empty projection is manufactured.

The decoder keeps its existing full working reservations. Before the first
Arrow batch `next` in a real Row Group, another original reservation covers one
complete aggregate of controlled output copies, concrete array/Vec/buffer/Arc
requests and 64-byte bitmap rounding. It also retains a whole scan/Arrow
schema/checked-owner envelope once for that group. One private group owner is
shared by the reader and all emitted batch leases. Outstanding group owners
count toward the same joint ceiling when later groups open. EOF, cancel, errors
or producer drain do not refund an owner while any output lease remains.

Only these six checked flat scalar types are copied, without changing any visible
value, null, type or source-order position. An accepted batch must have exactly
`min(requested_batch_rows, group_rows_remaining)` rows; unexpected short units
refuse before a copy, so the admitted number of copies is `ceil(group_rows /
batch_rows)`. Every copy is covered before builders or payload allocation.
[The explicit source ledger](FLAT_OWNED_LAYOUT.md) records the published Arrow59.3 and pinned Rust1.98.1
requests; this is an accounted requested-Layout bound, not allocator metadata
or RSS. Extra copying work shares the existing cumulative work ceiling and
cooperative checkpoints. Native P/W, actual ordinary Query/default-settings,
source/Task authority and final format acceptance still require caller-specific
qualification. The new mode and its unit tests are unexecuted source candidates.

The `into_parts` obligation is unchanged: callers extracting a bare batch hold
its covering lease until every returned schema/array/buffer clone or slice has quiesced. This
mode neither attaches leases to arbitrary caller aliases nor grants a source.

### Explicit complete-column ranges

[ADR-0197](../../docs/decisions/0197-admit-explicit-checked-column-range-source-profile.md)
selects a separate named source profile under the same `physical` feature.
`prepare_ranges(source, source_owner, RangeLimits::bounded_columns(), control)`
returns opaque `RangePreparedParquet`; `reader` creates fresh `RangeBatches`.
`ExactRangeSource` is a trusted synchronous adapter over one immutable member.
It supplies cached exact `length()` and only the complete interval requested by
`read_exact(purpose, range, scratch_bytes, current_control)`. Framing/footer and
column purposes are explicit; there is no filename inference or raw-reader fallback.

| Source axis | Ceiling |
| --- | --- |
| File extent | 64 GiB |
| One callback request | 64 KiB |
| One complete raw column | 8 MiB |
| Callback buffer/control/scratch | Request bytes + 4096 B, at most 68 KiB |
| Cumulative requested bytes / calls | 32 MiB / 1024 |

There is no `Default` range profile; each source limit can only narrow. Range
preparation fixes the existing `PhysicalLimits` defaults. It does not change
`max_file_bytes` or broaden footer/schema/row/value/work/Page/codec/decoded/batch/
64 MiB decoder bounds. A large extent alone admits no large row count or broad
codec. The initial profile still requires a complete selected chunk to fit 8 MiB.

Exact leading magic, trailer and bounded footer precede the same metadata
constructor. Each complete selected chunk is captured by bounded requests in
one compact raw buffer at its absolute u64 origin, without allocating holes or
rewriting offsets. The raw footer remains accounted during metadata construction;
raw column storage and callback scratch overlap checked Pages under the same
joint working fence before Arrow. Actual returned Bytes and their control/scratch
must be prepaid by the callback through that supplied current control. All
Bytes clones retain the original permit; the adapter keeps no hidden returned
alias and creates no new capacity on clone. It must avoid a strong back-reference
to a Query scope retaining output leases. The shared meter's native lock storage
is prepaid with its owner and initialized before that owner is published.

`RangePhysicalBatch::into_parts()` returns the batch, verified global physical
row base and explicit `RangeBatchLease`. As for owned batches, retain the lease
until every corresponding output array/buffer alias dies, including after
producer/iterator EOF. Borrowed, captured-owned and range readers share the
checked Page/RowGroups/Arrow implementation. Empty physical projections still
refuse; whole-file completeness requires real validated EOF.

`RangeIoStats` is cumulative across preparation, fresh readers and prepared
clones. It records admitted requests/requested bytes and actual successfully
returned callback Bytes, with separate framing/footer and column request counts.
Requests are charged before each handoff, including a failing callback or bad
response; every returned length is counted before a wrong-length refusal. An
error returning no Bytes proves no partial syscall delivery. This is callback
evidence, not parsing consumption, pruning, avoided I/O, RSS or native FD proof.
The application adapter must provide its own actual delivered-I/O settlement,
classified Query limits, current-pool funding and final revision/drain fences.

The independent official-Delta caller selects Captured or Ranges explicitly,
using preallocated immutable finite fixture input and the same actual Query
reservation/producer/adaptation loop. Its range callbacks make real bounded
copies; it does not establish descriptor-backed application authority. Delta
remains metadata-only in the app. Production funding, complete metadata/DV
admission, source closure and native Preview/SQL remain required.
The [scoped range acceptance](../../docs/research/checked-column-ranges-proof-20261023.md)
records source-bound109/28 and actual provider60/31 tests, the discovered native
lock allocation/fix, unchanged captured8MiB boundaries and affected native smoke.

Scanner checkpoints use charged steps or bounded byte quanta. Snappy, published
metadata/schema construction and an Arrow batch are bounded atomic units with
checks before/after. No hard mid-codec/mid-Arrow interrupt or syscall-latency
guarantee is claimed. Deadline/cancellation errors never become unsupported
features or successful partial reads.

PhysicalReadStats gives observed rows/batches/Page/level/byte counts. Reads are
of captured memory, not new filesystem delivery. Charged work means policy
units, not measured CPU instructions; reservation bounds do not mean RSS.

### Explicit flat signed-INT8 range reader

[ADR-0223](../../docs/decisions/0223-admit-explicit-flat-signed-int8-range-reading.md)
selects the source-neutral named range method
`reader_with_flat_signed_int8(selected, batch_rows, control)`. It uses the same
arguments, current control and return/lease types as `reader`, adding no public
policy enum or Boolean. `prepare_ranges`, ordinary `reader`, borrowed visits and
captured-owned readers keep their original scalar policy. The named method is a
checked helper choice, not Paimon PK or native row adoption.

The named method adds only a flat selected INT32 leaf with logical
`INTEGER(8,true)`, yielding Arrow Int8. A leaf path must have one component;
nested INT8, unsigned8, signed16 and legacy-only `INT_8` remain refused before
column delivery/Arrow. Existing nested shapes for the original scalar types
are unchanged. Tests inspect actual logical-only, matching dual and legacy-only
footer bytes: pinned Parquet 59.3 preserves a legacy-only logical absence,
while a logical annotation can populate its matching converted annotation.
Conflicting annotations and a wrong physical type still fail footer preflight.

Wire values and dictionary entries remain **four-byte signed INT32**. Before
Arrow construction, the original checked PLAIN walker validates every value
in `[-128,127]`, including dictionary entries that no Data Page references.
This walk allocates no value storage, charges one additional work step per
validated value and preserves typed cancellation. Arrow's pinned unchecked
Int32-to-Int8 narrowing cannot substitute for this prior check. Its Int32 input
and Int8 output can overlap; the existing conservative scan/Arrow/output-lease
quotes and every numerical ceiling remain unchanged. Projection storage uses
its actual `ScalarLayout`/leaf size. Last buffer aliases still require their
separate original range lease after producer drop.

Public-method tests include all eight unchanged official PK Parquets and14 physical
rows from the independent Java oracle, literal scalar extrema, raw hostile
PLAIN and unused dictionary values, actual wire annotation controls,
original-reader refusals, every observed cancellation checkpoint, exact and
one-less retained-output admission, last ScalarBuffer alias and an independent
requested-Layout peak with retained cross-Row-Group outputs. The earlier private prototype record
(`/tmp/prisena-paimon-p5-int8-validation-20261026/summary.json`, SHA-256
`065bff5d68d48accbc1eca99b0312d23cd1976eb4a51029c8be987808955d74f`)
is predecessor evidence; public method verification is separately source-bound.
These are helper source-unit proofs; they grant no native source authority, SDK P/W total,
66-column PK mapping, merge/DV/evolution semantics or application acceptance.

The explicit Hudi physical options and this scalar scan policy remain separate.
Hudi ordinary readers and complete schema validation select the original scalar
policy; Hudi options do not implicitly enable signed INT8. Both use the same
checked Page/payload walkers and actual scalar/leaf Layout quotes. The Hudi
canonical List/Struct and Map/Struct forms and fixed5/INT64 decimal checks retain
their explicit option and original precision/level/lease requirements.

### Closed-consumer schema-only preparation (unqualified implementation)

`RangePreparedParquet::schema_only` reserves the original supplied control
before the published Arrow schema constructor, descriptor clone and owner
allocation. Its source quote itemizes the flat Parquet FieldLevels/SchemaBuilder
transient shapes, typed Arrow fields/schema/descriptor Arcs, field names and
field-ID strings/maps. The initial profile admits only the same checked flat
scalar types and refuses embedded Arrow hints. A zero-Row-Group file receives
its real schema but produces no invented RecordBatch or row count.

`reader_with_schema` requires the exact prepared member. Its loader holds the
original schema product and adds its prior reservation to every existing
64 MiB joint helper fence. The ordinary range/captured readers contribute zero
and keep their existing profile. A closed consumer can transfer the original
owner without a second allocation, must drop all internal Schema/Field/DataType
aliases before that owner, and publishes only its same-root separately-paid
expected schema. Arbitrary bare Arrow schema clones do not automatically carry
a permit. Every buffer output retains its separate physical lease. New source
unit tests cover empty files, q/q−1, field-ID/max-width allocator requests,
member mismatch, consumer/Field-alias lifetime, hint/nested refusals and the
joint fence. This changed source has not compiled/run and grants no native table
rows, whole P/W quote or factory activation.

The explicit peers `schema_only_flat_owned_bytes`, `schema_only_flat_owned`
and `reader_with_schema_flat_owned` select the same flat copied-output profile,
including unannotated DOUBLE, before any Arrow schema constructor. Generic
`schema_only`, `schema_only_bytes` and `reader_with_schema` preserve their
previous scalar profile. Each schema product privately records its selected
profile; both schema-reader entry points reject a token from the other profile
in addition to requiring the original prepared-member Arc. Equal schema values
do not establish either identity. The extra private marker is included in the
existing concrete `Owner` Layout quote. New Float64 source tests cover source/
profile mismatch, nulls, exact NaN payloads, infinities and signed zero across
real Pages, dictionary/Snappy and PLAIN/uncompressed groups, multiple batches,
copy-only allocation requests, q/q−1 and final aliases. These additions are
written source tests, not executed or native acceptance.

### Neutral flat buffer forwarding (unqualified implementation)

`RangePhysicalBatch::forward` uses the six scalar reconstruction functions
from the fixed Delta source candidate, without Delta file-ID/schema/provider
policy. The supplied current control pays typed new buffer/array/Bytes/Arc/Vec
headers before construction. Original payload bytes are not copied; each data,
offset and validity buffer independently owns the actual original batch/lease
and this forwarding permit. Arrays, ArrayData, Buffers and slices can therefore
outlive the reader without losing those same charges. Schema ownership remains
the closed consumer's separate original-P obligation. This utility is a caller
adaptation on the same ledger, not a broader decoder profile or whole W bound.

The optional physical graph adds only the already-locked exact
`arrow-buffer =59.3.0` direct edge with default features disabled; no pool feature
is requested. The internal Arrow Bytes source upper covers the selected feature
union and native mutex term, without invoking a user pool. Only the selected
64-bit macOS source profile is admitted. New tests cover all six types,
zero-copy pointers/offsets/nulls/sliced aliases, q−1 zero new allocations and
positive new-header requests. These additions have not compiled/run. Actual
locked resolution and both feature-mode/native/combined gates remain required.

### Physical verification

Independent hostile payloads and trusted V1/V2 writer fixtures exercise plain/
dictionary, Snappy/uncompressed, optional Struct and null/empty Map/List values.
Real individually valid columns with contradictory Map/Struct levels refuse
before a test-only Arrow handoff sentinel. Three immutable P1 checkpoint/sidecar
fixtures (13/5/7 rows) match the published reader row by row; only these trusted
bytes reach that reference constructor.

Tests cancel at every observed checkpoint, preserve visitor/shared-ledger
failures, drain permits and check cumulative cross-Row-Group caps. A test-only
System allocator counts requested Layout sizes, conservatively overlapping
old/new realloc blocks. New owners drain inside the measured closure; this is
tested synchronous allocation accounting, not process memory. Stress cases
include a small dictionary input expanding to 2 MiB of text and 512 flat
dictionary columns whose decoders each have fixed internal storage. Owned
reader cases cover global row positions across duplicate-ordinal Row Groups,
fresh scans, retained batches across advancement and reader drop, original
cancellation/reservation failures, refusal before constructors, joint retention
limits and an independent allocator peak with retained cross-group batches.
These helper checks do not establish full excluded-harness or native table-row
acceptance.

Run both isolated feature modes. Native Delta enables physical in workspace
checks; the helper default API must also be tested without that caller.

~~~sh
cargo test -p prisena-parquet-admission --locked --no-default-features
cargo clippy -p prisena-parquet-admission --all-targets --locked --no-default-features -- -D warnings
cargo test -p prisena-parquet-admission --locked --features physical
cargo clippy -p prisena-parquet-admission --all-targets --locked --features physical -- -D warnings
~~~


`RangePreparedParquet::physical_row_allocation_bound` borrows an optional scalar
ceiling from already checked footer row counts and explicit group ordinals.
It performs no data read or decoding and grants no constructor/row authority.
Callers that use it to reject an excessive allocation must separately reconcile
actual complete traversal/EOF counters. New source-only geometry tests and the
Delta DV caller remain unrun; both isolated feature modes above remain required.


The source-only `RangePreparedParquet::read_metadata_flat_owned` adds a metadata-only owning view for a source-audited closed consumer of the official `ArrowReaderMetadata`. It uses `try_new` on the **same already checked metadata Arc**, with `skip_arrow_metadata(true)`, never `load`, a second footer parse or a source/data reader. It retains the original preparation/source owner and a prior reservation; clones share that same owner. `metadata()` only borrows the actual reader metadata. A caller cloning raw reader/schema/Field aliases must keep an owning view through their actual last Drop and must not publish naked file schemas. No generic automatic Arrow alias ownership or row/source grant is implied.

The allocation-free profile is the existing explicit flat-owned schema profile (including plain DOUBLE), with the same nonempty flat/leaves/logical/repetition and embedded `ARROW:schema` refusals. The quote shares only the true schema-construction request families with `schema_only`; it separately prices the new owner and root ParquetField Arc using the existing complete-source upper. Old schema-only Owner/descriptor clone fees are neither borrowed nor changed. Original metadata/tree remains paid by preparation. No dependency, source patch, policy ceiling or new account is added.

Seven meaningful unit functions are written but **UNCOMPILED/UNRUN**: zero-read same-metadata/owner and explicit last alias, actual original q/q−1, checkpoints before/after reservation and after constructor/owner rollback, actual field-ID/maximum-width constructor requests, hint/nested/logical refusal, joint/work limits, and plain-DOUBLE versus unchanged legacy profile. Syntax/application/source bindings do not qualify compiler ABI, allocator/runtime or native use; run both feature modes and the affected source/native consumer gates after integration.


### Combined explicit decoder and flat-output selections

The Hudi/GZIP decoder options remain attached to the same prepared member when
selecting the independent flat-owned or schema-only reader strategy. The latter
still requires its admitted direct root scalar fields, original schema-product
profile and exact prepared-member identity. Choosing flat output alone does not
opt into GZIP or the Hudi type/collection profile; default and GZIP-only readers
keep their existing scalar/collection refusals. Both projection passes and all
range loaders receive those same explicit decoder options. The Hudi value-only
`OwnedArrowSchema` and the closed-consumer `PhysicalSchema`/read-metadata owners
remain separate public ownership contracts, with their original reservations.

A new source test combines real GZIP Pages with flat-owned and both matching
schema-reader paths, including the unchanged default GZIP refusal and last
prepared-source owner. The default-profile schema constructor quote test uses
a canonical UTF-8 Map value, matching the existing admitted string Map subset;
its former INT64 value was refused during preparation before the quote probe.
These merge adaptations and the new regression are UNCOMPILED/UNRUN here. The
prior f272 component failure remains recorded; it is not relabelled as a passing
quote measurement. Both feature modes, strict checks and affected caller gates
remain required on this combined source.

## Optional flattened-schema geometry preflight

The additive `metadata-admission` feature exposes `preflight_footer_schema`.
It runs the same bounded Compact walker with a fixed33-frame, zero-heap tracker
for flattened schema geometry. It requires exactly one complete message tree,
coherent child sums, no orphans, valid non-root repetition and physical-node
shape, and at most32 non-root path levels. Returned counts include nodes,
leaves, child slots, UTF-8 name bytes and the repeated component/name totals of
leaf descriptor paths. The root name is excluded from descriptor paths.

The default protocol and existing physical entry points retain schema=None;
this feature does not change their admission or raise any neutral ceiling.
In particular Compact wire depth is not semantic schema depth. This extra
geometry pass still grants **no** materializer, statistics, Arrow, source or row
authority. A composing caller needs the complete selected constructor allocation
profile and original prior payment before using these counts. The Parquet leaf's
[in-progress capture hooks](../prisena-parquet/README.md) keep that remaining
boundary explicit.


`preflight_footer_allocations` additionally emits the selected default-options,
unencrypted/no-external-file constructor counts: File KV/text (separate from
skipped column KV), created-by, row-group schema-leaf capacity, sorting/orders,
histograms, Geo and conservative per-occurrence ByteArray statistics capacity.
Unknown/crypto/external-file profiles, duplicate fields and incoherent columns
are refused before any decoder. These are source terms, not a materializer
permission or an actual paid account.

`preflight_footer_inspection` is a separate, explicitly selected inspection
profile. Its caller narrows the ceiling to its actual Parquet Open policy;
it does not silently inherit the smaller table declaration/input limits and
does not raise the existing neutral/physical profiles. Declared row/value
counts grant no rows. The complete source/pin/feature/error/caller price, original
prior reservations and all source/final fences remain required. The Parquet
leaf's candidate guide records the implementation and outstanding native gates.
