# Bounded ORC capture, rows and index streams

This shell-free crate inspects an ORC 0.11/0.12 file through a caller-owned
`Read + Seek` source. The caller provides source identity, revision fences,
blocking execution, cancellation/deadline checks and Session admission. A
failed capture returns no inspection. Schema metadata does not assert
nullability, decoded row values, index statistics or compression ratios.

The metadata parser uses `orc-rust =0.9.0` public protobuf definitions,
decoded with its exact Prost 0.13 cohort. It does not invoke the legacy reader,
schema converter or growing decompressor. Row decoding uses only the maintained
checked entry point under [ADR-0186](../../docs/decisions/0186-adopt-an-inventoried-checked-orc-reader.md);
the [inventoried snapshot](../../third_party/orc-rust/README.prisena.md) owns its
limits and supported Arrow type/codec mappings. Default-product inclusion and
native acceptance remain separate from these leaf APIs.

`inspect` reads the header, trailer length, PostScript, file Footer, optional
Metadata and every Stripe Footer. Stripe index/data payload is skipped. All
extent arithmetic, non-overlap, stream regions and coverage, row-count sums,
encoding columns and schema references/tree order are checked. Its source
counter includes every actual byte read, including magic and trailer. Short
reads preserve the account. Unknown protobuf fields are skipped without
allocating; malformed wire, duplicate singular fields, oversized repeated or
packed fields, invalid UTF-8 and known encryption are refused before Prost
materialization.

Default frozen Open bounds:

| Resource | Limit |
| --- | --- |
| Cumulative metadata source reads | 64 MiB |
| Cumulative decoded metadata bytes | 64 MiB |
| Cumulative conservative protobuf materialization estimate | 64 MiB, sharing the decoded allocation setting |
| Retained inspection capacity | 64 MiB |
| Stripes | 16,384 |
| Types | 4,096 |
| Streams across all stripes | 262,144 |
| Schema depth including root | 32 |
| A metadata string/blob or a derived schema path | 64 KiB |
| A compressed or decoded chunk | Declared block size, at most 8 MiB |
| ZSTD frame window | At most 8 MiB |
| Protobuf nesting / visited fields per section | 16 / 2,000,000 |
| File row count (fixed hard ceiling) | 9,007,199,254,740,991 |

The budget validates hard ceilings before source I/O: 512 MiB for each byte
allowance, 100,000 stripes, 65,536 types, 1,000,000 streams, schema depth 64 and
1 MiB strings. Retained accounting includes owned struct and collection
capacities, excludes allocator overhead and is not a process RSS claim.
The fixed row-count ceiling preserves exact numeric Inspection Document and
Preview values; coherent Stripe row counts cannot exceed that file total.
Working storage additionally holds bounded stored/decoded sections, bounded
materialized protobuf messages and codec workspaces. Session adapters freeze
these separate allowances and bound concurrent Opens; Session retained-byte
admission does not reserve all transient parser working storage.

NONE, raw DEFLATE (ORC ZLIB), raw SNAPPY, raw LZ4 and ZSTD metadata chunks have
bounded output. ZLIB requires its terminal marker and exact compressed input;
output checks detect a one-byte overflow without growing the destination.
LZO, encryption and ORC v2 stripe-statistics streams are explicit unsupported
outcomes. Checkpoints run before source reads (64 KiB quanta), during streaming
codec output (16 KiB quanta), between compression chunks, during protobuf
preflight and during schema/stripe/stream work. SNAPPY/LZ4 have one bounded
block call between checkpoints.

`inspect_for_rows` returns `OrcReadCapture { inspection, binding }`. The
inspection has the same complete metadata evidence as `inspect`. `binding` is
`Result<OrcReadBinding, String>`: a row mapping or temporal-policy refusal
preserves inspection while Preview/Query receive that contextual refusal.
Cancellation, malformed structure or capture-budget failure still publish
nothing. Exact PostScript/Footer/Stripe Footer messages and the measured tail
start/raw PostScript length enter the checked handoff; they are never rebuilt
from the presentation projection or by reserializing unknown fields.

