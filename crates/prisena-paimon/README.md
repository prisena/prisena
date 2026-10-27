# Paimon metadata leaf

`prisena-paimon` is a shell-free format-protocol leaf. Its declarations and
manifest file recipe are independent of native paths, SDK sources, Sessions,
Arrow/DataFusion, workers and application capabilities. The owning scope and
execution stages are [the Paimon plan](../../docs/PAIMON_PLUGIN_PLAN.md);
[PLUGINS.md](../../docs/PLUGINS.md) owns integration and authority.

The P2 source implements metadata protocols; the later finite append recipe
below classifies declarations and constructs relative names without reading
data. The
[implementation decision](../../docs/decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md)
selects neutral OCF framing plus this leaf's all-field binary scanner and
optional static-Zstd component. The leaf supplies no plugin declaration, row
reader or source authority. Capture-wide original funding, retained publication,
the accepting native artifact and native workflows remain later gates.

## JSON declarations

`json::parse_snapshot(bytes, selected_id, checkpoint)` and
`json::parse_schema(bytes, selected_id, checkpoint)` accept the observed JSON
format version **3**, independently of positive Snapshot IDs and nonnegative
Schema IDs. The decoded ID must equal the ID selected from its filename. Select
one Snapshot before its exact `schemaId`; selecting the latest unrelated Schema
changes the meaning of the evidence. An empty table without a Snapshot requires
an explicitly separate caller-owned recipe, not an invented Snapshot0.

Snapshot `deltaRecordCount` is signed: real compaction can produce a negative
physical delta. Preserve that sign. Other admitted counters and exact IDs retain
their declared integer domains; Snapshot counters are not measured logical row
counts. Base and delta manifest-list references both participate in a batch
Snapshot. Changelog/index/statistics declarations retain their separate roles;
a reference alone does not grant a read or supply its contents.

Schema type declarations, field IDs, partition/primary keys and options are
metadata, not Arrow types, partition paths or proof of row support. Unknown or
unimplemented table options need a later explicit row-profile decision. Original
captured JSON remains necessary evidence; a typed projection must not pretend
to contain source properties it did not preserve.

| JSON axis | Current hard ceiling |
| --- | --- |
| One original JSON document | 64 KiB |
| Aggregate original JSON across the caller's capture | 256 KiB; caller must debit this shared total |
| Preflight nodes / depth | 4,096 / 24 |
| Aggregate schema fields / options | 512 / 256 |
| Field/name / artifact-reference bytes | 255 / 255 |
| Type text / other bounded string bytes | 1,024 / 8,192 |
| Preflight work per document | 4 Mi steps |

Artifact references are ordinary ASCII basenames, not arbitrary relative URLs or
paths. The parser is stateless: successful per-document checks do not enforce
capture-wide totals or fund serde/tree/error construction. The caller must
prepay lexical and semantic construction, retained copies and overlapping errors
before entry, and preserve original owners through actual last use.

## OCF record protocol

`avro::parse_schema` and `avro::decode_block` are source-neutral protocol
primitives. Decoded strings/bytes borrow the exact decoded block; collections
own explicitly bounded typed containers. The finite schema language is null,
int/long, bytes/string, records, arrays and two-branch nullable unions. It is not
a general Avro value system or an Arrow conversion. Framing and the exact writer
schema, codec admission, record normalization and original allocation ownership
remain separate prerequisites.

| Record-protocol axis | Current hard ceiling |
| --- | --- |
| Writer schema bytes / nodes / depth | 32 KiB / 512 / 24 |
| Fields per record schema | 128 |
| Records / decoded-block bytes | 4,096 / 1 MiB |
| Values / aggregate array items | 262,144 / 65,536 |
| One bytes/string value | 64 KiB |
| Decoder work | 8 Mi steps |

`DecodeBudget` shares the value/item/work ceilings across all blocks of one
member. `ocf::visit_records` additionally limits original source to1MiB,
decoded bytes to4MiB, blocks to256 and total records to4,096. Its schema callback
runs even for an empty member; unsupported codecs refuse before callbacks.
Every record and field is consumed and block tails must be empty. Callbacks
borrow ephemeral values; new owned copies require their own prior payment.
Every referenced member still needs one capture-wide budget and source fence.
`visit_records_with_decoded_limit` accepts the caller's remaining decoded-byte
allowance and checks each block's cumulative bytes before record construction
or visitor copies. The per-member 4 MiB ceiling still applies.

Before this finite record-family check, neutral OCF admission limits each
encoded schema JSON string, metadata key and generated schema path to **2 KiB**.
The complete writer-schema document remains at **32 KiB**, with at most 512
neutral graph nodes and type depth 24; neutral JSON preflight permits at most
8,192 nodes/items and depth 72. Named references remain graph IDs without
definition expansion. Oversized strings/paths return a Limit, not malformed
syntax. Neutral Value trees, graph construction, named/set indexes, active
paths/namespaces, old/new growth and errors need prior caller scratch; the
8 MiB retained-framing limit alone is not that construction payment.

The official default writer uses Zstandard metadata. The optional
`metadata-zstd` feature does not by itself qualify its static workspace,
requested Layout, source/artifact cohort, decoded-output lifetime or native
funding. The neutral [OCF guide](../prisena-ocf/README.md) owns the separate
Complete source/framing contract. Its existing null/strict-Deflate policy must
not silently be relabelled as default-Zstd support.

`normalize` checks the list/data/index record families, including otherwise
null nested branches. It preserves all known fields, absent/empty/null-item
states and original physical statistics, and refuses unknown fields. One copied
field is at most64KiB, a collection at most4,096 items and one normalized record
at most1MiB. These are requested-storage ceilings after an outer prior payment,
not a total source/P-W bill.

The static codec caps stored/output at1MiB each, context storage at128KiB,
window at8MiB and internal blocks at256. Unknown frame sizes are admitted under
the actual output capacity. See its
[source and remaining qualification gates](../../docs/research/paimon-zstd-metadata-admission-20261026.md).

