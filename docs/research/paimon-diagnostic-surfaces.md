# Apache Paimon read-only diagnostic surfaces and vocabulary

- **Status:** Research note, non-normative; no Prisena product or implementation
  decision is made here.
- **Researched:** 2026-08-21.
- **Ticket:** [Survey Apache Paimon read-only diagnostic surfaces and
  vocabulary](https://github.com/prisena/prisena/issues/151).
- **Upstream reference point:** Apache Paimon `master` at
  [`ddddf73dbbea8463e0d739de97a451de1f16ea14`](https://github.com/apache/paimon/tree/ddddf73dbbea8463e0d739de97a451de1f16ea14).
  The `master` documentation describes capabilities that may be newer than a
  released engine or a particular language binding.
- **Source policy:** Apache Paimon documentation, format specification, and
  source only. All source links below are pinned to the reference commit.

## Executive summary

The durable unit of table state is a **snapshot on a branch**, not a directory
listing and not the `LATEST` hint file. A snapshot points to one schema and to
the manifest lists which describe the table's physical file graph. Replaying
ordered manifest `ADD` and `DELETE` entries produces the live file set. Reading
those files under the table's merge semantics produces logical rows. Apache
Paimon's specification explicitly says that `EARLIEST` and `LATEST` are only
potentially inaccurate hints, while successful creation of a snapshot file is
the visibility point. [Snapshot specification](https://paimon.apache.org/docs/master/concepts/spec/snapshot/)

Paimon exposes four different kinds of read-only evidence. They should remain
visibly distinct in any diagnostic vocabulary:

| Evidence class | Examples | What it is authoritative for |
| --- | --- | --- |
| Persisted format authority | schema JSON, snapshot JSON, manifest lists and manifests, data/changelog/index files, tag/branch/consumer metadata | The bytes and identities that define a selected revision and its physical artifacts |
| Paimon-owned projection | `$snapshots`, `$schemas`, `$files`, `$partitions`, `$table_indexes`, and the other system tables | A canonical Paimon interpretation of persisted metadata; many rows are normalized or aggregated rather than raw artifacts |
| Read-time derivation | a scan `Plan`, pruning funnel, split list, level histogram, estimated row counts | What one planner invocation derived for one snapshot, predicate, projection, limit, and set of options |
| Data observation | an ordinary table read, `$audit_log`, `$binlog`, or file-format-native inspection | Logical rows, produced changes, or physical file internals actually read from data/index files |

The largest semantic traps are:

1. Snapshot record counts and data-file row counts are **physical, unmerged
   record counts**, not necessarily `COUNT(*)`.
2. Snapshot `commitKind`, snapshot `operation`, manifest file `ADD`/`DELETE`,
   primary-key row `_VALUE_KIND`, and changelog `rowkind` describe different
   layers.
3. A partition is a user-keyed logical slice; a bucket is a physical
   distribution and LSM unit inside a partition. A bucket id is not a bucket
   count.
4. Compaction rewrites physical files and levels. It is not proof of a logical
   user mutation, and `COMPACT` is not a row changelog kind.
5. Manifest statistics, per-data-file indexes, table indexes, primary-key
   indexes, global indexes, and file-format-native indexes are separate index
   and pruning layers.
6. A scan plan is metadata-derived intent. It is not execution telemetry and
   does not prove how many bytes or rows were actually read.

## 1. The authoritative state graph

### 1.1 Schema

A schema file is versioned from id `0`. It contains stable field ids, field
names and types, partition keys, primary keys, options, comment, and update
time. Field ids are the basis for schema evolution. Partition-key and
primary-key definitions are not mutable through ordinary schema evolution.
Updating a schema creates a new schema file; old schema files may still be
needed by old data files and should not be inferred dead merely because a
newer schema exists. [Schema specification](https://paimon.apache.org/docs/master/concepts/spec/schema/)

For a selected revision, `snapshot.schemaId` is the authoritative schema
binding. The numerically highest schema file is only *usually* the latest
schema, and a data file also retains the schema id under which it was written.
The `$schemas` system table is therefore a history surface; joining it to
`$snapshots` by `schema_id` answers which fields belonged to a particular
snapshot. [System tables: schemas](https://paimon.apache.org/docs/master/concepts/system-tables/#schemas-table)

Do not conflate:

- the table's newest schema with a selected snapshot's schema;
- a selected snapshot's logical schema with a data file's write schema;
- a column's current name with its stable field id;
- table options stored in a schema with connector defaults not explicitly
  stored in that schema.

### 1.2 Snapshot

Every successful commit creates a continuous numeric snapshot id starting at
`1`; newer snapshots may also carry a UUID identifying the complete immutable
snapshot, while snapshots written by older versions can have no UUID. The
snapshot JSON binds:

- `schemaId`;
- `baseManifestList`, which carries changes from previous snapshots;
- `deltaManifestList`, which carries new file changes in this snapshot;
- optional `changelogManifestList`;
- optional `indexManifest`;
- `commitUser`, writer version, `commitIdentifier`, `commitKind`, commit time,
  log offsets, watermark, statistics and properties;
- `totalRecordCount`, `deltaRecordCount`, optional
  `changelogRecordCount`, and optional `nextRowId`;
- optional logical `operation`, such as `WRITE`, `DELETE`, `UPDATE`, or
  `MERGE`.

These fields are directly defined by the [snapshot format
specification](https://paimon.apache.org/docs/master/concepts/spec/snapshot/)
and the pinned [`Snapshot` API model](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-api/src/main/java/org/apache/paimon/Snapshot.java#L37-L204).

The record-count fields are explicitly counts over live **data-file records
before logical merging**. They are not a logical row count. Dedicated-format
columns may even make one logical row contribute records to more than one
physical file. Use a logical read such as `COUNT(*)` when the question is
"how many rows does this snapshot return?"

One writer commit may create an incremental snapshot and a compaction snapshot,
so snapshot count is not transaction count and snapshot id is not a business
version number. [Basic consistency guarantees](https://paimon.apache.org/docs/master/concepts/basic-concepts/#consistency-guarantees)

### 1.3 Manifest list, manifest, and live file set

A manifest list is an Avro list of manifest-file metadata: file name and size,
added/deleted-file counts, schema id, and partition min/max statistics. The
partition statistics allow an entire manifest file to be skipped before its
entries are decoded. A data manifest then contains ordered entries with:

- manifest `_KIND`: file `ADD` or `DELETE`;
- partition value, bucket id, and total bucket count at write time;
- a `DataFileMeta` record.

The same physical file may be added or deleted multiple times; the last ordered
version wins. Consequently, neither a raw directory walk nor a single delta
manifest is the current file set. The base and delta manifests for the selected
snapshot must be interpreted together under Paimon's ordering rules. [Manifest
specification](https://paimon.apache.org/docs/master/concepts/spec/manifest/)

`DataFileMeta` is the durable per-file evidence for file name and size, physical
record count, min/max key, key/value min/max/null statistics, min/max sequence
number, write schema id, LSM level, extra files, creation time, delete-row
count, embedded file index, file source, columns with value stats, optional
external path, first row id, and written columns. The pinned source model makes
the full field set explicit. [`DataFileMeta`](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/io/DataFileMeta.java#L55-L117)

Several similarly named fields answer different questions:

- manifest `_KIND` says whether a **file reference** is added or deleted;
- `file_source` says whether a live data file originated from an append or a
  compaction;
- data-file `deleteRowCount` counts delete-kind records stored in a primary-key
  file; the format defines `rowCount = addRowCount + deleteRowCount`;
- deletion-vector cardinality counts physical positions masked in another data
  file;
- none of those is automatically the number of logical rows removed from the
  selected table state.

### 1.4 Data and changelog files

Paimon groups data files by partition and bucket and supports Parquet, ORC, and
Avro data-file formats. An append-table file contains table value columns. A
primary-key file additionally carries merge evidence: optional `_KEY_...`
columns, `_VALUE_KIND`, and `_SEQUENCE_NUMBER`. `_VALUE_KIND` marks a stored
primary-key record as add or delete; `_SEQUENCE_NUMBER` participates in update
ordering. [Data-file specification](https://paimon.apache.org/docs/master/concepts/spec/datafile/)

A changelog file uses the same physical row layout as a data file but has a
different semantic role: it records changes produced for streaming consumers.
It is referenced through `changelogManifestList`, not through the selected
snapshot's ordinary live-data file set. File-format-native structure—Parquet
row groups/pages, ORC stripes/row indexes, or Avro blocks—is below Paimon's
manifest model. It is valid physical evidence, but should be labelled as
**format evidence**, not as a Paimon snapshot, manifest, or index projection.

Current multimodal layouts add independently stored physical artifact families:
dedicated column storage can place payloads in `.blob` files, and vector storage
can place vectors in `.vector.vortex` files. These are neither ordinary
Parquet/ORC/Avro row files nor index-manifest entries, and a later physical-detail
decision must classify their structure and access separately.
([BLOB layout](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/docs/docs/multimodal-table/blob.mdx#L47-L71),
[vector layout](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/docs/docs/multimodal-table/vector.mdx#L51-L73))

## 2. Canonical system-table inventory

Apache Paimon Core currently registers nineteen table-scoped system-table
names and four catalog-scoped global system tables. The pinned
[`SystemTableLoader`](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/SystemTableLoader.java#L42-L95)
is the canonical inventory. System tables are read-only Paimon projections;
they should not be described as the raw JSON/Avro artifacts they interpret.

### 2.1 Revision, schema, and retention surfaces

| Surface | Question it answers | Evidence status and caveats |
| --- | --- | --- |
| `$snapshots` | Which snapshots exist, when and how were they committed, which schema and manifest lists do they bind, and what physical record deltas did they report? | Canonical projection of persisted snapshot JSON. Counts remain physical/unmerged. A `commitKind` is a commit category, not a row operation. |
| `$schemas` | Which schema versions, fields, keys, options, comments, and update times exist? | Canonical projection of schema JSON. Join by `schema_id`; do not select "largest id" when diagnosing an older snapshot. |
| `$options` | Which options were explicitly persisted through DDL for the selected table? | It deliberately omits unspecified defaults, so it is not by itself a complete effective-configuration view. |
| `$tags` | Which named retained snapshots exist, and what snapshot/schema/commit metadata and branches are associated with each? | Projection of tag metadata. A tag is a retention-bearing name for a snapshot, not a mutable history line. |
| `$branches` | Which branch names exist and when were they created? | Branch inventory only. Inspect the branch's own snapshots/schemas/manifests to explain branch state. |
| `$consumers` | What `next_snapshot_id` is stored for each consumer id? | Persisted consumption progress used for restart and expiration protection. It is not an activity heartbeat, query session, or proof that the consumer is healthy. |

The field layouts and query forms above are documented in [Paimon system
tables](https://paimon.apache.org/docs/master/concepts/system-tables/).

### 2.2 File graph and physical-layout surfaces

| Surface | Question it answers | Evidence status and caveats |
| --- | --- | --- |
| `$manifests` | Which manifest files participate in the selected latest, snapshot-id, tag, or timestamp revision; how large are they; how many file adds/deletes and what partition bounds do they summarize? | Canonical projection of the selected snapshot's manifest-list entries. It does not expose every data-manifest entry and does not itself produce the live data-file set. Core calls `readAllManifests(snapshot)` on the selected revision. [Pinned source](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/ManifestsTable.java#L354-L370) |
| `$files` | Which data files survive in the selected revision, and what are their partition, bucket, format, schema, level, counts, size, keys, value stats, sequence range, creation time, delete count, source, first row id, and written columns? | A Paimon scan-derived live-file projection, not a filesystem inventory. Core deliberately disables the normal "skip L0" shortcut for this inventory and uses snapshot planning to enumerate files. [Pinned source](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/FilesTable.java#L185-L275) |
| `$file_indexes` | For each live data file and column, which per-file index types exist, whether each is embedded or stored in a sidecar file, and what are its payload/container sizes and empty state? | Projection over each data file's embedded or extra index container. Presence establishes coverage, not that a particular query used the index. |
| `$file_key_ranges` | What key range, LSM level, file size/count, and optional first-row-id range belongs to each live data file? | Specialized live-file projection for distribution and global-index coverage diagnosis. [`FileKeyRangesTable`](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/FileKeyRangesTable.java#L76-L100) |
| `$partitions` | What record/file/byte totals, last update, bucket count, completion marker, and DV-deleted count exist per partition? | Aggregated projection. It may come from catalog partition metadata or be reconstructed from manifest entries; REST-only audit columns are null for non-REST catalogs. DV counts are summed cardinalities and may be null for legacy metadata. [Pinned source](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/PartitionsTable.java#L330-L444) |
| `$buckets` | What file/row/byte totals and last update exist per `(partition, bucket)`? | Aggregated physical-layout projection. It diagnoses distribution, not logical key uniqueness or query parallelism actually used. |
| `$statistics` | Which analyzed snapshot/schema statistics file exists, including merged record count/size and column statistics? | Projection of explicit table statistics. It is distinct from per-file `SimpleStats` stored in manifests. |
| `$table_indexes` | Which index-manifest entries exist, including index type, file, partition/bucket, size/count, DV ranges, and—for global indexes—row-id range and indexed field identity? | Direct projection of the selected snapshot's `indexManifest`, not the per-data-file index container. [`TableIndexesTable`](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/TableIndexesTable.java#L78-L92) reads that exact index manifest. [Selection source](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/TableIndexesTable.java#L267-L280) |

The documented column layouts and revision selectors are in [System
Tables](https://paimon.apache.org/docs/master/concepts/system-tables/#files-table).

### 2.3 Row/changelog and alternate-read surfaces

| Surface | Question it answers | Evidence status and caveats |
| --- | --- | --- |
| `$audit_log` | Which produced changelog rows carry `+I`, `-U`, `+U`, or `-D`? | A row-level changelog read. Completeness depends on the table's changelog producer; it is not reconstructed from snapshot `commitKind`. |
| `$binlog` | Which insert/delete/update changes were produced, with update-before and update-after packed into one row? | Alternate changelog presentation. It is not the same row shape as `$audit_log`. |
| `$ro` | What can be read without merge work? | For primary-key tables it scans only top-level files and returns the latest full-compaction result. Different buckets may reflect different compaction times, so it is not a coherent replacement for the selected normal snapshot. For append tables it behaves like the normal table. |
| `$row_tracking` | What `_ROW_ID` and `_SEQUENCE_NUMBER` are assigned to rows in a row-tracking append table? | Row observation available only when row tracking is enabled. `_ROW_ID` is table-global row identity; `_SEQUENCE_NUMBER` is the row version/snapshot id, not the primary-key data-file sequence field. |
| `$aggregation_fields` | Which aggregation functions and options are configured per field? | Schema/configuration projection for aggregation merge engines; it does not show an executed aggregate history. |

The `$audit_log`, `$binlog`, `$ro`, and `$row_tracking` contracts are documented
on the [system-tables page](https://paimon.apache.org/docs/master/concepts/system-tables/).

### 2.4 Catalog-scoped surfaces

`sys.tables`, `sys.partitions`, `sys.all_table_options`, and optionally
`sys.catalog_options` aggregate across a catalog. They answer fleet/inventory
questions, not the state of a standalone table directory alone. Catalog option
rows may also reveal deployment configuration and should not be treated as
table-revision evidence. [Global system tables](https://paimon.apache.org/docs/master/concepts/system-tables/#global-system-table)

## 3. Partitions, buckets, levels, and compaction

### 3.1 Partition versus bucket

A partition is an optional logical grouping by declared table columns, stored
in Hive-style partition directories. Its definition belongs to the schema and
cannot be changed in place. A bucket is a physical read/write and distribution
unit inside an unpartitioned table or one partition. In a primary-key table,
each bucket owns an LSM tree and changelog files. [Basic
concepts](https://paimon.apache.org/docs/master/concepts/basic-concepts/#partition),
[primary-key overview](https://paimon.apache.org/docs/master/primary-key-table/#bucket)

Bucket vocabulary needs its mode:

- **Fixed bucket** (`bucket > 0`): the bucket is a deterministic hash modulo a
  configured count.
- **Dynamic bucket** (`bucket = -1`) on a primary-key table: a HASH table index
  maps keys to buckets and Paimon may grow the bucket count.
- **Postpone bucket** (`bucket = -2`): new data may be staged in a synthetic
  postpone bucket before a compaction/write flow assigns real per-partition
  buckets.
- **Unaware-bucket append table** (`bucket = -1`): data may physically live in
  `bucket-0`, but reads/writes are not constrained by that as a logical bucket
  distribution. This is not the primary-key dynamic-bucket mode.

The upstream [data-distribution documentation](https://paimon.apache.org/docs/master/primary-key-table/data-distribution/)
defines fixed, dynamic, and postpone modes; the [data-file
specification](https://paimon.apache.org/docs/master/concepts/spec/datafile/#bucket)
calls out the different meaning of `-1` for primary-key and append tables.

Therefore always pair a displayed bucket id with table type, bucket mode, and
the selected file's `_TOTAL_BUCKETS`. `bucket = 3` means an id; `total_buckets =
8` describes the layout used when the file was written.

### 3.2 LSM level and sorted run

In a primary-key bucket, files form sorted runs. Each file belongs to exactly
one run; key ranges do not overlap *within* a run, but different runs may
overlap and contain multiple versions of a key. A logical read merges all
relevant runs under the selected merge engine and sequence ordering.
[LSM-tree overview](https://paimon.apache.org/docs/master/primary-key-table/#lsm-trees)

Level is physical organization, not data age or snapshot number. The compaction
trigger counts each L0 file as one sorted run and each higher level as one
sorted run. More L0 files/runs imply more merge work, but a static level
histogram does not prove that a compaction job is stalled or quantify its
remaining duration. [Compaction](https://paimon.apache.org/docs/master/primary-key-table/compaction/)

### 3.3 Compaction

Compaction merges sorted runs and rewrites files to bound read-time merge cost.
Depending on table mode and options it can also produce changelog, deletion
vectors, and maintenance work such as expiration. It may create its own
`COMPACT` snapshot. A compacted file's `file_source`, the file's LSM level, and
a snapshot's `commitKind=COMPACT` are therefore evidence of physical rewrite,
not a row-level business operation. [Compaction responsibilities](https://paimon.apache.org/docs/master/primary-key-table/compaction/)

The table modes explain the read consequence:

- **MOR** merges sorted files at read time. Non-primary-key file skipping can
  be unsafe because filtering a newer record before merging could expose an
  older version.
- **COW** performs full compaction on writes and reads top-level merged files.
- **MOW** creates deletion vectors and applies them to avoid ordinary merge
  work; L0 visibility is tied to compaction.

[Table modes](https://paimon.apache.org/docs/master/primary-key-table/table-mode/)

## 4. Change evidence and its five different "kinds"

### 4.1 Changelog producer

`changelog-producer` controls what row-change evidence is physically produced
for streaming reads:

- `none`: exposes merged upsert changes but not a complete before/after
  changelog; a consumer may need state to reconstruct old values;
- `input`: persists the writer's already-complete input changelog in separate
  changelog files;
- `lookup`: looks up old values during compaction to produce a complete
  changelog;
- `full-compaction`: compares full-compaction results, with latency determined
  by full-compaction frequency.

[Changelog producer](https://paimon.apache.org/docs/master/primary-key-table/changelog-producer/)

The existence of a snapshot delta or a manifest file deletion does not prove a
complete row changelog exists. Likewise, `$audit_log` can only present the
change semantics that the table produced.

### 4.2 Kind/operation taxonomy

| Name | Layer | Meaning |
| --- | --- | --- |
| snapshot `commitKind` | snapshot/physical commit | `APPEND`, `COMPACT`, `OVERWRITE`, `ANALYZE`, and related commit categories |
| snapshot `operation` | optional logical transaction annotation | `WRITE`, `DELETE`, `UPDATE`, `MERGE`, etc. |
| manifest `_KIND` | file graph | add or delete one data/changelog/index file reference |
| data-file `_VALUE_KIND` | primary-key physical record | add or delete one stored keyed version during merge |
| changelog `rowkind` | produced row stream | `+I`, `-U`, `+U`, or `-D` |

These values can correlate but are not interchangeable. For example, one
compaction snapshot can delete old file references and add compact files while
producing no logical row deletion. Conversely, an MOW delete may change only a
deletion vector while retaining the same data-file set.

## 5. Tags, branches, consumers, and expiration

A **snapshot** is one immutable revision on one branch. Ordinary snapshot
retention is bounded; expiration removes snapshot metadata and eventually
unreferenced data/metadata files. Files marked deleted by newer manifests are
not physically removed merely because the delete entry exists. [Snapshot
expiration](https://paimon.apache.org/docs/master/maintenance/manage-snapshots/)

A **tag** gives a name to a snapshot and retains that snapshot's manifests and
data files beyond ordinary snapshot expiration. Tags may be created manually or
automatically. A tag is a pin, not a branch and not a copy of table data.
[Manage tags](https://paimon.apache.org/docs/master/maintenance/manage-tags/)

A **branch** is an independent history line. Paimon can create one from a tag
or as an empty branch; reads target `table$branch_<name>`, and fast-forward can
replace main metadata with the branch's snapshots, tags, and schemas. Merely
listing a branch name says nothing about its head snapshot. [Manage
branches](https://paimon.apache.org/docs/master/maintenance/manage-branches/)

A **consumer id** records the next snapshot for a streaming reader. It supports
resume and prevents expiration of a snapshot still needed by the consumer;
consumer expiration bounds abandoned cursors. It is neither a tag nor a
branch, and `latest_snapshot_id - next_snapshot_id` is at most a derived
snapshot-distance signal—not elapsed-time lag or consumer health. [Consumer
ID](https://paimon.apache.org/docs/master/flink/consumer-id/)

## 6. Scan plan and pruning evidence

### 6.1 What a plan can say

Current PyPaimon exposes `ReadBuilder.explain()` and the equivalent CLI command.
For one resolved snapshot, predicate, projection, and limit, its result shape
can return:

- before/after counts for partition pruning, bucket pruning, and file skipping;
- final splits and optional per-split partition, bucket, file list, size, and
  row estimates;
- raw-convertible, deletion-vector, and all-above-L0 split counts;
- file count/bytes, level histogram, deletion-file count, and estimated
  physical and merged rows.

The official [Explain Scan Plan documentation](https://paimon.apache.org/docs/master/pypaimon/python-api/#explain-scan-plan)
states that explain reads manifest lists and manifests but does not open data
files. The pinned [`ExplainResult`](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-python/pypaimon/read/explain.py#L23-L135)
defines the structured fields.

The three before/after pruning counters are not universal. When PyPaimon uses
the native `pypaimon_rust` planner, that path does not currently track the
partition/bucket/file-skipping funnel and renders all three counters as `n/a`;
split-level files, sizes, levels, DVs, and row estimates remain available.
([native explain boundary](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-python/pypaimon/read/explain.py#L133-L135),
[native planner boundary](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-python/pypaimon/read/read_builder.py#L219-L226))

This makes explain authoritative for what that planner invocation selected,
but not for:

- actual data/index-file I/O, cache hits, bytes read, wall time, or task skew;
- logical result cardinality after the read;
- connector predicates that never reached Paimon's `ReadBuilder`;
- a different snapshot or a later query;
- whether a file index or file-format-native index eliminated pages after split
  planning.

### 6.2 The pruning funnel

When the non-native PyPaimon planner tracks the funnel, it defines the stages
more precisely than their short labels imply:

1. **Partition pruning:** `before` is potential entries from manifest-file
   metadata; `after` has survived both manifest partition-stat pruning and
   per-entry partition filtering.
2. **Bucket pruning:** applies when a fixed-bucket predicate can select a
   bucket, or when postpone mode filters synthetic buckets. It is `n/a` for
   modes where no bucket filter ran.
3. **File skipping:** counts entries surviving from the bucket stage into split
   generation. It includes predicate-driven file-stat pruning **and structural
   exclusions**, notably L0 exclusions for DV-enabled primary-key scans. It is
   not a pure "min/max predicate hits" counter.

These definitions come directly from the pinned non-native path in
[`read_builder.py`](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-python/pypaimon/read/read_builder.py#L328-L365).
The explicit `n/a` outcome is evidence availability, not a zero-pruning claim.

Manifest statistics are conservative metadata. Collection can be disabled,
limited to counts, truncated, or full through `metadata.stats-mode`; therefore
missing or ineffective file skipping may mean unavailable/coarse statistics,
not necessarily a broken predicate. [Configuration reference](https://paimon.apache.org/docs/master/maintenance/configurations/)

For MOR primary-key tables, non-primary-key file skipping has an additional
correctness constraint: Paimon's table-mode documentation warns that filtering
newer versions before merge can reveal older values. Bucket/key filtering and
the merge engine therefore belong in any explanation of why a predicate did or
did not prune. [MOR read semantics](https://paimon.apache.org/docs/master/primary-key-table/table-mode/#merge-on-read)

### 6.3 Plan versus execution

Use three distinct terms:

- **pushed predicate/projection/limit**: what the Paimon reader received;
- **planned split/file**: what metadata planning retained;
- **observed read**: what execution opened and returned.

An explain result is excellent for "why did this scan plan include these
files?" It cannot alone answer "which row groups/pages were read?", "did the
index hit?", or "how long did each file take?" Those require format/index
reader evidence or engine execution metrics. This final boundary is an
inference from the documented manifest-only cost of `explain()` and should be
preserved as such.

## 7. Index and deletion-vector taxonomy

### 7.1 Manifest statistics are not an index file

Manifest-list partition `SimpleStats` and data-file key/value `SimpleStats`
contain min, max, and null counts. They support metadata pruning without
opening data files. They are neither `$file_indexes` rows nor `indexManifest`
entries. [Manifest `SimpleStats`](https://paimon.apache.org/docs/master/concepts/spec/manifest/#simplestats)

### 7.2 Per-data-file indexes

A **file index** belongs to one data file and one or more columns. Its payload
may be embedded in the manifest when small or stored in an extra file beside
the data file. The file-index container header maps column and index names to
payload offsets. Current documented families are:

- Bloom filter for membership-oriented skipping with configurable false
  positive probability;
- Bitmap for value-to-row-position postings;
- Range Bitmap for equality, range, boolean-combination, and supported Top-N
  selection, with selections pushable to file row groups/pages;
- the older BSI format, now deprecated in favor of Range Bitmap.

[File-index specification](https://paimon.apache.org/docs/master/concepts/spec/fileindex/)

`$file_indexes` is the coverage/inventory surface. The existence and size of an
index is persisted evidence; an "index used" conclusion needs query-specific
reader evidence.

### 7.3 Table indexes: dynamic-bucket HASH and deletion vectors

The selected snapshot's optional `indexManifest` records **table-index files**.
The baseline format includes:

- `HASH`, which maps primary-key hashes to buckets for dynamic-bucket routing;
- `DELETION_VECTORS`, whose metadata maps a data-file name to an offset, length,
  and optional cardinality inside a deletion-vector index file.

[Manifest index schema](https://paimon.apache.org/docs/master/concepts/spec/manifest/#index-manifest)

A deletion vector is a bitmap of deleted **physical row positions for a
particular data file**. Its cardinality is the count of masked positions. It is
not a list of primary keys, a manifest file deletion, or a complete row
changelog. The binary format is versioned and may use 32-bit or 64-bit bitmap
serialization. [Table-index / deletion-vector
specification](https://paimon.apache.org/docs/master/concepts/spec/tableindex/)

`$table_indexes` is the right inventory surface for HASH, DV, and current global
index-manifest entries. `$partitions.deleted_record_count` is a derived sum of
DV cardinalities and can be null for legacy ranges without cardinality; the
pinned aggregation code shows that rule. [Pinned source](https://github.com/apache/paimon/blob/ddddf73dbbea8463e0d739de97a451de1f16ea14/paimon-core/src/main/java/org/apache/paimon/table/system/PartitionsTable.java#L330-L373)

### 7.4 Primary-key indexes

Current Paimon `master` also defines compaction-coupled **primary-key indexes**:
BTree, Bitmap, Multivalue, Vector, and Full Text. They are bucket-local and
source-backed; an index group names the compact data files and maps matches to
physical row positions. They are built from eligible `COMPACT` files above L0
and replaced as compaction changes a level. This family is different from both
per-file indexes and independently built global indexes. [Primary-key
indexes](https://paimon.apache.org/docs/master/primary-key-table/global-index/)

Coverage is part of correctness vocabulary:

- BTree/Bitmap/Multivalue scans fall back to ordinary reads for uncovered
  files, so partial coverage affects acceleration rather than completeness.
- Vector and Full Text default `fast` modes may omit uncovered files. Vector
  offers `full`/`detail` fallback modes; current primary-key Full Text supports
  only `fast`.
- Presence of an index payload therefore does not by itself mean full table
  coverage or exact Top-K results.

### 7.5 Global indexes

A **Global Index** is independently built for a row-tracked Data Evolution
append table and addresses table-wide row-id ranges. Current families include
BTree, Bitmap, Multivalue, Vector, and Full Text, with Hybrid Search combining
scored routes. It is not a primary-key index and is not the dynamic-bucket HASH
mapping. [Global Index](https://paimon.apache.org/docs/master/multimodal-table/global-index/)

Coverage is inspectable by joining concepts, not by one boolean:

- `$table_indexes` gives index type, indexed field, and row-range coverage;
- `$file_key_ranges` gives the first row id and record count of data files;
- snapshot `nextRowId` bounds assigned row ids;
- newly appended or rewritten ranges may be uncovered until another build.

`fast` searches only indexed ranges. Supported `full` mode detects gaps from
`nextRowId` and index coverage and scans raw data when needed; `detail` inspects
data-file metadata for exact unindexed ranges and handles invalidation by
rewrites. Those modes are part of the answer to "is this index result
complete?", not merely performance tuning. [Global-index coverage and
freshness](https://paimon.apache.org/docs/master/multimodal-table/global-index/#coverage-and-freshness)

### 7.6 File-format-native indexes

Parquet row-group/page statistics, ORC stripe/row indexes or bloom filters, and
Avro block layout belong to the selected data file's own format. They may
cooperate with Paimon pushdown but are not Paimon file indexes or table indexes.
A diagnostic surface should keep four labels separate:

1. manifest statistics;
2. Paimon file index;
3. Paimon table/primary-key/global index;
4. file-format-native index or structure.

## 8. Diagnostic questions and minimum evidence

| User question | Minimum Paimon evidence | What remains unproven |
| --- | --- | --- |
| Which table revision am I looking at? | Branch identity plus snapshot id, optional UUID, and `schemaId` | Whether that revision is still latest after the read began |
| Why does this snapshot use these fields/options? | Snapshot `schemaId` joined to `$schemas`; file schema ids for old files | Connector defaults or session overrides not stored in the schema |
| What physically changed in this commit? | `deltaManifestList`, ordered manifest `ADD`/`DELETE`, `commitKind`, optional `operation` | Complete logical row before/after changes unless a changelog was produced |
| Which data files are live? | Selected snapshot's replayed base+delta manifests or `$files` | Logical row count after PK merge/DV |
| Why does a row currently have this value? | All relevant sorted runs, merge engine, sequence/value kinds, and any DV | Static manifest summaries alone cannot prove the winning row |
| How balanced are partitions/buckets? | `$partitions`, `$buckets`, `$files`, file sizes and levels | Runtime task balance, cache locality, and actual parallelism |
| Is compaction debt high? | L0/high-level file and sorted-run counts, file sizes, recent `COMPACT` snapshots | Compaction job state, queue age, or ETA |
| Why did a predicate retain or prune files? | Selected snapshot + pushed predicate + available explain counters or explicit `n/a` + split/file list | File-index/native page selections and actual I/O |
| Is a file index present? | `$file_indexes` for exact data file/column/type/storage | Whether a particular query opened or benefited from it |
| Is a DV active, and how large is it? | `$table_indexes.dv_ranges`, selected snapshot index manifest, per-file DV cardinality | Which logical keys those positions represent without reading data |
| Is a primary-key/global index complete? | Index source-file or row-id coverage, `$table_indexes`, `$file_key_ranges`, snapshot `nextRowId`, search mode | Exact recall in an approximate ANN implementation or actual query use |
| How far is a streaming consumer? | `$consumers.next_snapshot_id` compared with retained snapshots | Wall-clock lag, health, throughput, or whether the job is running |
| Which history is protected from expiration? | Retained snapshots, tags, and consumer cursors | External backups or catalog policies not represented by table metadata |

## 9. Vocabulary that should not be collapsed

Use the following exact contrasts in later specifications:

- **snapshot id** versus **snapshot UUID** versus **commit identifier**;
- **snapshot schema** versus **latest table schema** versus **file write
  schema**;
- **base manifest list** versus **delta manifest list** versus **changelog
  manifest list** versus **index manifest**;
- **manifest file entry** versus **live data file** versus **logical row**;
- **partition value** versus **bucket id** versus **total bucket count**;
- **LSM level** versus **sorted run** versus **snapshot age**;
- **compaction evidence** versus **logical operation**;
- **data-file delete record** versus **manifest file delete** versus
  **deletion-vector bit** versus **changelog delete row**;
- **tag** versus **branch** versus **consumer cursor**;
- **manifest statistics** versus **analyzed table statistics**;
- **file index** versus **table index** versus **primary-key index** versus
  **Global Index** versus **file-format-native index**;
- **index presence** versus **index coverage** versus **index use** versus
  **result completeness**;
- **planned split** versus **opened file** versus **observed execution metric**.

## 10. Scope boundary of this note

This inventory establishes Apache Paimon's semantics and first-party
diagnostic vocabulary only. It does not decide:

- which surfaces Prisena should expose first;
- which current Rust APIs can read each upstream artifact;
- how UI routes, paging, containment, budgets, or revision pinning should be
  implemented;
- whether current Prisena code supports a listed `master` capability;
- any write, catalog-management, compaction, branch/tag mutation, or snapshot
  expiration feature.

Those are later product and implementation decisions. In particular, an
upstream system table or index family is not evidence that Prisena's pinned
reader exposes it.

## Primary sources

- [Apache Paimon basic concepts](https://paimon.apache.org/docs/master/concepts/basic-concepts/)
- [Schema specification](https://paimon.apache.org/docs/master/concepts/spec/schema/)
- [Snapshot specification](https://paimon.apache.org/docs/master/concepts/spec/snapshot/)
- [Manifest specification](https://paimon.apache.org/docs/master/concepts/spec/manifest/)
- [Data-file specification](https://paimon.apache.org/docs/master/concepts/spec/datafile/)
- [Table-index and deletion-vector specification](https://paimon.apache.org/docs/master/concepts/spec/tableindex/)
- [File-index specification](https://paimon.apache.org/docs/master/concepts/spec/fileindex/)
- [System tables](https://paimon.apache.org/docs/master/concepts/system-tables/)
- [Primary-key table and LSM model](https://paimon.apache.org/docs/master/primary-key-table/)
- [Primary-key table modes](https://paimon.apache.org/docs/master/primary-key-table/table-mode/)
- [Primary-key compaction](https://paimon.apache.org/docs/master/primary-key-table/compaction/)
- [Changelog producer](https://paimon.apache.org/docs/master/primary-key-table/changelog-producer/)
- [Primary-key indexes](https://paimon.apache.org/docs/master/primary-key-table/global-index/)
- [PyPaimon scan explain](https://paimon.apache.org/docs/master/pypaimon/python-api/#explain-scan-plan)
- [Global Index](https://paimon.apache.org/docs/master/multimodal-table/global-index/)
- [Snapshot management](https://paimon.apache.org/docs/master/maintenance/manage-snapshots/)
- [Tag management](https://paimon.apache.org/docs/master/maintenance/manage-tags/)
- [Branch management](https://paimon.apache.org/docs/master/maintenance/manage-branches/)
- [Consumer ids](https://paimon.apache.org/docs/master/flink/consumer-id/)
- [Pinned Apache Paimon source tree](https://github.com/apache/paimon/tree/ddddf73dbbea8463e0d739de97a451de1f16ea14)
