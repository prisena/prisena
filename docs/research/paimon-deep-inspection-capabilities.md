# Advanced Paimon inspection evidence at the pinned 0.4 revision

- **Status:** Research note, non-normative
- **Researched:** 2026-08-21
- **Ticket:** [Audit advanced Paimon evidence at the pinned 0.4 revision](https://github.com/prisena/prisena/issues/153)
- **Exact dependency:** `paimon` and `paimon-datafusion` `0.4.0` at
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`
- **Scope:** Read-only evidence that can deepen one revision-bound Paimon Table
  Format Target while preserving Prisena's complete Open-time Structure
  Snapshot and guarded-access contracts. This note does not select product
  scope or specify a UI.
- **Source policy:** Primary sources only: this repository's current dependency
  pin and implementation, the exact pinned apache/paimon-rust source, and the
  earlier repository research that audited release `0.3.0`. Upstream source
  links below are immutable links to the pinned commit.

## Executive answer

Prisena can expose substantially more Paimon evidence without changing its
read-only target model. The highest-value facts are already present in the
current Open transaction:

1. The selected Snapshot and Schema files are retained verbatim, but only a
   subset of their fields has a typed projection.
2. Every ordinary Manifest Entry is retained as complete decoder-native JSON
   behind an opaque Retained Value Reference. That retained value includes the
   complete `DataFileMeta` statistics, key bounds, file source, write columns,
   sidecars, row IDs, and raw partition bytes; the production UI does not open
   that value.
3. Open already computes the exact merged active-file identities and asks the
   pinned provider for a complete `Plan`; it discards the plan after deriving
   path witnesses.
4. Open already decodes the selected Index Manifest; it keeps a count and path
   witnesses but discards the typed entries, including deletion-vector ranges
   and global-index metadata.

Those four facts mean that selected-Snapshot/Schema details, a complete
Manifest occurrence ledger, complete native data-file metadata plus
same-Schema typed statistics, active-file state, partition/bucket projections,
the unfiltered provider plan and its
metadata-pruning trace, index entries, and declared deletion-vector ranges can
all be retained during the existing Open without an additional source
traversal. They do increase retained memory and therefore require explicit
versioned budget fields and admission accounting.

Other requested evidence is not free:

- Snapshot/Schema history, branches, tags, cross-schema stat decoding, actual
  deletion-vector positions, and ORC/Avro internal structure require additional
  reads during Open and must enlarge the admitted object closure.
- The full query-specific `ScanTrace`, Paimon's partition formatter, its
  deletion-vector decoder, and its ORC/Avro readers are hidden behind
  crate-private APIs. Some evidence can be reconstructed from public typed
  values, but exact reuse requires a small upstream API change or a separately
  owned Prisena adapter.
- Exact compaction parentage is not represented by Paimon metadata. Levels,
  file source, commit kind, and ADD/DELETE transitions support a truthful
  compaction *account*, but not a file-lineage graph.
- `ScanTrace` is metadata-planning evidence only. It does not report Parquet
  row-group pruning or DataFusion residual filtering and therefore cannot be
  presented as a complete runtime pruning trace.

The workspace pin is explicit in
[`Cargo.toml`](../../Cargo.toml#L22-L26), and `Cargo.lock` resolves both crates to
the same immutable commit. This note is a delta from the prior
[`paimon` 0.3 capability survey](paimon-rust-crate-capabilities.md), not a repeat
of its catalog, registration, or dependency analysis.

## Classification

The matrix uses five classifications. One capability can have more than one
classification because, for example, its metadata can be retained while its
payload still requires a read.

| Mark | Meaning |
| --- | --- |
| **R** | Already retained by the current Session, although it may not be projected in the UI. |
| **O** | Available through a safe Open-time API. It can be added to the retained arena while Open still owns admission and source access. |
| **A** | Requires an additional source read or listing beyond the current retained evidence. It is compatible only if Open admits, bounds, witnesses, and retains it. |
| **H** | Hidden or lossy in the pinned public API. An upstream exposure or Prisena-owned decoder/projection is required for fidelity. |
| **U** | Unsupported or semantically ambiguous; the requested conclusion is not represented by the evidence. |

## Capability matrix

| Evidence area | Classification | Exact finding |
| --- | --- | --- |
| Selected Snapshot fields | **R** | Exact JSON is already retained and shown. Public getters cover every typed field, but the current typed projection omits manifest-list names/size, index manifest, log offsets, watermark, statistics name, properties, and next row ID. |
| Selected Schema fields | **R** | Exact JSON, all fields, keys, and options are retained. Typed version, highest field ID, comment, schema time, effective bucket keys, and option-derived behaviors are not projected. |
| Manifest-list occurrences | **O**, **H** | Open already decodes each base/delta/changelog list and preserves a separate manifest occurrence and role. It drops the declaring list name, occurrence ordinal, partition stats, and row-ID range. The decoded values can be retained with no new read; raw Avro bytes are not returned by `ManifestList::read`. |
| Complete `DataFileMeta` | **R** | Complete decoder-native entry JSON is retained behind an opaque reference. The typed route exposes only a subset and the UI exposes less again. |
| Typed value/key statistics | **R**, **O**, **A**, **H** | Raw key/value stats are retained. Same-schema scalar value stats have a public decoder. Files written under another schema require that exact historical Schema file to be loaded and retained. Java-compatible human formatting is private to `paimon-datafusion`. |
| Active-file resolution | **R**, **O**, **H**, **U** | Prisena resolves the admitted identities and cross-checks them against the provider plan; a containment-rejected entry never becomes a `FileIdentity`, and any resulting provider disagreement disables whole-table Query while retained structure remains inspectable. The plan itself is discarded. Active state is exact within that admitted set, but a one-to-one “this DELETE caused that ADD to disappear” pairing is not defined when occurrences repeat. The dependency's merge helper and kind/bucket getters are crate-private. |
| Partition and bucket decoding | **R**, **O**, **H** | Raw partition `BinaryRow`, bucket, and total bucket count are retained. Public `BinaryRow` access can produce typed values. Open's provider plan already contains the exact bucket path, but Paimon's `PartitionComputer` and Java-cast formatter are private. A remote full path must remain native-only rather than cross IPC. |
| Compaction and LSM evidence | **R**, **O**, **A**, **U** | Commit kind, ADD/DELETE occurrences, level, sequence range, file source, key bounds, and manifest level ranges exist. A separately admitted history can show state transitions. No metadata field records compaction job identity or input-to-output parentage, so exact lineage is unavailable. |
| Changelog artifacts | **R**, **A**, **U** | The bound Snapshot's changelog list and entries are already walked and retained. A multi-Snapshot changelog range needs additional Snapshot and manifest metadata reads; reading the referenced changelog contents needs additional file reads. The API does not synthesize changelog where no artifact was produced. |
| Index Manifest | **O**, **U** | Open already calls the public typed decoder, but keeps only a summary and path witnesses. Full ADD/DELETE entries, partition, bucket, index type, file size/count, DV ranges, and global-index metadata can be retained without another read. The current count includes every occurrence; provider-visible indexes are ADD entries, so “active index count” cannot be inferred from that count. |
| Deletion vectors | **O**, **A**, **H** | Index metadata and the provider plan expose active DV path/range/cardinality. Deleted positions require a bounded range read. The pinned DV decoder is in a private module and its internal reader is crate-private. |
| Open-time scan plan | **O** | The complete unfiltered `Plan` is already produced during provider inventory. Public splits expose Snapshot, partition, bucket, active files, DV metadata, row ranges, and `raw_convertible`; Open currently discards them. |
| Query pruning trace | **O**, **H**, **U** | `plan_with_trace()` is public and can replace the current unfiltered `plan()` call. Query planning also computes a trace, but `PaimonTableScan` keeps it private and exposes only a lossy display string. The trace deliberately excludes reader/runtime pruning. |
| ORC data-file structure | **A**, **H** | Query reading is implemented, but the ORC format reader and metadata builder are crate-private. A structure arena needs an additional guarded ORC metadata read through a separately owned adapter or a new public API. |
| Avro data-file structure | **A**, **H** | Query reading is implemented, but the current private reader reads the entire OCF file into memory. A complete block inventory must traverse every block framing record; a separately owned range-aware adapter may skip payload bytes, so the required byte volume depends on that adapter and still needs an explicit Open budget. |
| Snapshot/Schema history | **A** | Public managers list and load all versions. They read files not in the current selected-revision arena and therefore must be bounded and frozen during Open. |
| Branch/tag selection | **A**, **O**, **U** | Public managers list branches/tags. `copy_with_branch` selects branch-scoped managers but remains mutable-latest; only a subsequent successful `copy_with_time_travel` plus `has_resolved_travel_snapshot()` verification produces a revision-pinned Table. Listing and selecting widen Open's closure. Tag creation/retention metadata is absent or null; branch “create time” is only directory modification time. |
| System-table-like projections | **R**, **O**, **A**, **H** | The pinned integration defines 11 projections, but their builders are private and catalog-routed. Selected-revision `options`, `manifests`, `files`, `partitions`, and `table_indexes` can be projected from current/public evidence. Histories and physical/referenced-size views require broader reads and describe a different, mutable scope. |

## 1. Selected Snapshot and Schema evidence

### Snapshot

The pinned `Snapshot` has typed fields for version, ID, Schema ID, base/delta/
changelog Manifest Lists, changelog-list byte size, Index Manifest, commit user,
commit identifier/kind/time, log offsets, total/delta/changelog record counts,
watermark, statistics file, properties, and next row ID. All have public
getters ([type and fields](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/snapshot.rs#L49-L118),
[getters](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/snapshot.rs#L120-L239)).

Prisena already retains the selected Snapshot file's exact text and exposes it
as authoritative raw evidence. Its typed `PaimonOverview` currently includes
only identity/version, commit identity/kind/user/time, three record counts, and
derived structure counts
([current projection](../../crates/prisena-paimon/src/lib.rs#L2786-L2866)).
Therefore all omitted Snapshot fields are **R**, not new I/O. The `statistics`
field is only a file name in the pinned type; the pinned read path has no public
typed decoder for the referenced statistics artifact, so the name is retained
evidence but its contents are not automatically interpretable.

### Schema

`TableSchema` carries version, ID, fields, highest field ID, partition keys,
primary keys, options, comment, and schema timestamp
([type](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/schema.rs#L38-L54)).
Public accessors cover the structural fields and options
([accessors](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/schema.rs#L89-L143))
plus comment and timestamp
([accessors](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/schema.rs#L590-L610)).

Prisena retains and renders the exact selected Schema JSON and separately
projects fields, primary/partition keys, and sorted options. Version, highest
field ID, comment, timestamp, derived bucket keys, merge engine, changelog
producer, data-evolution flags, and other option-derived behaviors are not
first-class route fields. They can be derived from the already retained Schema
without source access.

### History is different from the selected files

`SnapshotManager::list_all_ids` / `list_all` and `SchemaManager::list_all_ids` /
`list_all` are public
([Snapshot history](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/snapshot_manager.rs#L176-L232),
[Schema history](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/schema_manager.rs#L80-L155)).
They list and read files outside the currently selected pair. A history arena is
therefore **A**: Open must first bound the version count and bytes, admit each
positive object revision (and any required absence observations), and retain the
result. Calling these managers after Session publication would violate the
zero-source-I/O structure-route contract.

## 2. Manifest occurrences and complete data-file evidence

### What the Manifest List exposes

`ManifestList::read` returns the full `Vec<ManifestFileMeta>` but does not return
the source Avro bytes
([reader](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/manifest_list.rs#L23-L37)).
Each meta includes manifest name/size, ADD/DELETE counts, binary partition
statistics, Schema ID, bucket range, LSM-level range, and row-ID range
([fields and getters](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/manifest_file_meta.rs#L22-L185)).

The current walk already knows which selected Snapshot field declared each
list, and it creates a separate manifest record for every base, delta, or
changelog occurrence
([walk](../../crates/prisena-paimon/src/lib.rs#L1625-L1692)). It currently
retains the manifest role and most scalar meta fields, but drops:

- the declaring Manifest List file name and list occurrence ordinal;
- the partition-stat min/max/null vectors;
- minimum and maximum row ID.

All are **O** because the decoded `ManifestFileMeta` is already in hand during
Open. The same physical Manifest artifact can occur more than once; a detailed
model must keep occurrence identity separate from artifact identity. The
current decoder cache correctly avoids interpreting a repeated physical
artifact twice, while the route still keeps each occurrence.

Raw Manifest List or Manifest Avro bytes are **H/A**. `ManifestList::read` and
`Manifest::read` own their source read and return only decoder-native values
([Manifest reader](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/manifest.rs#L26-L60)).
The lower-level fast Avro decoder is crate-private. Retaining raw bytes would
require another read or an upstream `read_from_bytes`/read-with-bytes seam. Raw
Avro is not required for complete semantic evidence if the pinned decoder type
and revision are labelled accurately.

### Complete `ManifestEntry` is already retained

The pinned `ManifestEntry` contains ADD/DELETE kind, raw partition, bucket,
total bucket count, version, and `DataFileMeta`. Only partition, total buckets,
and file have public accessors; kind and bucket remain crate-private
([type and visibility](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/manifest_entry.rs#L54-L143)).
Prisena uses the type's derived serde representation for those two hidden
values rather than parsing debug text
([current adapter](../../crates/prisena-paimon/src/lib.rs#L2489-L2503)).

More importantly, Open serializes every complete decoder-native
`ManifestEntry` to normalized JSON, interns duplicate byte-identical values,
retains the complete bytes under an opaque reference, and exposes bounded
windows without source I/O
([retention](../../crates/prisena-paimon/src/lib.rs#L1920-L1984),
[bounded projection](../../crates/prisena-paimon/src/lib.rs#L645-L670)). The
typed `PaimonManifestEntry` already carries the opaque reference and a 64-byte
preview, but the Paimon structure UI does not request or render the complete
value. This is **R**.

### What “complete data-file statistics” means

`DataFileMeta` publicly exposes all physical metadata: file name/size/row
count; min/max key; key and value `BinaryTableStats`; min/max sequence number;
Schema ID and level; extra files; creation time; delete-row count; embedded
index; file source; dense-stat columns; external path; first row ID; and write
columns
([fields](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/data_file.rs#L39-L125)).
`BinaryTableStats` exposes its raw min/max `BinaryRow` bytes and per-position
nullable null counts
([statistics](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/stats.rs#L46-L99)).

Current retained native JSON therefore already contains more evidence than the
typed/UI entry, including:

- full min/max key bytes rather than lengths;
- key-stat and value-stat min/max/null vectors;
- numeric file source (`0 = APPEND`, `1 = COMPACT`);
- `write_cols`, in addition to the already typed `value_stats_cols`;
- the full embedded index bytes, not only their length.

The pinned helper `DataFileMeta::value_stats_for_field` safely decodes one
field when the file Schema ID exactly matches the supplied current Schema; it
returns unknown for missing, malformed, cross-Schema, invalid-null-count, or
inverted bounds
([decoder and fail-open rules](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/data_file.rs#L208-L273)).
`BinaryRow::get_datum` is public for scalar logical types
([typed row decode](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/binary_row.rs#L329-L384)).

For a file whose `schema_id` differs from the selected Snapshot Schema, complete
typed stats need that exact historical Schema. The provider inventory currently
witnesses the `schema-{id}` path for each active file but does not retain its
content; inactive and changelog occurrences do not receive that witness
([current inventory preparation](../../crates/prisena-paimon/src/lib.rs#L2041-L2058)).
Loading and retaining those Schemas is **A**. It must happen during Open before
stats are called complete. Reporting `None` from the same-Schema helper as “no
min/max” would be wrong; it means unknown under that decoding context.

The DataFusion `$files` implementation demonstrates a fuller cross-Schema
projection: it loads each file's Schema, maps fields by stable field ID, handles
dense stats, and formats null/min/max maps
([implementation](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/system_tables/files.rs#L211-L325)).
Those formatter helpers are private to `paimon-datafusion`; exact Java-style
strings are **H**, although Prisena can project typed values directly from
public `BinaryRow`/`Datum` without depending on that presentation.

## 3. Active files, partitions, buckets, compaction, and LSM evidence

### Active file set

Paimon's active identity is not just a path. It includes partition bytes,
bucket, level, file name, extra files, embedded index, and external path
([identifier](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/manifest_entry.rs#L23-L51)).
The scan collects all DELETE identities first and then retains ADD identities
not in that set; this is order-independent and preserves an in-place level
upgrade with the same file name
([scan merge semantics](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/table_scan.rs#L488-L513)).

Prisena applies those set semantics to every admitted identity, retains that
active identity set, counts active data files/bytes, and cross-checks the result
with the exact pinned provider. A containment-rejected occurrence never becomes
a `FileIdentity`, and any disagreement with the provider inventory fails the
Query-admission gate closed while retained structure remains inspectable
([active merge](../../crates/prisena-paimon/src/lib.rs#L1987-L2021),
[provider comparison](../../crates/prisena-paimon/src/lib.rs#L2252-L2339)).
The per-occurrence route communicates inactive ADD and DELETE cases only through
`drillIn` terminal text; active/inactive/cancelled is not a first-class field.
That field can be projected from **R** evidence.

The public provider route is also useful: `with_scan_all_files().plan()` yields
the final active `Plan`. Current Open invokes it and discards the plan after
extracting witnesses. Retaining it is **O**, with no additional metadata
traversal. `Plan` exposes its splits
([Plan](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/source.rs#L1280-L1303));
each `DataSplit` exposes the exact Snapshot ID, partition `BinaryRow`, bucket,
bucket path, total buckets, active `DataFileMeta` values, per-file deletion
metadata, row ranges, and raw-convertibility
([split API](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/source.rs#L478-L569)).

Active state is exact, but exact causal pairing is **U**. Set semantics do not
define which duplicate DELETE occurrence “cancelled” which duplicate ADD
occurrence. A route can truthfully say that an identity is absent because a
matching DELETE exists, not invent one-to-one lineage.

### Partition values and paths

Current routes retain and show the serialized partition bytes, bucket, and
total bucket count; partition values remain hex and partitioned Parquet drill-in
is deliberately unavailable
([entry projection](../../crates/prisena-paimon/src/lib.rs#L2520-L2568)).
The selected Schema identifies the ordered partition fields, and public
`BinaryRow::from_serialized_bytes` plus `get_datum` can decode scalar values.
That makes a typed partition-value map **O** with no source I/O.

Paimon's exact partition-value/path formatter is `PartitionComputer`, but it is
crate-private
([visibility and behavior](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/partition_utils.rs#L34-L112)).
Two alternatives remain evidence-correct:

1. retain the provider plan's already computed `bucket_path` for native path
   resolution and mint only an opaque File Reference; or
2. project typed partition values from public `Datum` without claiming they are
   the exact Java directory spelling.

For remote tables, the full `bucket_path` is an internal object address and
must not cross IPC. It is useful to mint/validate an opaque reference, not as a
user-facing object key. The public
`list_partitions_from_file_system(&pinned_table)` returns decoded partition
specs and revision-correct active aggregates, but it rereads both Manifest Lists
and all Manifests
([implementation](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/catalog/partition_listing.rs#L32-L116)).
Calling it in addition to the existing walk is **A**; projecting from retained
entries is cheaper and preserves one interpretation of each artifact.

### Compaction and LSM

Available evidence is strong but not genealogical:

- `Snapshot::commit_kind` distinguishes APPEND, COMPACT, OVERWRITE, and
  ANALYZE
  ([enum](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/snapshot.rs#L22-L45));
- `DataFileMeta.level`, min/max sequence numbers, key bounds, delete-row count,
  and `file_source` are retained;
- Manifest List meta has min/max levels;
- base/delta occurrences retain ADD/DELETE transitions;
- `FileSource` defines APPEND `0` and COMPACT `1`, but the enum itself is not
  re-exported from `paimon::spec`
  ([enum](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/manifest_common.rs#L20-L37)).

Levels have real read semantics: compacted non-level-0 files on one level with
no delete rows can be raw-convertible, while level-0 or cross-level overlap
requires sectioning/merge
([split semantics](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/merge_tree_split_generator.rs#L359-L409)).

No `Snapshot`, `ManifestEntry`, or `DataFileMeta` field records a compaction job
ID or output-to-input file parentage. Comparing retained histories can show
that files disappeared/appeared, level changed, and the Snapshot was COMPACT;
it cannot prove exact ancestry. That boundary should remain explicit.

## 4. Changelog, Index Manifest, and deletion-vector evidence

### Changelog artifacts

The selected Snapshot can name a changelog Manifest List and its declared byte
size/count. Current Open walks that list, labels its manifest occurrences
`changelog`, and retains complete entries. This is already **R** metadata.

The public incremental API adds range semantics: `IncrementalScanMode::Changelog`
reads existing changelog artifacts in `(start_exclusive, end_inclusive]`, skips
OVERWRITE Snapshots and Snapshots without a changelog list, and explicitly does
not generate changelogs
([mode contract](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/incremental_scan.rs#L21-L44),
[planner](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/incremental_scan.rs#L312-L340)).
A multi-Snapshot changelog view is **A** because planning it loads additional
Snapshots, Manifest Lists, and Manifests to form referenced `DataSplit` and
`DataFileMeta` values. It does not read data-file contents until a row or child
inspection is requested. Absence of a changelog artifact is not evidence that
no logical changes occurred; it can also mean the configured producer did not
materialize one.

Current active-file resolution intentionally excludes changelog occurrences,
so their underlying files do not receive Parquet drill-in references. Their
metadata is retained, but file content/format structure needs an explicitly
admitted child capture.

### Index Manifest

`IndexManifest::read` returns public `IndexManifestEntry` values containing
ADD/DELETE kind, partition, bucket, version, and complete `IndexFileMeta`
([public decoder and entry](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/index_manifest.rs#L81-L168)).
`IndexFileMeta` exposes index type, file name/size/row count, ordered
data-file-to-DV ranges, and global-index row coverage/field IDs plus raw index
and source metadata
([types](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/spec/index_file_meta.rs#L23-L86)).

Current Open already decodes these entries. It then:

- increments `index_file_count` for every accepted Index Manifest occurrence,
  including DELETE entries;
- witnesses only ADD index paths for later provider reads; and
- discards every decoded entry before publishing the Session
  ([current walk](../../crates/prisena-paimon/src/lib.rs#L2571-L2644)).

Consequently the current `indexFileCount` is an occurrence count, not a live
index count, and must not be labelled as the active index set. The pinned scan
path admits only ADD Index Manifest entries for an active consumer
([scan predicate](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/table_scan.rs#L408-L446)).
Retaining the complete entries, labelling provider-visible ADD entries, and
projecting DV/global-index metadata are **O** with no extra source read. Actual
index-file payloads remain separate, format-specific source reads.

### Deletion vectors

Two metadata planes are public:

1. Index entries declare, for each data-file name, DV offset, length, and
   optional cardinality.
2. Active `DataSplit`s expose the resolved `DeletionFile` beside each active
   data file, with path, offset, length, and cardinality
   ([DeletionFile](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/source.rs#L410-L460),
   [split association](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/source.rs#L521-L568)).

Both can be retained from the existing Open work. Actual deleted row positions
are **A**: they require a guarded read of the declared range from the index
file. The implementation's `DeletionVector` can report cardinality and iterate
positions after decoding
([decoded API](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/deletion_vector/core.rs#L21-L85)),
but the `deletion_vector` module is private at the crate root and
`DeletionVectorFactory::read` is crate-private
([crate visibility](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/lib.rs#L28-L41),
[reader visibility](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/deletion_vector/factory.rs#L35-L76)).
An external caller cannot reuse it at this revision.

There is also a fidelity limit: `DeletionVector::read_from_bytes` validates
length and magic but explicitly skips the stored CRC
([decoder](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/deletion_vector/core.rs#L124-L195)).
Even if that decoder becomes public, Prisena must not claim checksum
verification unless it performs one.

## 5. Scan planning and pruning evidence

### The unfiltered Open-time plan is already available

Current provider inventory calls:

```text
pinned.new_read_builder().new_scan().with_scan_all_files().plan()
```

and then walks the returned splits only to collect active identities, data/
sidecar paths, referenced Schemas, and DV paths
([current inventory](../../crates/prisena-paimon/src/lib.rs#L2252-L2331)).
Retaining a bounded projection of that plan is **O**, not a second traversal.
It can answer:

- which partition/bucket splits the selected Snapshot produces;
- which active files and DVs belong to each split;
- row-ID ranges and `raw_convertible` state;
- declared and merged row-count availability.

Switching the existing call from `plan()` to `plan_with_trace()` returns the
same plan plus public typed metadata-pruning counters
([public entry point](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/table_scan.rs#L1056-L1105)).
That unfiltered trace is useful as Open/inventory evidence. It is not evidence
for a later SQL predicate.

### Query-specific trace is computed but hidden

`ScanTrace` is public and non-exhaustive. It records Snapshot, base/delta
Manifest counts, manifest and entry pruning by partition/bucket/level/row
range/data stats/cross-Schema stats, data-evolution groups, split candidates,
limit early-stop, final splits/files, and the limit
([fields](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/scan_trace.rs#L22-L57)).
The type explicitly states that it covers metadata planning only and excludes
Parquet row-group pruning and DataFusion residual filters.

`PaimonTableProvider::scan` computes the query-specific typed trace while
translating the actual DataFusion filter and building the physical scan
([provider planning](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/table/mod.rs#L423-L470)).
However, `PaimonTableScan.scan_trace` is private and has no getter. Its
`DisplayAs` representation prints only a subset of the counters
([private field](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/physical_plan/scan.rs#L742-L781),
[lossy display](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/physical_plan/scan.rs#L1180-L1217)).

Prisena's existing engine-native Raw Plan may therefore contain a textual
`trace=...` fragment, but extracting it would be parsing presentation and would
still lose typed counters. A complete query-specific trace is **H** until the
integration exposes a getter/observer or Prisena owns an equivalent one-pass
planning seam. Replanning the same query merely to obtain a trace would add
metadata reads, can observe drift, and is not the evidence produced by the
executed physical plan.

No version of this trace can answer total runtime pruning. ORC stripe pruning,
Parquet row-group/page pruning, decoder row selection, deletion-vector row
filtering, DataFusion runtime filters, and residual filtering need their own
execution metrics if the product later decides to show them.

## 6. ORC and Avro data-file structure

The pinned dependency supports querying `.orc` and `.avro` data files. Its
format dispatch includes both extensions, and it promises exact residual
filtering for both
([format dispatch](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/mod.rs#L55-L86),
[reader selection](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/mod.rs#L161-L217)).
That is query capability, not structure-inspection API.

### ORC

The internal ORC reader creates an `orc_rust::ArrowReaderBuilder`, whose file
metadata includes root type and Stripe metadata; the implementation uses those
values for projection and row selection
([reader](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/orc.rs#L33-L88)).
`OrcFormatReader`, its `OrcFileReader` adapter, and the format-reader trait are
crate-private. Paimon exposes rows through `TableRead`, not an immutable ORC
structure arena. Therefore ORC structure is **H/A**: it needs either a public
metadata seam upstream or a Prisena-owned ORC adapter that performs bounded,
guarded footer/Stripe reads during Open and retains the result.

### Avro

The pinned Avro reader is also private and explicitly reads `0..file_size`, then
deserializes every record into memory before producing batches
([reader](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/avro.rs#L38-L95)).
The pinned reader exposes no footer/block inventory and discovers records by a
sequential whole-file read. A complete block-level structure arena must traverse
every block framing record, but a separately owned range-aware adapter could
skip payload bytes rather than materialize the whole file. It remains **A/H**:
the adapter's framing, range, byte, record, and block costs must be admitted or
explicitly degraded. Reusing the current query reader does not solve structure
retention because it returns rows and does not expose header/block offsets as a
public product.

Current Prisena recognizes ORC and Avro extensions and retains their Manifest
metadata, but only Parquet active files receive a retained child structure
arena. That boundary is visible in
[`finalize_active_files`](../../crates/prisena-paimon/src/lib.rs#L2060-L2087).

## 7. Branch, tag, and historical selection

The pinned public APIs are sufficient to *select* an immutable read target:

- `BranchManager::list_all` lists branch names
  ([API](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/branch_manager.rs#L111-L142));
- `TagManager::list_all` returns `(name, Snapshot)` pairs
  ([API](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/tag_manager.rs#L98-L155));
- `Table::copy_with_branch` selects branch-scoped Schema/Snapshot managers but
  deliberately clears any travel Snapshot, so the result still follows that
  branch's mutable latest state
  ([API](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/mod.rs#L452-L488));
- `copy_with_time_travel` selects Snapshot ID, tag, timestamp, watermark, or
  version and switches to the selected Schema
  ([API and silent-fallback caveat](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/mod.rs#L414-L449)).

Branch selection and immutable Revision selection are therefore two distinct
steps. After selecting the branch, a caller must successfully apply
`copy_with_time_travel`, check `has_resolved_travel_snapshot()`, and compare the
exact returned Snapshot/Schema before publication. The silent-fallback caveat
remains load-bearing; current Prisena performs that check for main/latest.

Current product code hardcodes `main` and selects latest during Open
([branch boundary](../../crates/prisena-paimon/src/lib.rs#L54-L56),
[remote selection](../../crates/prisena-paimon/src/remote.rs#L31-L119)).
Branch/tag/history discovery is **A** because it adds listing and JSON reads
before a selection can be bound. It remains compatible with the one-target,
read-only model only when Open freezes the resulting branch/tag/Snapshot/Schema
identity and admits the complete selected descendant closure. A later lazy
history expansion cannot borrow the Session's structure route because remote
Preview/Query may not add objects that Open did not admit
([current closure warning](../../crates/prisena-paimon/src/remote.rs#L121-L124)).

Two fields are not reliable history facts at this revision:

- the branches system table derives “create time” from branch-directory
  modification time, not typed branch metadata
  ([implementation](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/system_tables/branches.rs#L100-L114));
- the tags system table returns null `create_time` and `time_retained` values
  ([tag projection](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/system_tables/tags.rs#L41-L61),
  [null materialization](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/system_tables/tags.rs#L100-L120)).

They must be labelled unavailable/observed filesystem time rather than invented
as authoritative lifecycle history.

## 8. System-table-like projections

The pinned DataFusion integration registers 11 system-table suffixes:
`branches`, `files`, `manifests`, `options`, `partitions`,
`physical_files_size`, `referenced_files_size`, `schemas`, `snapshots`,
`table_indexes`, and `tags`
([registry](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/integrations/datafusion/src/system_tables/mod.rs#L45-L75)).
The whole module and its builders are crate-private; public routing occurs
through `PaimonCatalogProvider` and requires an `Arc<dyn Catalog>`. Prisena's
bare, catalog-free, caller-Operator Table cannot register these providers
directly.

That limitation does not make every projection unavailable. Classify them by
evidence scope:

| Projection | Evidence source and contract status |
| --- | --- |
| `options` | **R**. Exact selected Schema options are already projected. |
| `manifests` | **R/O**. Current retained occurrences are richer because they preserve base/delta/changelog role; add partition stats and row-ID bounds during Open. The upstream system table merges the three lists and loses role. |
| `files` | **R/O/A**. Active provider plan and native entries are already available. Cross-Schema typed stats require the referenced historical Schemas. |
| `partitions` | **O/A**. Aggregate retained active entries and decode their partition rows, or call the public pinned filesystem helper at the cost of rereading metadata. Catalog audit fields are not available without a catalog. |
| `table_indexes` | **O**. Retain the Index Manifest entries already decoded by Open. |
| `snapshots`, `schemas`, `tags`, `branches` | **A**. Version/name listings and each selected JSON/status must be captured and bounded during Open. |
| `physical_files_size` | **A**, different semantic plane. It recursively lists physical manifest/data/index directories, including mutable physical state rather than one selected revision. |
| `referenced_files_size` | **A**, different semantic plane. It walks all Snapshots across main, tags, and branches and reports deduplicated storage protected from cleanup, not selected-Snapshot structure. |

The last two collectors are public in `paimon::table::referenced_files`, but
their own contracts confirm the wider scope
([recursive physical listing](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/referenced_files.rs#L618-L753),
[all-Snapshot referenced scope](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/referenced_files.rs#L18-L59),
[public collector description](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/table/referenced_files.rs#L162-L180)).
They cannot be relabelled as revision-bound evidence merely because they are
read-only.

## 9. Contract-safe seams exposed by the audit

These are capability facts for later decision tickets, not product-scope
decisions.

### Can be retained in the existing Open traversal

- all selected Snapshot and Schema typed fields;
- Manifest List file/occurrence identity, partition stats, and row-ID range;
- typed projections from the complete native Manifest Entry values;
- first-class active/inactive state and the already generated provider Plan;
- a typed unfiltered `ScanTrace` by using `plan_with_trace` in the existing
  provider-inventory call;
- exact partition values decoded from retained bytes, while keeping full paths
  native-only;
- complete Index Manifest entries, provider-visible ADD indexes, declared DV
  ranges, and global-index metadata.

Every retained collection still needs an explicit count/byte budget and must be
included in the Session retained-account measurement. “No additional source
read” does not mean “unbounded.”

### Requires a larger Open-time closure

- the exact historical Schemas referenced by active/visible files;
- Snapshot/Schema history, branch names/heads, and tags;
- actual DV bitmap bytes/positions;
- changelog data-file child structure;
- ORC footer/Stripe structure and Avro OCF header/block structure;
- all-Snapshot physical/referenced storage summaries.

For remote sources, every new read must enter the same positive/negative object
closure and use the same guarded Operator; no structure route may later ask the
WebView for a bucket, prefix, key, or range.

### Pinned API gaps worth reporting upstream

The audit found narrow API visibility gaps rather than missing read semantics:

1. public `ManifestEntry::kind()`, `bucket()`, and `version()` accessors;
2. a public, typed partition-value projection (or public `PartitionComputer`)
   that does not force consumers to copy Java formatting rules;
3. a public DV decode/read seam over caller-supplied bytes or `FileRead`;
4. a public `PaimonTableScan::scan_trace()` accessor or planning observer;
5. a catalog-free public system-table/provider builder over an already resolved
   `Table`, if downstream consumers are expected to reuse those projections;
6. public read-only ORC/Avro metadata adapters, distinct from row readers.

None is required to keep querying correct. They determine whether deeper
inspection reuses one canonical decoder or owns a carefully tested adapter.

## 10. Claims the evidence cannot support

Even after all feasible captures above, the following claims would remain
unsupported:

- exact input-file-to-output-file compaction lineage or compaction job history;
- a changelog for a Snapshot that did not materialize a changelog artifact;
- authoritative tag retention/create time at this pinned revision;
- a complete runtime pruning account from `ScanTrace` alone;
- ORC/Avro structure without actually reading their metadata/container;
- “current table state” after Open. A Session is intentionally evidence for its
  bound revision; a later commit belongs to Open Latest Revision.

That boundary is the main result of this audit: deeper Paimon inspection is
technically broad, but it remains truthful only when every route says whether
its evidence was retained from the selected Open, captured from an explicitly
larger Open-time closure, derived from a query's executed plan, or unavailable
in the format metadata.
