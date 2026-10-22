# Bounded Parquet protocol primitives (P3b-1)

This source-neutral crate owns the shared Page-header protocol and a separate
Compact footer-shape/count preflight. It owns no path, descriptor, source grant,
Job runtime, Session, DataFusion provider or presentation. It enables no
checkpoint or new row decoder. [ADR-0192](../../docs/decisions/0192-share-bounded-parquet-protocol-primitives.md)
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
Known text validation operates on at most 64 KiB slices. Other loops check the
caller within 1024 charged steps, plus entry/exit. `FooterError::Interrupted(E)`
and `into_interrupted` preserve the original failure; limit/syntax errors carry
fixed classifications and offsets, not source excerpts.

The field map follows the published Parquet **59.3.0** reader, including its
conditional crypto structures and newer logical/geo/size fields. Revalidate it
against actual readers and macros on a cohort upgrade, not only an older
Thrift IDL or the header parser's format schema. The
[independent source audit](../../docs/research/parquet-footer-schema-20261022.md)
records the exact field/source inventory and compatibility limits.

## Passing is not metadata or row admission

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

The current Header-only Parquet caller is unchanged in behavior. Delta's JSON
metadata plugin remains JSON-only. The remaining checkpoint and row gates stay
in [the migration ledger](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md).

```sh
cargo test -p prisena-parquet-admission --locked
cargo clippy -p prisena-parquet-admission --all-targets --locked -- -D warnings
```

Tests use independently encoded hostile Compact inputs and real trusted writer/
checkpoint footer bytes. Malformed inputs go only through the preflight. Local
allocation probes cover valid and huge-declaration refusal paths; their zero
heap result applies to the synchronous scanner call, not upstream construction,
callback behavior, the process or RSS.