`OrcReadBinding` caches immutable `Arc<CheckedMetadata>`, Arrow schema and a
metadata-derived `OrcReaderLimits` policy. `schema()` reads no source;
`reader(source, batch_rows, checkpoint)` creates a fresh `OrcBatchReader` for
each scan and clamps requested batches to at most 1,024 rows. The caller's
`OrcChunkReader` owns the Host-delivered descriptor and range/revision checks;
the cheap `OrcReaderCheckpoint` carries cancellation/deadline/channel closure.
No pathname is reopened. A decode failure ends the iterator after one error.

Row policy defaults are separate from Open: 32/64 MiB stored/decoded per
stream, 128/128 MiB per Stripe, 262,144 array/child values, 64 MiB per-batch
allocation admission, 1 MiB per string/binary value, 65,536 dictionary entries,
16 MiB dictionary bytes and 64 MiB aggregate persistent decoder/dictionary
admission. `working_bytes_upper_bound()` checks a conservative scan allowance
including schema/decoder storage, stream/Stripe buffers, two output batches,
directory slots and codec workspace. Its untightened default is 884 MiB.
Captured counts/extents and scalar row/string/dictionary shapes narrow these
limits; tested tiny sources reserve less than 64 MiB. Nested sources preserve
their base worst-case array bounds. A finite engine pool may refuse the loan
before decoding. These are accounted component bounds, not RSS claims.

`OrcReadCapture::retained_bytes()` includes inspection and the row binding's
exact protobuf collection/string capacities plus a conservative cached Arrow
schema allowance. An enclosing Session subtracts already-counted inline struct
sizes and adds its source/owner storage. Retention refusal covers the combined
capture. Metadata remains real: nullability is not inferred from its schema,
DATE before 1582-10-15 needs explicit proleptic Gregorian metadata, wall-time
TIMESTAMP needs a known writer timezone, TIMESTAMP_INSTANT stays UTC, and
unrepresentable or inexact decimal/timestamp values fail explicitly.

`inspect_index_stream(reader, file_size, request, budget, checkpoint)` decodes
one captured `ROW_INDEX`, `BLOOM_FILTER` or `BLOOM_FILTER_UTF8` Stream through
the same caller-owned `Read + Seek` source contract. `IndexStreamRequest`
contains its absolute stored extent, typed compression kind and declared block
size. The caller obtains this extent from its revision-bound capture and
validates source authority/revision before reads and again before publication.
The leaf performs no pathname lookup and the request grants no source authority.

`IndexDetail` retains actual source/decoded-byte counters, a conservative
protobuf-materialization admission and `IndexPayload`. A Row Index preserves
ordered raw positions and optional known `proto::ColumnStatistics` fields.
Bloom preserves hash-function count and both raw fixed64/UTF-8 bitmap encodings
independently; `BloomSummary` counts their declared bits and set bits. Empty
filters, missing hashes and unknown-only statistics messages remain distinct.
Unknown future protobuf fields are skipped and not interpreted. No row range,
absolute position role, membership, predicate use or usable-index state is
inferred. Renderers must preserve large integers and nonfinite floating
statistics as exact evidence text; date/timestamp statistics keep their stored
units and separate legacy/UTC/nanos declarations.

Default frozen per-Stream index bounds:

| Component | Default | Fixed hard ceiling |
| --- | --- | --- |
| Stored extent / source reads | 8 MiB | 64 MiB |
| Decoded bytes | 8 MiB | 64 MiB |
| Conservative protobuf admission | 16 MiB | 128 MiB |
| Retained detail capacity | 16 MiB | 128 MiB |
| Entries | 4,096 | 65,536 |
| Positions per entry | 1,024 | 4,096 |
| Positions across all entries | 262,144 | 4,194,304 |
| Bitmap bytes across all filters and both encodings | 4 MiB | 64 MiB |
| A statistics string | 16 KiB | 1 MiB |
| Boolean bucket values per statistics message | 64 | 4,096 |