## Typed manifest evidence and reconciliation

`manifest::ManifestListEntry`, `ManifestEntry` and `DataFileMeta` retain the
current selected official field inventory, including statistics bytes, sequence
ranges, per-file Schema ID, level, extra files, optional embedded index/external
path, row IDs, write columns and their sequence declarations. Nullable arrays
and unknown statistic items remain distinct from known empty/zero values.
`row_count == -1` preserves the official unknown sentinel. Reconciliation keeps
partition and key BinaryRow identity bytes opaque. The separate finite
partition protocol below interprets partition bytes only when supplied with the
exact selected Schema; key BinaryRow decoding remains unimplemented. The pure
merge component below consumes separately admitted typed keys and values.

`validate_manifest_list` checks the complete selected list records and refuses
repeated manifest names. `reconcile` receives **all base and delta entries
combined**. It nets the full DELETE-identity set against ADDs, independent of
record/list ordering. The complete identity is:

`partition bytes, bucket, level, filename, extra-files array, embedded index, external path`

`validate_entries` applies the same bounded per-record declarations without
merging identities. Changelog capture uses this validation-only interface:
it preserves repeated stream identities and produces neither batch active
membership nor a logical row count.

Array order and absent versus present-empty index bytes remain significant.
Filename-only matching loses same-name level promotions. Sequential
insert/remove replay changes the answer when manifest ordering changes and is
not this batch contract.

Two records of the same kind with one full identity refuse: exact repetition is
`DuplicateIdentity`; conflicting remaining evidence is `ConflictingIdentity`.
An ADD/DELETE pair with that identity cancels even when non-identity statistics
differ, since a DELETE may drop statistics. No arbitrary copy wins. The result
holds deterministic `active_indices` into the caller-owned original entries,
plus observed ADD/DELETE counts; it creates no logical row count or self-reference.

External path, row-tracking/data-evolution declarations and unknown file sources
remain inspectable and produce explicit `RowSourceLimitation` flags on active
files. These flags are useful input to a future profile classifier; an empty
flag set is not row admission. PK deduplicate MOR, sequence/row-kind/delete/DV,
post-merge filtering and schema evolution still need their own complete readers
and exact-source gates.

| Typed-manifest axis | Default hard ceiling; callers may narrow |
| --- | --- |
| Combined entries / manifest-list entries | 16,384 / 1,024 |
| Observed typed storage | 16 MiB |
| One dynamic field / collection capacity | 64 KiB / 4,096 items |
| Relative artifact path bytes / components | 4,096 / 32 |
| Requested scratch/output index storage | 1 MiB |
| Reconciliation or list-validation work | 128 Mi steps |

Typed storage includes slice elements and observed dynamic capacities. It does
not cover unobservable caller container slack, prior construction, allocator
metadata or process RSS. Fallible index-vector reservations precede allocation;
a fallible merge-sort checkpoints comparisons and stops on the original cause.
These checks do not retroactively prepay input records already constructed by
the caller. Normal relative names are not native containment, and opaque
external declarations never become readable paths here.

## Partition BinaryRow and path prerequisite

`partition::decode(schema, serialized, options, limits, checkpoint)` resolves
`schema.partition_keys` in their declared order against the exact selected full
Schema. It consumes the **partition-only projected** BinaryRow, not the original
full table row. It returns original typed values (STRING borrows the original
row) and an escaped relative `key=value/` prefix. Empty partition keys require a
real arity0 row and produce an empty prefix. This module performs no filesystem
work and grants no descriptor, source, append/PK row or native containment
admission. Native callers must reject unsupported table options and path aliases
before binding every selected data member through their delivered root.

`partition::measure` runs the identical allocation-free preflight and returns
the complete path/output request and charged preflight work. An internal
composition renderer repeats that preflight before appending into sufficient
caller-owned String capacity; it never grows that capacity. Geometry, UTF-8
and capacity refusals precede mutation. A later interruption can leave a
partial caller-owned string, which the composing operation must discard.
`decode` shares this renderer and retains its original result/value semantics.

The selected Java 2.1 little-endian profile is the **byte-array**
`SerializationUtils.serializeBinaryRow` representation: BE i32 arity followed by
BinaryRow memory. The `DataOutputView` overload adds a length prefix and is not
accepted here. The null bitmap is `ceil((arity + 8) / 64) * 8` bytes: the first
8 **bits** hold RowKind, null flags start at bit8, and bitmap expansion occurs
at 56/57 fields. Fixed slots are 8 bytes. Inline string bytes are in the slot,
with its high byte `0x80 | byteLength` for lengths 0–7; other strings use an LE u64
with high 32-bit offset/low 32-bit length in the variable region. Invalid extents,
unaligned variable offsets, unused null flags, invalid inline lengths and
unreferenced trailing variable storage refuse. Null fields do not dereference
ignored payload bytes. Original valid RowKinds 0–3 remain separate identity
bytes; the protocol never fabricates or rewrites a manifest identity.

The current scalar subset is exact `INT`, `BIGINT`, `BOOLEAN`, `DATE`, `STRING`
and their `NOT NULL` declarations. Noncanonical Boolean bytes, constructed/
other types and invalid string UTF-8 refuse explicitly. Legacy DATE spells the
original signed epoch-day integer; nonlegacy DATE supports Gregorian
years 0001–9999 and refuses expanded years instead of guessing Java formatting.
Options are supplied explicitly from the caller's effective table profile.
The observed Java 2.1 defaults are `partition.default-name=__DEFAULT_PARTITION__`
and `partition.legacy-name=true`; values-only layout
(`format-table.partition-path-only-value`) is not implemented by this entrance.

