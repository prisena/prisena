# Paimon metadata leaf

`prisena-paimon` is a shell-free format-protocol leaf. Its declarations and
manifest file recipe are independent of native paths, SDK sources, Sessions,
Arrow/DataFusion, workers and application capabilities. The owning scope and
execution stages are [the Paimon plan](../../docs/PAIMON_PLUGIN_PLAN.md);
[PLUGINS.md](../../docs/PLUGINS.md) owns integration and authority.

This P2 source implements metadata protocols. The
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
`row_count == -1` preserves the official unknown sentinel. Partition and key
BinaryRow bytes stay opaque; this leaf does not turn them into values or paths.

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
These tests perform no Paimon data/DV decoding or SQL. The original signed
compaction delta, same-name level promotion, old/new per-file Schema IDs and
nonempty versus empty successor DV declarations remain separate cases.