The shared allocation-free wire scanner preserves the existing Open rules and
adds index descriptors through an internal limits view; `OrcOpenBudget` is
unchanged. Index counts, packed widths, aggregate positions/bitmap bytes,
strings and materialization are admitted before Prost allocates. The same
scanner checks signed int32 timestamp-nanos fields without narrowing upper
bits, including legitimate ten-byte negative encodings; sint32 date fields
and uint32 hash counts retain their separate complete wire ranges. The same
fixed protobuf depth/field ceilings and bounded NONE/ZLIB/SNAPPY/LZ4/ZSTD codecs
apply; LZO refuses before source I/O. Source reads are at most 64 KiB;
checkpoints cover source, codec/preflight work, each entry and each 16 KiB of
bitmap counting. A failed decode publishes no partial detail.

`IndexDetail::retained_bytes()` includes inline storage and actual owned
capacities. `IndexReadBudget::working_bytes_upper_bound()` is 72 MiB at defaults:
stored + twice decoded + protobuf admission + retained allowance + 16 MiB codec
workspace. It excludes caller-owned source state and allocator overhead. This
is a per-operation component bound, not RSS or an aggregate reservation. The
native caller freezes and validates its parser allowance before source I/O,
uses the Worker's existing LiveRead concurrency admission, drops decoded detail
after rendering and enforces the frozen Job payload. The SDK Query memory pool
and Session retained quota do not reserve transient LiveRead decode storage.

`test-support` exposes the unchanged four-row/two-stripe LONG fixture and
`generate_demo_orc`, plus a richer disposable fixture through
`test_rich_fixture_bytes` / `generate_rich_demo_orc`. The latter has three rows
in two Stripes, nullable Unicode text, a sparse Union, List and nullable Struct:
id=[1,2,3], label=[alpha,NULL,猫], choice=[Long10,String twenty,Long30],
tags=[[a,b],[],[猫]], details.score=[100,NULL,300]. Expected count/sum/count(label)
are 3/6/2 and score sum is 400. These are test scaffolding, not Generate.

The same feature exposes `index_fixtures::indexed_orc(compression)` and
`generate_index_demo_orc`. This deterministic two-row/one-Stripe fixture has
LONG id=[1,2], stride 1, a Row Index and both Bloom Stream kinds. Row Index
statistics declare one non-null value per entry, with min/max/sum 1 then 2;
raw positions are [0,0]/[0,1] for NONE and [0,0,0]/[0,0,1] for compressed data.
Bloom declares three hashes, fixed64 words 0x81/0x03 and UTF-8 bytes 0x81/0x03,
each with two set bits. These synthetic bitmaps test inspection and do not
promise membership for the LONG values. The example accepts an optional
none/zlib/snappy/lz4/zstd codec and refuses to overwrite an existing destination.
The canonical tracked fixture stays unchanged.

```bash
cargo run -p prisena-orc --locked --features test-support --example generate_demo_orc -- /tmp/prisena-demo.orc
cargo run -p prisena-orc --locked --features test-support --example generate_rich_demo_orc -- /tmp/prisena-rich.orc
cargo run -p prisena-orc --locked --features test-support --example generate_index_demo_orc -- /tmp/prisena-index.orc zstd
cargo test -p prisena-orc --locked
cargo clippy -p prisena-orc --all-targets --features test-support --locked -- -D warnings
```

Tests cover deterministic legacy-reader fixture decoding, all metadata
codecs, exact and one-smaller allowances, malformed/truncated framing,
protobuf allocation floods, nested schema structure, cancellation at every
checkpoint, short source reads and exact/one-above row-count boundaries.
Row tests cover fresh descriptor-neutral
scans, exact retained admission, original tail facts, all admitted codecs and
the richer Union/nested fixture. The legacy reader is exercised only by one
unit test over the self-produced fixed fixture; production rows use the
checked API and its separate adversarial suite.
Index tests cover all five codecs, exact/one-smaller byte/count/position/bitmap
and retention bounds, malformed wire, missing/unknown/nonfinite statistics,
packed/unpacked fields, short reads, pre-I/O refusal, original directory
extents and cancellation at every successful-path checkpoint.
