Current MOR integration adds a shared whole/range transport and new metadata-range
API. That refactored source and its new tests are UNCOMPILED/UNRUN here. The
original whole-framer qualification below remains bound to source `2f6cc97b`.

# Bounded format-1 log framing declarations

The thirteen unit cases pass within the integrated Hudi151 / JSON21 run
and strict all-target Clippy at `2f6cc97b`; see [the source-bound qualification](../../docs/research/hudi-mor-foundation-verification-20261027.md).
This qualifies pure framing only. H4 source/payment, payload decoding, snapshot,
Preview/Query and native acceptance remain separate.

`log_framing` is a source-neutral, nonrecursive parser over one immutable
caller-owned byte slice. It performs no I/O and creates no owned index, heap
container, String, decoder, permission, funding owner or process proof token.
All frame/header spans and text borrow the original input and retain original
byte offsets. Header order is source order, not ordinal sort order.

## Interface

- `storage_quote(input_len, limits)` checks narrow-only policy/input length
  without inspecting bytes or allocating. `requested_heap_bytes` is zero.
  `inline_frame_bytes` is informative `size_of::<Frame>()`, not an exact allocator,
  stack, RSS or original-payment proof. Input backing storage, callback/E storage,
  caller copies/collections and diagnostics remain separately funded.
  `borrowed_input_bytes` is only logical slice length; retained backing capacity
  may be larger and is not priced by that field.
- `measure(bytes, limits, checkpoint)` validates all framing through exact EOF
  and returns ordinary counts and successful logical work. The result is not
  a reusable proof/token and is not accepted as a constructor input.
- `visit(bytes, limits, checkpoint, visitor)` first performs that same complete
  validation without calling the visitor. It then checks that the SAME meter can
  afford the complete replay plus one dispatch step per frame. Insufficient
  replay work produces zero visitors. It replays the SAME grammar without
  resetting work; each callback gets one private-constructed borrowed `Frame`.

`Measurement.validation_work_steps` is single-pass parser work;
`visit_work_steps` is exactly twice that plus frame dispatch count. `work_steps`
records actual successful work for the invoked operation. Source counts describe
one input, not doubled input bytes. Checks and visitor calls can fail: original E
is moved into `Error::Interrupted` versus `Error::Visitor`, never formatted or
cloned. No later visitor or checkpoint is called after either error. Callers must
discard/unpublish any accumulated prefix on Err. Visitor work is not hidden in
the parser's work metric.

These are PER CALL/PER INPUT ceilings. They supply no cross-file table-wide
counter. A caller can conservatively debit the configured per-call work ceiling
before every attempted input, including failures, or maintain a separately paid
aggregate policy; it must not reset an allowance per file and call it global.
An owned consumer must admit its own array/key/text/index storage before any
constructor, retain input payment through borrowed aliases or convert to ordinary
owned ordinals/ranges, and preserve original source identity separately.

## Fixed profile and bounds

| Axis | Fixed maximum; each limit may only narrow, including zero |
| --- | --- |
| Input bytes | 8 MiB |
| Frames / content spans | 128 / 128 |
| Entries in one header / aggregate entries | 9 / 1,024 |
| One serialized header / aggregate serialized headers | 64 KiB / 128 KiB |
| Individual UTF-8 header value | 32 KiB |
| Aggregate disjoint opaque content-span bytes | 8 MiB, additionally inside input |
| Grammar depth | Frame 1 / metadata map 2 / header entry 3; no recursion |
| Logical work | 4 Mi steps, shared by both visit passes |
| Footer entries | Exactly 0, a fixed supported profile rather than a wider limit |
| Decoded record spans / semantic nesting | None; payload records/nesting are opaque |

Work charges every fixed-width field/magic read by bytes+one, every serialized
header value by bytes+one, one opaque-content skip and one visitor dispatch per
frame. A charge is admitted before the work, with checkpoints in at most 1,024-
unit quanta. UTF-8 validation follows byte-work precharge/checkpoints as one
bounded atomic std operation of at most 32 KiB. This is not a hard interrupt in
std, a codec, a visitor or a whole-process CPU/RSS bound. Opaque content bytes
are not decoded/scanned and do not masquerade as decoded-work observations.

The enclosing wire is exact `#HUDI#`, big-endian L:u64, format:u32, type:u32,
header count/ordinal/value-length fields:u32, content-length:u64, opaque content,
footer count 0:u32 and reverse:u64. With H/F including their count fields,
`L = 24+H+C+F`, physical extent=`14+L`, reverse=`L+6`. Checked arithmetic, header
lengths/UTF-8/duplicates, content extent, reverse and exact block end/EOF are
required. A partial magic or any trailing junk fails; there is no resynchronizing
recovery, partial-tail acceptance, padding or host-endian interpretation.

