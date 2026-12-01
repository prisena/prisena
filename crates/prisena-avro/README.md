# Bounded Avro OCF leaf

> Implementation ownership: OCF capture, schema and checked rows delegate to
> [prisena-ocf](../prisena-ocf/README.md). This crate retains every existing public
> Avro name, all five existing checked codecs, the fixture generator and the
> compatibility suite. Native adapter, Preview/Query/Document and source
> authority remain Avro-owned. This mechanical
> move adds no complete-record preflight or Iceberg capability.

This shell-free crate takes delivered `Read + Seek` sources. It does not open
paths, own Sessions, manufacture source revisions or run a Query executor.
The Worker/Host must schedule blocking work and retain authority/revision guards.
It requires the checked published-60.2.0 Arrow Avro snapshot selected by the root
Cargo source policy; the unmodified registry reader lacks the required APIs.

`inspect(reader, file_size, budget, checkpoint)` returns a complete
`AvroInspection` or an error. Open reads the OCF Header and each Data Block's
count/length varints and repeated sync marker, seeking past stored payload.
`source_bytes` counts actual delivered Header/framing bytes; skipped bytes are
not reads. `total_rows` is the sum of **declared** Block record counts. Record
payloads, codec correctness and actual row totals are verified only on row reads.
All offsets refer to original stored source bytes.

The schema capture retains exact writer-schema JSON and a bounded graph of
records, fields, arrays/maps, union branches, enums/fixed, logical attributes and
named references. References point at captured definitions without expansion;
recursive and oversized fixed types remain inspectable. Header keys must be
unique UTF-8; their values remain bytes. Negative-count Header map blocks must
match their declared byte extent. Shared [prisena-json](../prisena-json/README.md)
preflight validates the complete JSON grammar, UTF-8/escapes and decoded duplicate
keys under explicit nesting, string, node, container, number and work bounds
before Value materialization. Caller cancellation/deadline errors pass through
unchanged. Successful syntax admission is not schema/default expansion admission.
Unknown schema attributes remain evidence in the original JSON/attribute values;
Open does not claim every logical/default semantic is a valid Arrow mapping.

`arrow_schema(inspection)` admits the row schema before calling Arrow. Named
reference expansion is capped at 4096 nodes and depth 32, cycles fail with an
Open-only explanation, and fixed widths must fit the row value limit. Expanded
field names, paths and attributes are charged on every reference expansion,
with a default 4 MiB logical byte allowance and a conservative 16x (64 MiB)
intermediate metadata allowance. This prevents a short schema from producing
unbounded cloned enum/default/doc metadata inside the dependency.

`read_batches(source, inspection, budget, row_limit, checkpoint)` returns a fresh
checked `RecordBatchReader`. `None` requests a complete scan and rejects a
declared total beyond its row budget; it never silently truncates a Query.
`Some(n)` explicitly requests a first-n-row Preview prefix and stops record
parsing at that count rather than decoding an unrequested batch tail. A needed
Block still has its complete bounded framing/sync and codec stream validated;
unrequested record payloads and later Blocks are not claimed as decoded. The delivered Header
must match the admitted Header byte-for-byte. Only that bounded verified Header
is replayed into the decoder, followed by the same delivered body reader. The
Host still validates the source revision before and after live reads.
Early EOF, malformed framing, codec errors, decoded-count mismatches, budget
failures and cancellation terminate the producer after one error. Dropping it
releases its reader. The `FnMut() -> Result<(), String> + Send + 'static`
checkpoint is shared between source reads and checked CPU decode work.

Default Open ceilings are 64 MiB delivered metadata/framing, 4 MiB Header,
64 MiB retained storage, 1024 metadata entries, 4096 schema nodes, depth 32,
65536-byte schema strings, 16384 Blocks, 64 MiB stored payload per Block,
1,000,000 declared records per Block and 100,000,000 declared records total.
The JSON materialization preflight keeps at most 16 JSON nodes per schema node
(object keys included), JSON depth at most three times schema depth, and the
original encoded-string ceiling. Input and cumulative encoded-string bytes are
bounded by Header bytes; per-container and total items by the JSON node allowance;
a number lexeme by the string ceiling; work by Header bytes ×64. Default JSON
ceilings are therefore 4 MiB input/cumulative strings, 65,536 nodes/items,
depth 96, 65,536-byte strings/numbers and 268,435,456 work steps. These additional
work/aggregate ceilings can refuse inputs before semantic construction; they do
not broaden the previous limits. Retained accounting includes owned collection
capacity and excludes allocator metadata/RSS.

Default scan ceilings are 64 MiB delivered source bytes, 64 MiB stored/decoded
bytes per Block, 1,000,000 records per Block, 1,000,000 cumulative collection
items per Block, 1 MiB per value, 2,000,000 decoded values per Block,
1,000,000 complete-scan records, 64 MiB accounted decoded storage per Arrow
batch (shared across Blocks), and 1024 rows per Arrow batch. The dependency
also narrows value work to `max(decoded_block_bytes * 8, batch_size)`, accounts
fixed-width null padding, caps Zstd/XZ workspaces and checks CPU interruption
at most every 1024 decoded values / 16 KiB streaming decompression chunk.
`decode_block_payload` exposes the same output/workspace-limited checked codec
for revision-checked captured Block extents and derived Bytes views, without
fabricating record byte positions. Operation budgets may narrow these ceilings. Async/object-store readers,
reader-schema resolution and non-OCF encodings are not selected.

Unit coverage uses no external fixture repository. It covers all six selected
codecs (null, Deflate, Snappy, Zstandard, Bzip2 and XZ), nullable unions in both
orders, dense unions, arrays/maps, nested records and named references,
enum/fixed, bytes and decimal/date/timestamp mappings. Recursive/oversized or
amplifying schemas test honest row-unavailable behavior. These are decoder
checks, not assertions that every grid/IPC or SQL operator accepts every type.
Boolean payloads must encode 0/1, and decimal values must fit their declared
precision. Avro duration months/days above `i32::MAX` remain valid captured
source evidence but fail row decoding because Arrow cannot represent them
without changing their value; unsigned milliseconds retain their full range.

The `test-support` feature exposes `demo_avro_bytes()` with three deterministic
mixed nullable rows (`SUM(id) = 6`, `SUM(score) = 7.5`). The generator refuses to
overwrite an existing destination:

```sh
cargo run -p prisena-avro --locked --features test-support --example generate_demo_avro -- /tmp/prisena-demo.avro
cargo test -p prisena-avro --locked
```


For manual acceptance, `--rich --rows 1025 --rows-per-block 5 --codec deflate`
produces 205 Blocks and 15 fields: nullable boolean, decimal, microsecond
timestamp, date, bytes, fixed, enum, array, map, nested record, dense union,
empty record and nullable named empty-record reference, beside id/label.
`--codec null` produces the same rows without compression. Both are deterministic
and checked by the unit suite; `COUNT(*) = 1025`, `SUM(id) = 525825`.
The fixture generator admits at most 50000 rows, 1024 rows per Block and 16384
Blocks and never overwrites an existing destination.

```sh
CARGO_TARGET_DIR="$PWD/target" cargo run -p prisena-avro --locked --features test-support --example generate_demo_avro -- /tmp/prisena-avro-rich.avro --rich --rows 1025 --rows-per-block 5 --codec deflate
```
