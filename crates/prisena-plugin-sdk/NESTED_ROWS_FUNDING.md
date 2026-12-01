# Nested Rows encoder source invoice

The new invoice has actual component test/strict results below; it grants no
new source, P, account, result issuer, or pool capability. The existing encoder
and nominal LiveRead result receiver remain authoritative. The old flat invoice is unchanged.

The new SDK module accepts the finite Hudi Arrow vocabulary: Boolean, Int32,
Int64, Float32, Float64, Date32, Timestamp(Microsecond, optional timezone),
Decimal128(10,5), Utf8, Binary, List, Map and Struct. It rejects every other
concrete type, mismatched concrete arrays and unsupported bounds. It does not
change Hudi schema admission, evolve/cast values, or claim checked-source
admission. Bounds narrow the actual Hudi alias profile: columns512, depth8,
array nodes2048, schema nodes32768, buffers8192, aggregate elements262144,
visible buffer256KiB, visible aggregate buffers32MiB per batch, individual
schema text4096B, schema text256KiB, metadata entries64 per map;
all quote visits share a 64Mi-step ceiling. Hidden child graphs are bounded and
priced even when a List window contains a single element. Buffer.capacity()==0
for externally-owned buffers is never interpreted as zero source payload.

## Two prior payments, same original P

1. `rows_staging_quote(capacity)` returns exactly
   `Layout::array::<RecordBatch>(capacity)` plus actual SDK
   `working_control_bytes(0)`, capacity <=100. The caller enters its first
   once-only QueryEncodingScope with the SAME original P/Task/account, reserves
   this backing before `try_reserve_exact`, checks returned capacity, and moves
   already-source-funded batches. Staging retains the original physical value
   owners. The caller checks cancellation, source/drain rules, bounded empty
   batches/work, schema identity, and cumulative <=100 rows/nonempty batches.
2. `staged_rows_frame_quote` borrows the paid schema/arrays. It does not call
   `to_data`, `slice`, Display, IPC, constructors or allocation measurements.
   It visits concrete public typed arrays and actual offsets/nulls/children,
   checking complete offset sequences and actual visible span lengths. The
   resulting encoder working total is its source-derived scratch SUM plus
   `working_control_bytes(0)`.
3. Enter a SECOND once-only QueryEncodingScope on that SAME P/Task/account;
   `encode_staged_rows_frame_with_source_funding` rechecks the borrowed graph
   and reserves all scratch before RowRetainer/header/IPC constructors. It
   delegates to `encode_rows_frame_from_iter_to_writer`; it adds no encoder or
   complete IPC/frame Vec. Both W admissions coexist with source W and compete
   in the same original pool. No grow/renew/new account/assumed256Mi grant.
4. The receiver's separately prior-paid fixed writer owns result bytes and
   alone mints the result. Staging models/arrays drop before staging payment;
   encoder temporaries finish/drop before its reserve retires. Original array
   and schema aliases require their existing covering owners through last Drop.
   These functions do not attach owners or authorize aliases on their own.

The quote's success is bounded synchronous CPU, not a Job checkpoint. The
caller checks the actual stop mechanism before and after it and drains source
execution on every exit. Unknown source errors are retained by the staging
caller before this pure module is invoked. The destination adapter normalizes
returned sink errors to simple WriteZero before Arrow can stringify an unknown
custom error; the existing encoder's externally returned privateResult/arrow is
unchanged, while the actual receiver retains its typed sticky failure. The
invoice pays neither arbitrary writer side effects nor its custom error
construction: production must use the actual fixed receiver writer (tests use
a separately preallocated nonallocating sink). It grants no I/O authority.

## Source-family derivation

Locked cohort: Arrow60.2.0, flatbuffers25.12.19, Rust/std1.98.1,
macOS64bit, default IPC V5/alignment64/no compression, no dictionaries/views/
run-end arrays, and no Arrow force_validate extra allocation feature. Version,
features, encoder or error-path changes require rederivation and these gates.
All layouts below use public concrete types, std repr(C) Arc controls and
source-derived upper products; no opaque private struct is mirrored.