Null and Java-whitespace-only STRING values fold to the configured default.
Java 17 `Character.isWhitespace` differs from Rust `trim`: NBSP, U+0085, U+2007
and U+202F stay literal, while U+001C and Java's admitted spaces fold. Original
STRING/null/epoch values are retained separately from this path rendering.
Escaping matches official `PartitionPathUtils`: ASCII 00–1F/7F and
`"#%'*/:=?\{}[]^` become uppercase `%XX`; other UTF-8 stays unchanged. Percent
sequences remain **literal filename spelling**, with no URI decoding or
normalization. A nonempty result has the official trailing slash. The native
source policy must still apply its smaller path/component/count limits.

| Partition axis | Hard ceiling; callers may narrow |
| --- | --- |
| Schema fields / partition fields | 512 / 64 |
| Original serialized row / one string or default name | 64 KiB / 8 KiB |
| Schema name / escaped `key=value` component | 255 B / 255 B |
| Complete escaped relative prefix | 4 KiB |
| Requested output (inline result, value slots and path capacity) | 16 KiB |
| Charged work | 16 Mi steps |
| Fixed source-level preflight/scalar workspace Layout | At most 4 KiB; `working_storage_bytes()` quotes the selected Layout |

Complete geometry, schema/type/null/UTF-8 validation and escaping/output sizing
precede both fallible heap constructors. Output uses exact requested capacities
without growth. Geometry/type/output-bound refusals precede heap requests;
a later cooperative stop or exhausted work budget can drop already-paid output.
Limits do not pay for prior inputs, checkpoint/error captures,
allocator controls, machine stack or RSS; original native working/retained P/W
and all borrowed aliases remain the caller's obligation. The fixed workspace
Layout quote is not native stack/allocator qualification. Errors preserve the
original generic interruption and display only static protocol labels.

The independent [Java 2.1 oracle](../../test-data/paimon-partition-binary-v1/README.md)
records 108 real projection/serializer/partition-computer/path observations and
two empty-default refusals. The Rust regression selects 104 finite-profile
vectors, explicitly refuses four expanded DATE observations, and includes
malformed geometry, exact/one-over bounds, allocation-before-refusal and every
checkpoint. On 2026-10-26 the independent locked/offline leaf cohort passed
14 focused partition tests, all 67 no-default and 84 metadata-Zstd leaf tests,
both warnings-denied Clippy modes and formatting. The initial strict-check
refusal required only equivalent `as_chunks::<2>()` iteration in the trusted
hex helper; vectors, limits and assertions are unchanged. Source snapshots,
commands, complete logs and the retained failure are recorded at
`/tmp/prisena-paimon-partition-validation-s04ff7p1`. Its Zstd development graph
is a small unit cohort, not the native artifact/C/ABI qualification. These
results grant no source authority, full P/W, append or native rows.

## Finite ordinary append recipe prerequisite

`append::plan_append(AppendInput, AppendLimits, checkpoint)` receives the exact
selected full Schema, an optional real Snapshot and **all** selected base+delta
entries. It calls `manifest::reconcile` internally; there is no caller-supplied
active-index subset that can omit a selected file. The caller must already have
captured every selected list/manifest and established that completeness. Index
and changelog roles preserve absent versus declared-empty input.

The result is either a successful metadata-only `Unsupported(AppendRefusal)` or
a borrowed-schema `AppendRecipe` with typed logical column references and owned
relative file names. Invalid declarations, resource limits, allocation failures
and original typed interruption remain errors and publish no recipe. The module
does no filesystem, descriptor, native/SDK, Arrow, data decoding or Query work.
It does not complete P4 or grant source/P-W/row authority.

The initial profile requires no PK, deletes, DV/index/changelog, row tracking,
external/extra/index payloads or schema evolution. Every active file binds the
selected Schema ID. Unknown file sources and unsupported physical declarations
refuse rows while metadata remains inspectable. `nextRowId=0` is an observed
ordinary Java writer declaration; positive IDs and per-file row IDs refuse.
The logical subset is BOOLEAN/INT/BIGINT/STRING and their NOT NULL forms, in the
actual logical field order with original IDs. Physical fields must still be
validated later against those IDs, names, types and nullability.

Effective options are a finite explicit policy: required `file.format=parquet`,
`file.compression=uncompressed`, `write-only=true`; optional nonempty
`partition.default-name`, canonical true/false `partition.legacy-name`, and
explicit `format-table.partition-path-only-value=false`. Unknown options or
other values refuse rows. Missing partition options use the independently
observed Java defaults. Values-only paths, DATE data, other codecs, evolution
and PK/delete semantics remain later stages.

Data paths use the exact schema-bound partition prefix, the actual nonnegative
`bucket-N`, and a normal ASCII basename ending `.parquet`. Percent escapes stay
literal. The official `total_buckets=-1` unknown-total sentinel is permitted;
it does not change the actual bucket into -1. Distinct complete identities can
still alias one rendered path (level promotions or null/blank partition
folding). The bounded pairwise alias check runs after recipe strings are
constructed and before any recipe is published or any native file is opened.
It rejects aliases; it is not native containment or an inode-alias proof.

NoSnapshot with absent selected metadata roles is a zero-file recipe retaining
the real schema. It never invents Snapshot0 or turns directory files into rows.
A constructed empty Snapshot is tested as a protocol shape; the actual official
zero-write commit in the new fixture produced no Snapshot. Declared file row
count -1 stays `None`, and a known physical count remains a declaration, not an
answer to COUNT.

| Append axis | Hard ceiling; callers may narrow |
| --- | --- |
| Active files / logical columns / partition keys | 16 / 32 / 30 |
| Name and escaped component / complete relative path | 255 B / 4 KiB |
| Requested owned recipe output | 256 KiB |
| Global charged work | 32 Mi steps |
| Prepaid reconciliation + fixed composition/partition workspace | 1 MiB + 4 KiB |