Only outer format 1 is supported. Known block ordinals 0–6, including the declared
`Corrupted` (2) type, are carried as declarations. Header keys 0–8 are likewise known
declarations; later-table keys 7/8 do not admit those table semantics. Unknown
ordinals refuse. Any nonempty footer refuses immediately from its count, so
duplicate/unknown/invalid-UTF8 footer entries are not silently skipped or parsed
as header entries. Missing instant/schema, malformed timestamp/JSON declarations,
content versions, Avro/Parquet/Delete/CDC/HFile validity, completion, rollback,
compaction, winner selection and table/snapshot membership are all future
semantic-layer work. Empty bytes have zero framing occurrences, not an empty
table proof. Valid UTF-8 control characters remain original text; UI rendering
needs its own bounded representation.

## Source and fixtures

Wire references are immutable Java 0.14.1 commit
`5b0d67bc79852b16eb8de12e74c8087abba13bb3` and Rust
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba`:

- [Java writer lengths/reverse](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/HoodieLogFormatWriter.java#L152-L214)
- [Java header/footer ordinals](https://github.com/apache/hudi/blob/5b0d67bc79852b16eb8de12e74c8087abba13bb3/hudi-common/src/main/java/org/apache/hudi/common/table/log/block/HoodieLogBlock.java#L167-L180)
- [Rust enum vocabulary](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/log_block.rs#L75-L203)
- [Rust framing reader](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/log_file/reader.rs#L157-L435)

The test-only fixtures are eleven exact original log members, 75,653 bytes, from
eight bound official v6 ZIPs. Test copies use the `.hudi-log` suffix; their
original member names remain exact in the manifest. No complete Parquet dataset,
V1 adapter/fixture,
generated fake OCF or ordinary fixture constructor is introduced. The manifest
binds each original ZIP/member hash, length, source identity and research framing
observation. The preparation tool verifies a bounded snapshot before ZipFile,
copies only those exact members and verifies the complete local eleven-file
inventory. It performs no production log parse or datum/row decoding.

The tests reuse the ONE existing Hudi requested-Layout allocator. They cover
literal Java-wire lengths/spans, borrowed Unicode/control text, all known
ordinals as declarations, damaged-last-frame zero-output, every truncation,
overflow/reverse/content extents, duplicate/unknown/header UTF-8/footer refusal,
exact/one-less axes and replay preadmission, fixed aggregate maxima across
frames, every reached checkpoint prefix, every visitor-error prefix and original
owned E identity. A zero-heap quote has no meaningful heap quote-minus-one case;
bytes/count/depth/work one-less cases are present. Failure-at-first-allocation
must see zero requests, rather than invent a reservation. All thirteen Rust
cases passed in the source-bound leaf run linked above.

## Metadata-range framing (unqualified source candidate)

The additive `log_framing::ranges` uses the same private wire core through a
second closed transport. It reads original prefix/header/trailer bytes through
bounded exact read-at callbacks and skips opaque content by checked lengths.
It returns owned actual metadata plus original file/content/header spans, never
a whole Frame, sparse bytes, payload/schema/row proof or funding/source token.
Independent prior Layout quote covers the two own Vecs only; the SAME original
caller P must additionally cover SDK read/error/control overlap and all retained
metadata capacities. No new SDK account/Task/Job constructor or authority exists.

One Usage spans all attempted members, including failures:64 files,16MiB cached
extents,128 attempted frames,1024 charged header entries,128KiB charged header
wire bytes,16MiB declared content extents,4096 exact callbacks,136448 requested
metadata bytes and4Mi logical work, all narrow-only. Successful exact callback
bytes are counted separately. Err or unwind records unknown partial delivery;
original SDK source accounts retain actual delivered/syscall facts. No error-
prefix getter or zero-delivery inference is introduced. Any Err aborts the
entire collected attempt. A callback must read the same immutable held member
using current original P/Job/activity and return original E on failure.

The existing11 immutable fixtures and single requested_layout allocator are
reused by13 new UNCOMPILED/UNRUN range tests. Their memory source refuses any
known body-range read and compares original whole-framer metadata. Target09
requires14 callbacks/2985 bytes; schema2906B is original[59,2965), content8883B
[2973,11856) is unread. Body-only mutation leaves metadata identical, explicitly
showing that metadata framing is not checked Parquet, data or snapshot evidence.
The old13 whole cases are unchanged but must run again against this factored
source to prove original zero-heap/work/error semantics. Full W body/profile/
checked rows and source/alias/final/account-zero native gates remain separate.