| Family | Selected source and paid upper |
| --- | --- |
| Standard Vec/String | std raw_vec min_non_zero_cap, amortized doubling, Vec collect/clone: `4*max(n,min)*Layout::size`, min 8 for bytes, 4 for <=1024B elements, 1 otherwise. This sums growth requests, stronger than live peak. Exact clones and with_capacity are below that bound. Zero requests stay zero. |
| Arc/Buffer | std ArcInner repr(C): two AtomicUsize + aligned public payload. Arrow buffer Bytes is bounded by public NonNull/len plus the largest public deallocation payload (Arc<dyn Allocation>,usize) and tag. Source-layout checks reject incompatible alignment/size; payload buffer backing is separate. |
| Schema FlatBuffer | arrow-ipc convert::build_field/create_schema: <=256 fixed bytes per Field and schema/message root, <=96 per key/value pair, actual raw strings/timezone; children/vector offsets included in per-node allowance. Each field has field+type table; metadata adds a KeyValue table. This envelope exceeds generated Field vtable/object (8 fields), largest admitted scalar type (Timestamp/Decimal,2), string/vector headers and alignment. |
| Batch FlatBuffer | writer::record_batch_to_bytes: <=256 fixed root bytes plus128 per actual node. Each node adds16B FieldNode and <=3*16B Buffer descriptors; roots/vtables/vector headers fit the fixed envelope. No variadic view buffer vector. |
| FlatBuffer builder | selected Arrow uses FlatBufferBuilder::new/default (initial capacity0); grow_downwards doubles from1, with std byte Vec minimum8. The checked byte-growth sum covers requests through the derived wire upper; collapsed finished-message Vec <=wire for a schema message (a batch message is written from the builder, so it over-prices batches); field_locs bounded16 public (u32,u16) entries; written vtable offsets bounded table count. convert uses create_string, not shared-string pool. Metadata offset Vecs and child offset Vecs are separately priced; Arrow 60's ordered `Metadata` needs no key sort. |
| Schema traversal | Schema::flattened_fields / Field::fields: root collect, each singleton vec![self], Struct collect and recursive append histories, each bounded by its actual subtree node count. collect_all_dicts preallocates one private `DictionaryToEncode` {i64, ArrayData, bool} slot per flattened field even without dictionary data; it is priced from those public field layouts. |
| ArrayData | writer record_batch_to_bytes calls concrete to_data. Public Buffer/ArrayData Vec controls for the FULL child graph are priced at each possible ancestor depth; List/Map ArrayData::slice can clone the complete child tree. No borrowed graph to_data is needed to derive this price. |
| Prefix slices | RecordBatch::slice allocates ArrayRef vector; concrete slice controls use public concrete array Arc layouts. Struct recursively slices children and copies columns Vec; Map clones its entry Struct's columns. Full graph bound is charged for each possible prefix. |
| IPC payload temporaries | writer write_array_data/reencode_offsets/get_byte_array_buffers/get_list_array_buffers: actual visible validity/bool bits rounded64 + Buffer control (Arrow 60 writes a zero-length validity buffer for a node without nulls, so this over-prices it); actual visible offsets (len+1)*4 rounded64 plus controls; scalar layout allocates one public BufferSpec Vec. Offsets collect is exact-size Vec from an exact-size map iterator, covered by aligned backing. Segmented uncompressed sink borrows values instead of copying body. Raw(Buffer)/Compressed(Vec) segment slots use sum of public payload layouts + word tag, no private enum layout guess. |
| Cell truncation | prisena-query retention::truncate_cells: only top Utf8/Binary are rebuilt. Pure scan counts actual marks and post-truncation bytes (4096 Unicode characters /4096 binary bytes). Rebuilt values pay Vec growth from1024; offsets pay(len+1)*4; lazy validity bitmap aligned64; three Buffer controls, array Arc, ArrayData buffers Vec and16B reset-offset Vec. Nested values remain unchanged. |
| Retainer | actual batch count B: RetainedRows batch/byte Vec histories, per-batch four columns Vec histories (wrapper iter.clone, offer clone, truncate columns, unchanged clone), and outer mark Vec plus actual marked index Vecs. Source buffer backings remain paid by their original owners. |
| Display/header | arrow-schema datatype_display: recursively priced nested field strings, List name/metadata strings, Struct Vec<String>/join, Map field string, metadata written in its ordered-map order with no pair Vec or sort, and a List field name other than `item` escaped into one extra String (covered by the child's display bytes). Debug escaping <=6*raw UTF8 bytes; actual root Display outputs and two exact header clones; three DocumentRowsColumn Vecs; two JSON Vec growth histories, 20-digit numeric maxima, keys/punctuation, family label max8 (`temporal`). No Display during quote. |
| Scope/annotations | `rows_annotation_funding`, shared with the flat invoice. Each of the two header builds clones the scope's crumbs and copies each annotation's Strings, kept values and kept targets' pages. Each kept target's request is rebuilt entry by entry (`document_support::header_target`), so no spare map capacity is copied. A rebuilt map is priced as the larger of a BTreeMap's nodes and twice an IndexMap's final table and entry vector, which covers its growth. Validation's id and target BTreeSets charge every node as internal, at most 1+(k−1)/5 nodes. Each target request's `serde_json::to_vec` starts at 128 bytes. JSON is the window's own serialized scope and annotations. Counts, unique ids and targets, exact values and request bounds are checked before pricing, without allocating. |
| Failure | actual destination adapter bounds Arrow IO stringification to WriteZero (27B); Arrow IoError descriptor + longest retention prefix, plus bounded model subject and fixed AdapterFailure strings. CountingSink measurements cannot fail their destination. Original source errors are not transformed. |

Let B be actual nonempty staged batches, M the largest actual batch rows, and
q=bit_length(M) (0 when B=0). RowRetainer offers <=B, only one failing offer
searches, trim searches <=B, each search <=q measures. Therefore the invoice
uses schema_messages=2+B+(B+1)q, batch_messages=2B+(B+1)q,
prefix_slices=B+(B+1)q. Schema/temp cost is multiplied by schema messages;
maximum actual batch IPC/slice cost by their counts; actual retained/truncated
models and two headers are added once. All requested-allocation family sums
use checked arithmetic. A large legal product can honestly refuse the fixed
pool; no global cap increases. Actual official positive tests assert the
resulting invoice remains below512MiB rather than assuming every worst-case
combination fits.

## Executed component gates and remaining acceptance

The nine new unit cases pass with the EXISTING single SDK funding_test_alloc
observer, not a new allocator. The complete SDK library passes166/0, including
all nine cases after the source-bound FlatBuffer correction, and strict after
that fix passes. The later coherent components03 run again includes SDK166/0;
all-five-library all-target strict03 also passes. Earlier compile/test/strict
failures and pre-fix runs retain their original source-labelled records.

The actual cases assert zero-allocation quote, requested SUM/peak <=invoice,
canonical encoder byte identity and refunds; cover nested unaligned null/bool,
Map/List/Struct, F32/date/timestamp/decimal, actual official Hudi complex
base-10.parquet (original ZIP-derived member, stock reader only as test input),
Unicode/binary rebuild+byte trim, tiny List with large hidden child, recursive
metadata/Display, typed empty, exact staging+one-less encoder W refusal,
unsupported/mismatch/work caps, and destination failure. No native checked
source/worker/source admission, Some pool or last-alias-zero result is claimed.
The original Hudi fixtures are not copied, reserialized or regenerated.

2026-10-28 (table-format alignment S6d): the quote admits a window's scope and
annotations within the model's caps; an unavailable record still refuses. The
temporary validation error's subject is priced at 64 bytes, above every
subject the header can name. New cases assert a zero-allocation quote, measured
requests within the invoice, and the scope and annotations' measured addition
within their priced addition, so the rest of the invoice's margin hides no
shortfall of theirs. They also check canonical frame identity and refusal of
each fault past the caps without allocating. A target request that keeps room
for 4096 entries is copied within its price. SDK 183/0 and 185/0 with all
features; strict Clippy in both modes.

2026-11-21 (O5): the nested and flat encoders borrow the existing static
`FundingError` text on quote and reservation refusal. The shared frame writer
borrows a fixed explanation for each failed write stage. Both use the inline
static detail variant of the existing `AdapterFailure` and add zero requested
bytes to the failure family. The destination still offers Arrow the fixed
WriteZero marker and the receiver retains the original write failure. At
`14b52abb7`, all 201 SDK unit tests passed with the runtime's `developer-detail`
feature enabled. The suite exercised original payment, exact and one-byte-short
refusals, destination failure, allocation sums and peaks, and refunds.