All active file types, geometry, complete path lengths and aggregate requested
output/work quotes precede this module's Vec/String constructors. The existing
reconciler's temporary vectors require their separate prepaid 1 MiB. A runtime
Layout gate bounds the simultaneously live fixed append plan and partition
workspace by 4 KiB; this is not a native machine-stack or allocator certificate.
An independent gate bills three overlapping maximum-entry index arrays, four
limitation slots and the result/control shells inside the 1 MiB term. Opaque
checkpoint captures and machine frames remain caller obligations.
The recipe request counts its inline shell once, exact column/file Vec capacity
and every complete path String capacity. Borrowed input storage and allocator
controls remain separately paid by the original caller.

Each partition is measured without allocation. Its measured work is charged,
then twice that work plus two steps is reserved globally for the subsequent
shared preflight/render pass **before** any owned output construction. This is
a conservative source-level policy rather than CPU metering. Rendering writes
the prefix into the exact prepaid complete file-path String; it creates no
temporary Partition Vec or prefix String and does not reset the global work
allowance per file. Cooperative stops retain the original generic cause through
measurement, reconciliation, rendering and final publication.

The new [official Java append corpus](../../test-data/paimon-append-read-v1/README.md)
contains four complete original tables, 28 table files, six literal row/schema/
metadata/physical-footer observations and a semantic repeat. It preserves
non-contiguous field IDs, nulls, cross-commit duplicates, exact numeric extrema,
escaped STRING partition paths and true schema-only tables. Leaf tests compare
recipe paths/types/geometry with that independent oracle; the metadata-Zstd
mode additionally decodes every selected actual base and delta manifest. These
tests decode no Parquet data and provide no application/native row acceptance.

## Checked Bitmap32 selected-frame prerequisite

`deletion_vector::admit(SelectedFrame, Limits, checkpoint)` validates one complete
caller-held Bitmap32 stored frame, then returns a borrowing `Bitmap32` view.
The caller supplies the separate index version, exact declared body length and
cardinality, and **actual measured physical-file row count**. This source-neutral
protocol does not select an index, associate a DV with an active file, measure
rows, open a source, mask a native reader, or complete P5. Original backing bytes,
callback/error captures and every native owner still need caller payment.

The selected index version is1. The signed BE i32 length includes the BE magic
and little-endian portable Roaring bitmap; its four-byte prefix and four-byte BE
CRC32 IEEE are excluded. Stored bytes must equal that length+8 exactly. The CRC
covers magic and every portable byte before any view is returned. Bitmap64 and
other magics refuse; their span conventions are not inferred from Bitmap32.

`inspect_bitmap32_prefix(&[u8;8], declared_body_bytes)` performs only the fixed
length/magic check and returns the checked complete Bitmap32 frame size. It
confirms the Bitmap32 magic before applying length+8; other encodings refuse
without assigning them Bitmap32 geometry. Full admission shares that check.
The caller must pay this scalar work and apply its own range/storage limits
before I/O. Prefix success proves no index version, CRC, portable structure,
cardinality or physical-row bound and returns no admission view. This interface
performs no source I/O and changes no source or native authority.

Portable arrays (through4096 entries), bitsets (8192 bytes with checked population)
and runs are supported, with both specified offset layouts. Keys and array values
are strictly ordered, offsets name exact contiguous payload starts, and runs are
sorted/nonoverlapping with checked endpoints and cardinalities. Adjacent runs are
accepted: the frozen specification requires non-overlap, not maximal runs. Nonzero
unused run-flag bits refuse as an explicit conservative canonical restriction.
Every deleted ordinal is proven below the supplied physical count; a word/run's
maximum proves that bound for its other members without enumerating its population.
This conservative profile requires physical rows<=i32::MAX and never widens generic
unsigned Roaring into Paimon physical-position support.

| Bitmap32 axis | Hard ceiling; callers may narrow |
| --- | --- |
| Complete stored frame | 1 MiB |
| Containers / deleted ordinals | 32,768 / 1 Mi |
| Actual physical rows | i32::MAX |
| Deterministic admission work | 32 Mi steps |

Admission and membership request no heap allocation and materialize no lookup
index or ordinal vector. The view retains only an original byte slice and scalar
positions/counts; its source-level inline Layout is tested<=128 bytes. This is not
a native allocator/stack, Last-Drop or original P/W qualification. Limits larger
than any hard axis refuse rather than silently widening the profile.

Admission work charges one initial/header/final step each, eight per CRC body
byte, and one per descriptor, stored offset, array value, bitset word or run pair.
Checkpoints precede every unit (CRC groups are at most256 bytes), including final
publication, and preserve the original generic `Interrupted(E)`. Source byte
examinations are bounded by `2*stored_bytes + 3*containers + 32`; this counts
repeated structural reads, not filesystem I/O, CPU time or process RSS.
`work_steps()` exposes the successful deterministic charge for exact-limit tests.
`contains(physical_ordinal)` performs at most32 binary-search probes (at most64
scalar order/equality comparisons) and128 source-byte examinations. Offset-free layouts scan at most two preceding
scalar container extents. Lookup never iterates bitmap population or allocates;
callers still checkpoint before each physical row. `OutOfRange` is distinct from
`Ok(false)` for a legitimate non-deleted row. No unbounded iterator is exposed.

The [new Java reference variants](../../test-data/paimon-dv-bitmap32-v1/README.md)
use exact published shaded Roaring APIs and public Paimon deserialization/read
paths, separately from the unchanged original writer corpus. Raw observer-framed
candidates and actual public serialization roundtrips remain distinct; the
full65536-bit container can normalize to a run representation. The reference
specification is frozen as source-only reading, not a new runtime dependency.
The [component record](../../docs/research/paimon-bitmap32-deletion-vector-component-20261027.md)
separates actual leaf/Java evidence from remaining native source/DV association,
physical ordinal masking, PK merge, schema evolution and original resource gates.

## Failure and integration rules

All protocols retain the original generic interruption cause (`Interrupted(E)`),
including during nested decoding/validation/reconciliation. Do not turn cancel,
deadline or caller source failures into malformed-metadata errors or replace
them with a later failure. Limit/unsupported/error returns admit no partial
Snapshot or truncated active-file set.

