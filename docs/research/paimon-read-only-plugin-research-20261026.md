# Paimon read-only plugin source research — 2026-10-26

Status: primary-source research for a new ADR-0155 plugin. This document does
not select a dependency, qualify a compiler cohort, implement a parser, or grant
native table/row authority. Source inspection and proposed verification are
explicitly separated below. Paimon remains removed from the current application
until the new implementation and its gates land; archived V1 code is reference
material only.

## Findings and recommended scope

The requested outcome is a local, read-only Paimon table plugin with Inspection,
Preview and SQL over logical table rows. A correct first Query slice can be
restricted to ordinary append tables. The intended read-only endpoint must also
include a separately admitted primary-key `deduplicate` merge-on-read profile,
including updates and deletes. An append-only milestone does not complete that
endpoint. Other merge engines, deletion vectors, data evolution and unsupported
layouts must retain explicit refusal reasons until independently qualified.

Paimon table state cannot be obtained by recursively finding and unioning
Parquet files. A snapshot chooses manifests; manifests choose active files;
primary-key readers then reconcile physical record versions. Official Paimon
describes one logical row per primary key even while multiple physical versions
remain in overlapping sorted runs. An ordinary append table preserves duplicate
inserted values, but append tables can also receive explicit row-level
operations. [Primary-key tables](https://paimon.apache.org/docs/2.1/primary-key-table/),
[append tables](https://paimon.apache.org/docs/2.1/append-table/).

## Official release identities and dependency compatibility

Checked on 2026-10-26 against the official Apache distribution index and GitHub
repository APIs:

| Source | Observed release / immutable identity |
| --- | --- |
| Apache Paimon Java/spec reference | `release-2.1.0`; annotated tag `1c46365a128d9e0309a5f5eeb7fcf6d479a281f2`; commit `3a5ffe7870697e2c2605e63413fb5ac5800aae7e` |
| Apache Paimon Rust | latest published GitHub release `v0.4.0`, published 2026-10-12; annotated tag `20dbf417a36ac4f44b7fc3e67eb07fd167422692`; commit `29727bfe9bffd4a8d775999bc35015547772280c` |
| Apache source distribution | `paimon-rust-0.4.0.tar.gz`, with separate `.asc` and `.sha512` files |

Sources: [Apache distributions](https://downloads.apache.org/paimon/),
[Rust release](https://github.com/apache/paimon-rust/releases/tag/v0.4.0),
[Rust tag object](https://api.github.com/repos/apache/paimon-rust/git/tags/20dbf417a36ac4f44b7fc3e67eb07fd167422692),
[Java tag object](https://api.github.com/repos/apache/paimon/git/tags/1c46365a128d9e0309a5f5eeb7fcf6d479a281f2),
[Rust distribution directory](https://downloads.apache.org/paimon/paimon-rust-0.4.0/).
No archive checksum or signature verification was executed in this research.
The commit IDs are source candidates, not approved application pins.

The immutable Rust release workspace declares DataFusion `54.0.0`, Arrow and
Parquet `58.0`, Rust edition 2021, and MSRV `1.94.0`. Prisena currently locks
DataFusion `55.1.0` and Arrow/Parquet `59.3.0`; the release provider's
`TableProvider` and Arrow types therefore do not directly share the application's
types. Updating those upstream requirements is a source/dependency adoption
choice requiring an exact patch and compile/tests, not a manifest-only claim of
compatibility. This research did not compile either combination.
[Fixed Rust workspace manifest](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/Cargo.toml),
[fixed provider manifest](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/integrations/datafusion/Cargo.toml),
local application [Cargo.lock](../../Cargo.lock).

Core `paimon` defaults enable memory, filesystem and OSS storage. Disabling
defaults and enabling filesystem alone does not make its dependency graph a
small Parquet-only reader: the original manifest still directly includes
`reqwest`, `orc-rust 0.8.0`, `apache-avro 0.21`, OpenDAL core `0.58.0`, Mosaic
and vector-index packages. Full-text and Vortex are optional. Core and provider
declare Apache-2.0, and the source inventory contains `LICENSE`, `NOTICE` and
`DEPENDENCIES.rust.tsv`; these must be preserved and the resolved selected
features/licenses reviewed before adoption. A local feature selection is not
an application source or network authority grant.
[Fixed core manifest](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/Cargo.toml),
[fixed LICENSE](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/LICENSE),
[fixed NOTICE](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/NOTICE),
[dependency inventory](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/DEPENDENCIES.rust.tsv).

## Metadata and active-file interpretation

1. Schema JSON has separate schema `id` and format `version`, stable field IDs,
   fields, partition/primary keys and string options. Current schema format is
   v3; old v1/v2 schemas have compatibility defaults including ORC rather than
   assuming today's Parquet default. Snapshot schema IDs and per-file schema
   IDs both matter. The initial profile should admit an explicit finite schema
   family and refuse unsupported evolution rather than read columns by position.
   [Schema specification](https://paimon.apache.org/docs/2.1/concepts/spec/schema/),
   [fixed schema specification](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/docs/docs/concepts/spec/schema.md).
2. Snapshot JSON format v3 is distinct from the positive snapshot ID. Filesystem
   `LATEST` and `EARLIEST` are hints and can be stale. Base and delta manifest
   lists together describe the selected state; scanning every historical
   snapshot is unnecessary. Changelog lists are separate. Snapshot counters
   describe unmerged physical records and must not be labelled logical row
   counts. Source capture must choose and retain one exact snapshot and its
   closure, with bounded discovery and a final source-revision fence.
   [Snapshot specification](https://paimon.apache.org/docs/2.1/concepts/spec/snapshot/),
   [fixed Rust snapshot manager](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/table/snapshot_manager.rs).
3. Manifest lists and data manifests are Avro OCF, with record `_VERSION=2`;
   index manifests use `_VERSION=1`. Manifest lists name manifests and their
   size/count/schema metadata. Manifest entries carry ADD/DELETE, partition
   BinaryRow, bucket, total buckets and `DataFileMeta`, including file schema,
   level, sequence ranges, extra files and optional external paths. OCF framing
   validation alone does not establish complete manifest records or semantic
   closure. [Manifest specification](https://paimon.apache.org/docs/2.1/concepts/spec/manifest/),
   [fixed Rust manifest-entry schema](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/spec/manifest_entry.rs).
4. The actual Rust batch scan reads base plus delta lists, collects DELETE
   identities, and retains ADDs not in that set. Its full identity includes
   partition, bucket, level, file name, extra files, embedded index and external
   path. A same-name compaction upgrade at another level must survive. Do not
   substitute filename-only identity, or the separate sequential helper
   `Manifest::merge_active_entries`, for the batch scan contract. The Java scan
   follows the same delete-set approach. Duplicate/conflicting entries need an
   explicit admission policy and adversarial tests.
   [Fixed Rust batch scan, lines 712–735](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/table/table_scan.rs#L712-L735),
   [fixed Java scan](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/operation/AbstractFileStoreScan.java),
   [fixed Java identity](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/manifest/FileEntry.java).

## Logical rows, primary keys and Query

Ordinary append data files contain table value columns. Primary-key files also
contain sequence and row-kind columns, and normally separate `_KEY_` columns;
thin mode changes that layout. External data locations and specialized row
tracking/data evolution layouts invalidate assumptions that every file is
ordinary value rows under the selected directory.
[Data-file specification](https://paimon.apache.org/docs/2.1/concepts/spec/datafile/).

For the planned primary-key profile, `deduplicate` keeps the latest full row;
the latest `DELETE` or `UPDATE_BEFORE` removes it. Sequence options can change
ordering. `partial-update`, `aggregation` and `first-row` have different rules,
so they cannot silently reuse a last-row implementation. The official Rust
reader routes supported PK engines through its split-aware key-value reader.
It retains merge keys and applies non-key residual predicates after merging;
filtering an older matching value before reconciling a newer non-matching value
would produce incorrect results.
[Fixed merge-engine specification](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/docs/docs/primary-key-table/merge-engine/index.md),
[fixed sequence/row-kind specification](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/docs/docs/primary-key-table/sequence-rowkind.mdx),
[fixed Rust table reader](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/table/table_read.rs),
[fixed Rust key-value reader](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/table/kv_file_reader.rs).

Deletion-vector mode requires applying invalidated row positions; some batch
configurations additionally merge uncompacted records. COW/read-optimized
selection has its own completeness rules. An append table can have deletion
vectors too. Initially reject these modes for row operations until the exact
profile is admitted. [Fixed table-mode guide](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/docs/docs/primary-key-table/table-mode.md),
[fixed append row-level guide](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/docs/docs/append-table/row-level-operations.md).

Batch snapshot reading and incremental/changelog reading are distinct. Rust
Delta/Changelog scans preserve physical events, repeated keys and retracts;
they do not automatically apply snapshot deletion vectors. They cannot replace
the ordinary snapshot reader. [Fixed incremental-read guide](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/docs/src/incremental-reading.md).

Use Prisena's existing read-only SQL boundary and Query lifecycle. The upstream
`SQLContext` intentionally exposes DDL, DML, procedures, catalog access and
runtime options. Registering a read-only admitted table provider is a narrower
integration than delegating the application's SQL to this context.
[Fixed upstream SQL guide](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/docs/src/sql.md).

## Bounded integration gaps requiring a source probe

The original Rust manifest reader reads a whole file into bytes before decoding.
Its OCF parser performs decompression, and the general record path reserves a
Vec from declared block object counts. The reviewed Deflate path uses
`read_to_end`; these APIs do not establish Prisena's pre-constructor source,
decompression, record, allocation and work bounds. An outer compressed-file size
cap alone does not close that gap.
[Fixed manifest reader](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/spec/manifest.rs),
[fixed OCF parser](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/spec/avro/ocf.rs),
[fixed record decoder](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/spec/avro/mod.rs).

Upstream has `FileIOProvider` injection and a resource-aware Parquet `ReadBudget`.
These are useful seams, but neither was verified here as a replacement for the
SDK's original P/W account, confined member handles, actual source accounting,
quiescence, cancellation/join or final Required fence. The read budget explicitly
leaves retained output batches to callers; without a resource context it does
not impose a shared memory limit. Avoid built-in ambient filesystem/catalog
loading or free cache reuse across application source identities.
[Fixed FileIO seam](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/io/file_io.rs),
[fixed read budget](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/arrow/read_budget.rs),
local [Query/source contract](../PLUGINS.md),
[shared OCF prerequisites](../../crates/prisena-ocf/README.md),
[Parquet physical prerequisites](../../crates/prisena-parquet-admission/README.md).

Unknown until an independent exact-source probe: the smallest compiled graph
under application pins; Arrow/DataFusion port size; a checked manifest-record
normalization seam; PK merge working-storage bounds and source injection;
provider statistics/limit/filter semantics under the new engine; exact Java
fixture compatibility; and macOS native acceptance. No compile, test, fixture
generation, source checksum/signature verification or native check was run as
part of this note.

## Acceptance evidence for the execution plan

[The Paimon execution plan](../PAIMON_PLUGIN_PLAN.md) owns the PR sequence and
final scope, including its required PK/delete/DV, partition and admitted
schema-evolution targets. This research proposes no separate stage numbering.
The first successful Query probe can use an ordinary unpartitioned append
table, main-branch pinned Snapshot, one schema and Parquet, with no
PK/DV/evolution/managed BLOB/query-auth/external location. That narrow probe
is evidence for only that profile, not completion of the plan's row stages.

Metadata evidence needs stale-hint, malformed-version/ID, bounded-discovery,
missing-Snapshot/Schema, symlink/path-escape, race and empty-table cases.
Complete manifest decoding needs codec, truncation, hostile-count,
ADD/DELETE-order, same-name-level-change, duplicate-identity, orphan-file and
external-path cases. PK admission needs keys, sequence/row kind, sorted runs,
bounded fan-in and predicates/limits after merge. Each expanded profile needs
its own exact-source and native evidence before it becomes callable.

The first Query profile may safely reject tables outside its narrow family;
metadata Inspection should explain the exact reason. Absence of primary keys
alone is insufficient to establish that family. Metadata partial windows may be
presented as bounded evidence, but a truncated manifest set cannot authorize
table rows. Every released row profile needs finite explicit caps on metadata
bytes/items, decoded blocks/values, schemas, live files, row-group preparation,
merge streams, retained Arrow, source reads and work; resource exhaustion must
refuse rather than return a falsely complete table.

Use official Java 2.1.0 generated tables with recorded immutable fixture hashes
and independent expected results as the semantic oracle. Minimum cases include
duplicate append values, overwrite/compaction and orphan files; then PK insert,
overwrite, delete/reinsert, equal-key multiple runs, sequence ordering,
projection without the key, and a filter that matches only the obsolete value.
`COUNT(*)`, aggregates, joins and ordered/limited queries must agree with the
oracle. Negative cases must prove that unsupported merge engines, DV and schema
evolution do not acquire row authority. Browser mock presentation is separate
from native integration acceptance.