A native caller must bind exact captured members and their required witnesses,
reserve original Open working/retained ownership before constructors, audit
retained capacities, verify the final source, seal and publish atomically. Live
operations need their own Job and source verification. Retained projections
must use captured bytes/evidence only. A Paimon partition data path additionally
requires qualified, schema-bound BinaryRow decoding and native no-follow
containment; raw manifest filenames do not complete that source closure.

The native plugin must depend on this leaf and qualified neutral helpers,
never another format's `prisena-parquet`, `prisena-orc` or `prisena-avro` leaf.
No ambient filesystem/catalog loading, credential path or path-reopening
provider belongs in this crate.

## Verification commands

From the repository root, after the complete source composition is present:

```sh
cargo test -p prisena-paimon --locked --no-default-features
cargo clippy -p prisena-paimon --all-targets --locked --no-default-features -- -D warnings
cargo test -p prisena-paimon --locked --features metadata-zstd
cargo clippy -p prisena-paimon --all-targets --locked --features metadata-zstd -- -D warnings
```

Those commands are a required feature matrix, not a claim that it has run at
this source. Record actual source/artifact qualification, malformed/exact-bound/
one-over/interruption results and original default-codec Java fixture results in
the plan's execution evidence. Application integration additionally requires its
registration/selection/Host/Worker and fresh native gates; pure leaf success
supplies none of those.

Current tests include all94 metadata OCF members in the current and reference
corpora. Ten selected current-writer Snapshot recipes match the independent
official Java metadata-active set by every identity field plus schema, sizes,
keys and sequence declarations. The original77 current table files are preserved
under [paimon-standard-v1](../../test-data/paimon-standard-v1/PROVENANCE.json).
These metadata tests perform no Paimon data/DV decoding or SQL. The original signed
compaction delta, same-name level promotion, old/new per-file Schema IDs and
nonempty versus empty successor DV declarations remain separate cases.

## Pure PK deduplicate prerequisite

`merge::deduplicate` consumes all caller-admitted versions of the selected input
and returns indices of surviving add representatives in ascending signed INT32
key order. This is a pure protocol component: it performs no reads, decoding,
Arrow construction, source verification, deletion-vector application or schema
evolution. The caller must prove complete membership and versions, apply required
DVs, normalize the selected Schema and map the key and complete logical values
before entry. Filtering, projection that loses merge/equality fields and LIMIT
must follow the global merge. No source/native row capability follows from this
component or its supplied-row counts.

The initial key is one non-null `i32`; complete values are nullable BOOLEAN,
INT, BIGINT or borrowed UTF-8 STRING. `Row::internal_sequence` is the original
signed Java `long`, including its negative domain, and `Row::kind` preserves the
hidden signed byte: INSERT=0/UPDATE_AFTER=2 are adds; UPDATE_BEFORE=1/DELETE=3 are
retracts. Full replacement permits nulls in surviving nullable columns; it does
not implement partial update. NOT NULL is checked on surviving adds. Retract
payloads can contain nulls while retaining their physical type/arity bounds.

Default deduplicate compares key, optional user sequence, signed internal
sequence and add/retract status. The only admitted configured user sequence is
one non-null BIGINT value field, ascending or descending; descending reverses
only that field, and internal sequence still breaks ties in ascending order.
`Sequence::Internal` means an explicitly absent user comparator. Configured
empty, missing, multiple, wrong-type or null user fields refuse instead of
falling back. Nullable values in the user-sequence field refuse even in an
ignored retract. Snapshot ordering, compound/other keys and partial-update,
aggregate, first-row or unknown engines remain unsupported. The BIGINT user
sequence evidence is the official component observer, not a writer-level
user-sequence table fixture.

At equal effective sequence, an add beats a retract. A newer winning retract
removes the key; `ignore_delete` skips retracts before choosing a winner. Two
maximum-rank adds with unequal complete logical values refuse as
`AmbiguousEqualSequence`: the official heap and loser-tree observations have no
common stable physical winner. Equivalent tied adds may select any original
representative, including INSERT versus UPDATE_AFTER; the result makes no
unique physical-provenance claim. Older conflicting adds shadowed by a strictly
newer add or retract do not determine the result. File level, compaction,
filename and input order provide no extra precedence.

`merge::storage_quote(row_count, limits)` is allocation-free and quotes three
caller-provided `usize` prefixes (`order`, `sort`, `output`) plus the inline
result. Check it before allocating these buffers. It excludes the already paid
input rows/value slices/strings, caller spare capacities, callback/error
storage, allocator controls, stack and any native P/W total. Safe Rust keeps the
three mutable buffers distinct. The merge allocates no heap, borrows all input
values and preserves the original typed interruption. These properties do not
retroactively fund input construction or qualify a native allocator cohort.

| Pure merge axis | Default hard ceiling; callers may narrow |
| --- | --- |
| Supplied versions / complete value columns | 16,384 / 32 |
| One STRING / one row's logical value bytes | 64 KiB / 2 MiB |
| Aggregate logical value bytes / signed INT32 key bytes | 16 MiB / 64 KiB |
| Three requested index prefixes plus inline result | 1 MiB |
| Cumulative charged work | 64 Mi steps |

Logical byte counts are BOOLEAN=1, INT=4, BIGINT=8, UTF-8 length and NULL=0,
including every supplied version. They are not Rust container storage or measured source bytes.
All arithmetic and requested Layouts are checked. A fallible bottom-up merge
sort checkpoints comparisons and copies without an uninterruptible standard
sort. Fixed key/sequence comparisons are precharged; exact STRING equality
charges both byte lengths before comparison. All fallible checks precede
`output` mutation. The final precharged bounded copy follows the last cooperative
checkpoint. Scratch contents are unspecified on failure.
The callback and limits remain the caller's cooperative controls, not a runtime
join or source final fence.

Tests consume all 32 literal official sort observations and actual physical rows
for eight PK Snapshot reader cases. DV cases use the observer's independently
verified deleted-ordinal masks as a **caller-provided input projection**. A
separate counterexample shows an unapplied DV can resurrect a row; these tests
qualify neither DV parsing nor native source completeness. Permutations,
repetition, signed extrema, delete-only/ignore-delete, ambiguous adds, nullable
replacement, post-merge filtering, exact/one-less limits and typed cancellation
supplement those oracles. A thread-local System-allocator witness checks zero
requests inside success, late refusal and every observed cancellation point;
fixture/input/buffer/error construction happens outside that measured region.

## Borrowed per-file field-ID mapping

`field_mapping::plan_file_fields(selected, original, limits, checkpoint)` returns
an allocation-free `FileFields` plan borrowing both caller-paid `json::Schema`
records. `original` must be the exact captured Schema named by the data file's
Schema ID; `selected` must be the selected Snapshot's Schema. This pure helper
neither proves those source associations nor reads or rewrites a file. It does
not inspect physical Parquet/Arrow descriptors, apply values/casts, execute a
merge, activate PK rows or supply original P/W/native authority.

The plan exposes target-order `reads()` and `merge::Column` slices, original and
selected trimmed-key indices, both borrowed Schemas, an optional target user
sequence index/direction, and successful `charged_work_steps()`. Each original
logical index must later be translated by the native physical checker; it is
not an Arrow ordinal or a target position.

| `FieldRead` | Finite interpretation |
| --- | --- |
| `Identity { file_field }` | Same field ID and scalar type in the original Schema; value rename/reorder is allowed |
| `IntToBigInt { file_field }` | Same ID, original INT to selected BIGINT with unchanged logical nullability |
| `MissingNull` | ID absent from original Schema, selected field nullable, and ID strictly above original `highest_field_id` |
| `Partition { partition_field }` | Position in the stable declared partition tuple; native callers still admit/decode its original BinaryRow |

A selected field absent from the original declaration but at or below its
highest ID refuses; this is a finite sufficient rule, not a general lineage
proof. An original-declared field missing from a physical file **never** becomes
`MissingNull`: physical ID/name/type validation remains the caller's duty.
Same-name re-addition uses the new ID, so old `retired` ID 4 cannot supply new
ID 7. Historical fields dropped from the selected Schema need no target slot.
The later physical checker must validate against original names/types before
mapping into selected order; the helper does not rename original evidence.

Both Schemas require v3, bounded unique ordinary field IDs/names and the four
scalar kinds BOOLEAN/INT/BIGINT/STRING. Original Schema ID and highest-field ID
cannot exceed selected values. An equal Schema ID cannot change the admitted
field layout. Primary/partition identities, names, order, types and nullability
stay stable, with exactly one non-null INT trimmed primary key. All source and
target option keys/values must be equal; this stability check does not admit
unknown native options. Other casts and nullability changes refuse.

Configured sequence requires exactly one existing BIGINT value field and an
explicit `ascending` or `descending`; original/target configuration and field
identity must agree. No sequence configuration returns `None` for Internal.
Empty/multiple/missing/wrong-type fields, missing/unknown directions and partial
configuration refuse. Nullable BIGINT **declarations** can be planned; actual
NULL sequence values, even retracts, remain the native/merge caller's refusal.
No default direction, NULL ordering or internal-sequence replacement is inferred.
The helper supplies no comparator; existing merge semantics retain signed
internal fallback after the user field. Native callers must also keep partition
merge groups separate: bare INT32 keys from partitions A and B are not one key.

| Mapping axis | Hard ceiling; callers may narrow |
| --- | --- |
| Original / selected value fields, primary keys, partition keys | 32 each |
| Field/key/option-key name | 255 B |
| Scalar type text | 1 KiB |
| Options / one option value | 256 / 8 KiB |
| Charged work | 16 Mi steps |

IDs remain sparse identities; no array is allocated by the largest ID. Fixed
inline arrays hold the plan/workspace, and `working_storage_bytes()` quotes the
complete selected `FixedStorage` data Layout (workspace, result and non-capture
budget). Its <=4 KiB test is a source-level fixed-data check, not a machine-stack,
allocator/ABI/RSS or native P/W measurement. Inputs, callback/error captures and
native wrappers remain caller-paid. String comparisons/loops are precharged,
checkpoints preserve the original typed interruption, and no partial plan is
returned. A caller composing files must pass/debit its one remaining cumulative
work allowance rather than reset these limits per file.

The 13 new tests use all four committed reference tables, 13 selected Snapshots
and 35 active-file Schema pairs; they also cover ID 4→7, sparse IDs, unsupported
changes, exact/one-less limits, typed checkpoint interruption and a thread-local
System-allocator zero-request witness. They exercise logical mapping, not Java
replay, physical reader binding, row normalization or native PK/evolution support.
Both leaf `--lib` test modes pass, 125/143 tests including these 13, with no failures
or ignores; both all-target warnings-denied checks pass. Exact source/artifact
scope is in the [verification record](../../docs/research/paimon-field-mapping-pure-verification-20261027.md).

```sh
cargo test -p prisena-paimon --lib --no-default-features --locked --offline --jobs=1 -- --test-threads=1
cargo clippy -p prisena-paimon --all-targets --no-default-features --locked --offline --jobs=1 -- -D warnings
cargo test -p prisena-paimon --lib --no-default-features --features metadata-zstd --locked --offline --jobs=1 -- --test-threads=1
cargo clippy -p prisena-paimon --all-targets --no-default-features --features metadata-zstd --locked --offline --jobs=1 -- -D warnings
```


## Pure conditional PK recipe prerequisite

`pk::plan_primary_key(Input, Limits, checkpoint)` receives the exact selected
Schema, an optional captured Snapshot, **all** selected base+delta records and
separate optional index/changelog roles. It runs `manifest::reconcile` once over
that complete record slice. The caller still proves complete source selection
and pays for all inputs and overlapping construction before entry. The result is
`Admission::Unsupported(Refusal)` or `Admission::PrimaryKey(Recipe)`, not rows.
The Recipe owns bounded column/file vectors and relative data-path Strings;
column fields and DV payload metadata borrow the original caller-owned inputs.

Both profiles require exactly `bucket=1`, `file.format=parquet`,
`file.compression=uncompressed` and `merge-engine=deduplicate`. MOR adds
`write-only=true` for its five-option base profile. Its only optional additions
are the pair `sequence.field=<one BIGINT field>` and
`sequence.field.sort-order=ascending|descending`; no direction is inferred.
DV instead adds `deletion-vectors.enabled=true`, `lookup-compact=radical` and
`lookup-wait=true` for the exact seven-option profile. That branch remains
unpartitioned, internal-sequence and same-original-Schema only. Unknown options,
other engines/codecs and unadmitted selected metadata roles refuse.

The selected logical subset is BOOLEAN/INT/BIGINT/STRING, including NOT NULL,
with one non-null INT trimmed key after partition fields are excluded from the
PK. The existing `field_mapping` helper validates that selected declaration.
MOR may reference earlier nonnegative Schema IDs, but the Recipe does not admit
their compatibility: the caller must capture each exact original Schema and use
the field-ID helper, then validate the actual physical fields against that
original Schema. Rename/reorder/drop, permitted missing-ID NULL and INT-to-BIGINT
mapping are helper decisions, not a name fallback in this recipe. Typed partition
values, separate merge groups, user-sequence values and actual row normalization
remain later reader duties. Paths use the existing bounded partition renderer,
then literal `bucket-0/` plus the ordinary Parquet basename; duplicate rendered
paths refuse. This creates no descriptor or containment proof.

`Input.snapshot=None` requires caller-proven Snapshot absence, no base+delta
records, and genuinely absent index/changelog roles. Even `Some([])` is a
supplied role; ADD/DELETE records that net to zero active files are not absence.
The result keeps the real Schema, `snapshot_id=None` and zero files. A captured
empty Snapshot instead retains `Some(actual_id)`. Neither shape invents Snapshot0,
measures zero physical/logical rows or bypasses later current-Job source fences.

The DV branch delegates to `deletion_association::associate` using that same
reconciliation result. It copies fixed scalar ranges and reborrows payloads from
the original index records, retaining no reference to local reconciliation state.
`KnownAbsent`, complete empty manifests and complete empty payloads stay distinct.
Ranges describe conditional Bitmap32 geometry, not confirmed stored spans or
validated bodies. Native readers still owe held payload members, actual version
and prefix reads, complete CRC/bitmap/cardinality admission and measured file EOF.

| PK recipe axis | Hard ceiling; callers may narrow |
| --- | --- |
| Active data files / selected logical columns | 16 / 32 |
| Data basename / complete relative data path | 255 B / 4 KiB |
| Partition fields through the delegated path policy | 30 |
| Requested recipe result, vector and path capacity | 256 KiB |
| Cumulative recipe work | 128 Mi steps |

The delegated manifest/field/partition/association hard axes still apply.
The one recipe budget covers reconciliation, field planning, DV association,
partition measurement/rendering and output. Delegated calls use its remaining
allowance; DV association's local cap is at most64 Mi steps and directly debits
this same budget. `charged_work_steps` is deterministic policy, not CPU time or
native funding. Composing callers must preserve their original cumulative work
rather than refill it for each file or charge association work twice.

Prepay `working_storage_bytes()` and the bounded requested result before
constructors. The working quote is **1 MiB reconciliation + 4 KiB composition**,
plus the selected `field_mapping` and `deletion_association` working quotes and
the concrete DV scalar/fixed-array tuple Layout. The4KiB term gates the fixed
PK plan plus partition workspace; it is not the whole working request. Result
accounting includes the inline Recipe, exact Vec capacities and every path
String capacity. Geometry/work/output quotes precede those constructors; a later
path-alias refusal or interruption publishes no partial recipe. `Error<E>` keeps
the original owning interruption, including nested manifest/partition failures.
Inputs, callback/error captures, allocator controls and native overlap need their
own original payment; no native cache row/byte/work ceiling is inferred here.

Verification for this source: **163 no-default and 183 `metadata-zstd` unit
tests pass, with zero failures or ignored cases; both all-target Clippy modes
pass with warnings denied.** The [verification record](../../docs/research/paimon-pk-recipe-verification-20261027.md)
binds the actual source/artifacts and retained post-audit evidence. Use the
existing no-default and `metadata-zstd` commands under [Verification commands](#verification-commands).
Earlier component or native results do not verify these new source bytes. This
pure recipe changes no source, FD, issuer, runtime, ledger or plugin routing;
it does not switch the ordinary append path to PK. Native Rows/Preview/Query,
original P/W and the remaining [Paimon stages](../../docs/PAIMON_PLUGIN_PLAN.md)
still require their own integration and acceptance.

The later [current-main composition](../../docs/research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
also executes these four leaf unit/strict commands at `ade0edb7`:163 neutral and
183 metadata-zstd passes,0 failed/ignored, both strict modes PASS. This is new
source-labelled component evidence; the earlier recipe record remains unchanged
and neither result supplies native source/row authority.

## Pure selected-DV association prerequisite

`deletion_association::associate(Input, Limits, charge)` relates complete typed
selected-index evidence to the **original matching** `manifest::SnapshotFiles`
result. The caller must first capture every selected base+delta record, run the
existing reconciliation once over that complete slice, and supply its unchanged
result and complete selected-index role. This module does not reconcile again.
Public `SnapshotFiles` can be handmade; defensive bounds, ADD-kind and duplicate
checks cannot prove capture completeness or source authority. The pure
`pk::plan_primary_key` DV branch delegates here and retains one PK recipe; this
association creates no second recipe, owned path, SDK source/token, namespace
or ledger.

The finite profile requires the seven exact standard-DV options listed in the
[source inventory](../../docs/research/paimon-dv-association-source-identities-20261027.json).
All net-active Level-0 files refuse, whether referenced by an index or not:
ordinary upstream DV batch scans hide them unless separately configured for
merge-on-read. The existing Snapshots2/4/6/8 contain only active levels5/4/3;
their successful association would not qualify Level-0 visibility. Other option
values, unknown controls and index types, DELETE index entries, external/global
metadata and alternate index paths refuse. The wider P5/read-only scope remains
pending; this prerequisite does not silently enable those profiles.

The selected index manifest is already the finalized ADD set under the fixed
upstream writer/reader path. Prior-Snapshot index DELETE replay is unnecessary
for this profile; complete data-manifest reconciliation remains required.
Bucketed index lifecycle keys are raw partition bytes + bucket + index type.
Duplicate lifecycle keys/payload names/range targets refuse even if identical;
Java map replacement order is not imported as authority. Each range must name
exactly one active file in the same raw partition/bucket, preserving its full
original entry index. Same-name level aliases refuse.

A Snapshot with no index reference plus no supplied role is `KnownAbsent`
(including the real seven-option Snapshot2). `Input.snapshot=None` additionally
requires the complete empty reconciliation, zero observed ADD/DELETE counts,
zero `input_storage_bytes`/`work_steps`, absent index and caller-proven absent
changelog. Zero active files after netting alone is insufficient. A referenced
but uncaptured role
refuses. A completely decoded empty manifest is `Complete` with zero payloads.
A payload with `dvRanges=Some([])` instead remains a payload: declared
`rowCount=0`, `fileSize=1`, and Query still owes its actual version byte1.
Null ranges/items/cardinality never become an empty mask. Within the active
ordinal domain, a missing range is known-unmapped; an out-of-domain lookup is a
separate `OutOfRange` error.

Results contain only fixed arrays of at most16 borrowed payload declarations and
16 per-file scalar ranges. Names are normal `index-` basenames and expose only
the requested `index/` + basename byte count. No path is allocated or resolved.
The independent caller still admits Schema/PK/partition/evolution semantics,
physical files, local containment/inode aliases and the original source members.

Metadata geometry is explicitly **conditional Bitmap32**: declarations must be
non-overlapping and tightly cover `[1,declaredFileSize)` if each body uses the
Bitmap32 convention. No confirmed stored span is exposed. Query must actually
read every payload's version byte, read each eight-byte prefix through the same
funded source, call `deletion_vector::inspect_bitmap32_prefix`, and only then use
its returned span for the full frame. CRC, portable bitmap/cardinality and
ordinal bounds still require complete `admit` with actual measured per-file EOF.
Metadata `row_count`, the16384 raw-row ceiling and prefix success are not EOF
measurements. Bitmap64/unknown encoding must refuse at the actual prefix.

| Association axis | Hard ceiling; limits may only narrow |
| --- | --- |
| Active files / selected payloads / total ranges | 16 each |
| Name / raw partition identity | 255 B / 64 KiB |
| Conditional Bitmap32 stored frame / declared cardinality | 65559 B / 16384 |
| Requested fixed result+scalar workspace Layout | 4 KiB; `working_storage_bytes()` gives the selected quote |
| Local deterministic work cap | 64 Mi steps |

The local checked counter is a finite algorithm policy and audit, never funding.
Before each bounded comparison, scalar loop or fixed copy, it first checks that
cap, then calls `charge(steps)`, then performs the work. The callback must debit
and checkpoint the **same original cumulative Work**; no per-file reset or
refill. `charged_work_steps` reports steps already debited, so callers must not
charge them a second time. Original callback causes survive as `Interrupted(E)`.
The original W quote must cover the concrete callback/error/return overlap,
retained metadata, funded frame, mask and native wrappers before constructors;
the inline Layout quote is not native stack, allocator/RSS or full P/W proof.

`working_storage_bytes()` now uses a private concrete `FixedStorage` inventory:
result, Input/Limits/Budget control, actual iterator types (including the owned
seven-option pair array), named scalar/reference/helper values, and one
Range/Payload constructor overlap. It sums mutually exclusive phases without
assuming compiler slot reuse. The4096 value is only the unchanged policy ceiling;
an excessive actual selected Layout refuses. No arbitrary byte allowance remains.
Callback capture/generic error/caller return overlap, hidden compiler/ABI
transients, machine frames/spills and std/intrinsic frames still need the original
caller's separate quote/qualification; these types cannot price them.

This source candidate adds malformed/role/identity/conditional-coverage,
exact/one-less limits, same-account, every-callback and zero-allocation tests.
The metadata-Zstd test decodes all selected actual base+delta/index manifests for
Snapshots2/4/6/8 and compares the independent Java metadata oracle; actual prefix
bytes remain separate from conditional metadata.

The verification history below belongs to the preceding selected-Snapshot
association source. It does not verify this optional-Snapshot follow-up; its
current four-command results are recorded in the [PK recipe section](#pure-conditional-pk-recipe-prerequisite).

The first source freeze (`282e0a39...`) passed the engine-free tree and
143 no-default unit tests with zero failures/ignores, bound to its actual
executable/dep-info/fingerprint. Its no-default strict check then exited101 on
`clippy::collapsible_if`; both metadata-Zstd stages were unrun. A separate source
review found that the original `+256` quote lacked a typed composition. That was
a static finding, not a runtime test failure. The current follow-up replaces the
quote with the concrete inventory and applies the equivalent conditional fold;
its own actual checks now pass:143 no-default and162 metadata-Zstd units, with
zero failures/ignores/filtered, plus warnings-denied all-target Clippy in both
modes. Actual executable/depfile/fingerprint bindings, unchanged original inputs
and the source-bound history are in the
[verification record](../../docs/research/paimon-dv-association-verification-20261027.md).
No native activation or row acceptance is claimed. Original-Open/current-Job DV
source/masking/EOF/account-zero and native qualification remain separate work.
