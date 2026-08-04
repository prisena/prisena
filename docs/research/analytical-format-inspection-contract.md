# Analytical format research for a shared inspection contract

Status: research, non-normative

Research date: 2026-07-30

Scope: Parquet, ORC, Meta Nimble, Arrow IPC/Feather, Lance, Vortex, Zarr v3, and Avro Object Container Files

This document informs a future multi-format design. It does not expand Prisena's implemented scope: the current product remains a local, single-Parquet-file prototype until a separate product decision adds another source or adapter.

## Decision summary

The proposed direction—`Connection → Inspection Target → Adapter → Structure Node / Evidence Module`—is useful, but not sufficient as the shared contract.

Adopt this revised model:

```mermaid
flowchart LR
    CP["Connection Profile\noptional"] --> AC["Access Context"]
    AC --> RT["Resolved Inspection Target\nidentity + revision"]
    RT --> IS["Interpreter Stack"]
    IS --> EG["Evidence Graph"]
    EG --> VM["View Modules"]

    RT --> QA["Query Adapter"]
    QA --> ER["Execution Run"]
    ER --> PA["Plan Artifacts\nmetrics + results"]
    PA -. "Scan Binding" .-> EG
```

The important changes are:

1. **Connection is optional.** A local file needs no saved connection. Separate a user-visible `Connection Profile` from the runtime `Access Context` that can read bytes, list objects, or issue database requests.
2. **An adapter is a stack, not a single format switch.** A dataset or table adapter may resolve manifests and delegate individual objects to Parquet, Vortex, or another file interpreter. Access, interpretation, and query execution are independent seams.
3. **Storage evidence is a graph, not one universal tree.** Containment remains useful for navigation, but logical fields, physical streams, indexes, statistics, manifests, fragments, and external objects have cross-links that cannot be represented faithfully by parent/child nodes alone.
4. **Evidence providers and view modules are different concepts.** Providers expose typed, lazy, paged evidence. View modules render capabilities. Presentation modules must not invent format evidence.
5. **Plans belong to an immutable execution run, not beneath a file node.** A plan can scan several targets and contain many operators unrelated to storage. `ScanBinding` links a plan scan node to the exact target revision and, when the engine exposes it, to physical evidence such as fragments, stripes, pages, or byte ranges.
6. **Capabilities and availability are explicit.** The UI must distinguish unsupported evidence, evidence that is supported but not loaded, evidence proven absent, and evidence that failed to load.

This model accommodates all investigated formats without flattening their important differences. It also gives database and lakehouse adapters a compatible target/evidence/run vocabulary without pretending they expose byte-level file structure.

## What the formats actually require

### Maturity snapshot

| Format | Maturity as of 2026-07-30 | Compatibility signal | Design consequence |
| --- | --- | --- | --- |
| Parquet | Established and broadly implemented; specification continues to add features | The format project publishes releases and an implementation-status matrix; feature support still varies by implementation | Capability discovery must be feature-level, not just `format = parquet` |
| ORC | Established v1 format and active implementations | ORC v0/v1 are released; v2 is explicitly work in progress | Version and writer-feature evidence must remain visible |
| Arrow IPC / Feather V2 | Stable interchange format with a broad ecosystem | Arrow defines backward-compatibility expectations after 1.0; current metadata format is 1.5 | Treat IPC as batch interchange/storage, not as a statistics-rich analytic file |
| Meta Nimble | Highly active but experimental | The official repository states that the project is work in progress, has no releases, and provides no stability or versioning guarantees | Prototype-only adapter until compatibility and independent implementations mature |
| Lance | Active production-oriented file and table stack | Stable file-format versions coexist with explicitly unstable next versions | Model the file layer, table snapshot layer, and index layer separately |
| Vortex | Rapidly evolving pre-1.0 library with a backward-stable on-disk core | Files written by library 0.36.0 and later are promised backward compatibility; forward compatibility is not yet implemented | Store format edition and library version; avoid assuming API stability from file stability |
| Zarr v3 | Accepted and implemented array-store specification with active extensions | Zarr v3 core and sharding specifications are published and implemented | Top-level target may be a key/value store, group, or array rather than a file or table |
| Avro OCF | Established row-oriented container | Versioned specification and mature implementations | Keeps the contract honest for sequential block streams with no column-pruning metadata |

Sources: [Parquet versions](https://parquet.apache.org/docs/file-format/versions/), [Parquet implementation status](https://parquet.apache.org/docs/file-format/implementationstatus/), [ORC specifications](https://orc.apache.org/specification/), [ORC releases](https://orc.apache.org/releases/), [Arrow format versioning](https://arrow.apache.org/docs/format/Versioning.html), [Nimble README at the researched revision](https://github.com/facebookincubator/nimble/blob/c11f1d12e70913843a4b1ac464574027e35d1066/README.md), [Lance file versioning](https://lance.org/format/file/versioning/), [Vortex file specification](https://docs.vortex.dev/specs/file-format), [Vortex 0.83.0 release notes](https://docs.vortex.dev/project/changelog/v0.83.0), [Zarr-Python 3 release](https://zarr.dev/blog/zarr-python-3-release/), and [Avro releases](https://avro.apache.org/project/download/).

Maturity and feature support are separate axes. Nimble already has sophisticated structure, while Arrow IPC is stable but intentionally lacks row-group statistics. The contract must report both accurately.

### Parquet

Parquet provides the baseline hierarchy familiar to the current prototype:

```text
File
└── Row Group
    └── Column Chunk
        └── Page
            ├── repetition levels
            ├── definition levels
            └── encoded values
```

The file footer describes schema, row groups, column chunks, and locations. Readers normally locate metadata from the tail before fetching selected column chunks. Logical annotations are distinct from the small physical type set. Optional page indexes provide column min/max/null information and page offsets; optional Bloom filters provide membership evidence per column chunk. Parquet also permits external column-chunk files, so even its apparently simple hierarchy is not guaranteed to be one physical object. [Parquet file layout](https://parquet.apache.org/docs/file-format/), [data pages](https://parquet.apache.org/docs/file-format/data-pages/), [logical types](https://parquet.apache.org/docs/file-format/types/logicaltypes/), [page index](https://parquet.apache.org/docs/file-format/pageindex/), [Bloom filter](https://parquet.apache.org/docs/file-format/bloomfilter/), [extensibility](https://parquet.apache.org/docs/file-format/extensibility/).

Implications:

- A `RowGroup` is a real physical containment unit, while a logical schema field maps to one or more leaf columns. They need a `maps-to` relationship rather than forced nesting.
- Page indexes and Bloom filters **describe or index** a column chunk; they are not its children in the same sense as data pages.
- Range-read friendliness is conditional on object-store range support and on optional indexes. It is not a universal `randomAccess = true` claim.
- Writer version, format features, codec support, and index presence are inspectable evidence. They should not be collapsed into a single format badge.

### ORC

ORC uses a different physical vocabulary:

```text
File
└── Stripe
    ├── Index streams
    ├── Data streams
    └── Stripe footer
```

The file tail holds file-level metadata, footer, and postscript. Each independent stripe contains multiple streams for columns; stream kinds carry row indexes, Bloom filters, present bits, dictionaries, lengths, and data. ORC statistics can exist at file, stripe, and row-index-entry levels. Its logical schema is a type tree, but stream layout follows physical column IDs and encoding decisions. ORC's “row group” is an index stride within a stripe, not the same physical container as a Parquet row group. [ORC v1 specification](https://orc.apache.org/specification/ORCv1/).

Implications:

- Do not normalize format-native names into misleading universal labels. A semantic role such as `scan_partition` can align a Parquet row group with an ORC stripe for comparison while retaining their native kinds and properties.
- Streams deserve first-class nodes. Treating every physical format as `column → page` would discard dictionary, length, row-index, and present streams.
- ORC v2 is a separate, rapidly evolving work-in-progress specification; an adapter must report the detected specification/version rather than imply uniform ORC behavior. [ORC specifications](https://orc.apache.org/specification/), [ORC v2 draft](https://orc.apache.org/specification/ORCv2/).

### Meta Nimble

Nimble deliberately separates logical and physical layouts and uses cascading encoding trees. Its tablet layout is substantially richer than a Parquet-like hierarchy:

```text
Tablet / File
├── Stripe Group
│   ├── Stripe
│   │   └── Stream
│   │       └── Chunk
│   └── optional index partitions
├── global metadata
├── footer
└── postscript
```

Stripe groups can share encoding layouts; streams are broken into chunks; optional chunk indexes enable direct chunk seeking; and indexes and chunk statistics can be stored as separate sections. Nimble's encodings form recursive trees—an encoding can partition values and apply child encodings—so a flat `encoding: string` field is inadequate. [Nimble README](https://github.com/facebookincubator/nimble/blob/c11f1d12e70913843a4b1ac464574027e35d1066/README.md), [physical file layout](https://github.com/facebookincubator/nimble/blob/c11f1d12e70913843a4b1ac464574027e35d1066/dwio/nimble/tablet/FileLayout.h), [footer schema](https://github.com/facebookincubator/nimble/blob/c11f1d12e70913843a4b1ac464574027e35d1066/dwio/nimble/tablet/Footer.fbs), [writer and chunk-index contract](https://github.com/facebookincubator/nimble/blob/c11f1d12e70913843a4b1ac464574027e35d1066/dwio/nimble/tablet/TabletWriter.h), [encoding design](https://github.com/facebookincubator/nimble/blob/c11f1d12e70913843a4b1ac464574027e35d1066/dwio/nimble/docs/Encodings.md).

Implications:

- The evidence model needs recursive encoding nodes and `encodes` / `derived-from` links.
- An index is optional, possibly partitioned, and may be physically colocated without being logically contained by the data stream it indexes.
- Nimble is valuable for testing the abstraction, but its own README disclaims stability and versioning guarantees. It should not set the minimum compatibility promise for Prisena.
- Current query integration is closely associated with Velox. “Can inspect Nimble” and “can register Nimble in the selected SQL engine” must remain separate capabilities.

### Arrow IPC and Feather V2

Arrow IPC has two related physical forms. A stream is an ordered sequence of schema, dictionary, and record-batch messages ending with an end marker. An IPC file adds a footer containing the schema and block offsets/sizes so record batches can be located randomly. Feather V2 is the historical file name/extension for the Arrow IPC file format. [Arrow columnar and IPC format](https://arrow.apache.org/docs/format/Columnar.html).

```text
IPC Stream / File
└── Message
    ├── Schema
    ├── Dictionary Batch
    └── Record Batch
        ├── Field Nodes
        └── Buffers
```

Implications:

- `RecordBatch` is a useful semantic role, but it is not a Parquet row group: IPC does not define analytic min/max statistics, Bloom filters, or a page-pruning index.
- Stream and file variants have different seek behavior even though they share messages.
- Arrow's logical types, physical array layouts, dictionaries, buffer compression, and custom metadata are inspectable. The contract should not fabricate a “codec tree” or “statistics module” where the format has none.
- Arrow batches often sit at the query engine boundary. This makes IPC an interchange/execution target, but not automatically a source with predicate pruning.

### Lance

Lance is both a file format and a versioned table format. Its file hierarchy differs from row-group formats:

```text
Lance File
└── Column
    └── Disk Page
        └── Buffers
```

Pages of different columns are independent; there is no required cross-column row group. Column metadata and page locations live in the footer, and the format is designed for selective range reads. [Lance file format](https://lance.org/format/file/).

The table layer introduces a graph of objects:

```text
Dataset
└── immutable Version / Manifest
    └── Fragment
        ├── Data File(s), often different column subsets
        ├── optional Deletion File
        └── references to Index metadata
```

A fragment may reference several data files, and indexes are separate redundant structures whose coverage can be incomplete. Queries can combine indexed and unindexed fragments. This is not faithfully representable as one file tree. [Lance table format](https://lance.org/format/table/), [Lance index format](https://lance.org/format/index/).

Implications:

- A table adapter must resolve a snapshot/version and emit references to several resources; a file interpreter can then inspect each Lance data file.
- `indexes` is a typed relation with coverage, not a boolean property of a column.
- Target revision must support immutable manifest/version identities, not assume `(path, size, mtime)` or a content digest.
- Lance's DataFusion integration exposes a `TableProvider` with projection and filter pushdown. This validates a separate query adapter that binds a resolved table snapshot to a plan scan. [Lance DataFusion integration](https://lance.org/integrations/datafusion/).

### Vortex

Vortex separates encoded arrays from file layouts. A file stores a layout tree whose leaves reference byte segments. The default writer may compose layouts such as struct, zoned statistics, chunking, compression, buffering, and flat leaves, but the file format does not mandate one row-group hierarchy. [Vortex concepts](https://docs.vortex.dev/concepts/), [layout model](https://docs.vortex.dev/concepts/layouts), [default file-layout strategy](https://docs.vortex.dev/concepts/file-format), [file specification](https://docs.vortex.dev/specs/file-format).

```text
Vortex File
├── DType
├── Layout tree
│   └── segment references
├── statistics
├── footer
└── user metadata

Serialized Array
└── recursive encoding tree
    └── buffers / child arrays
```

The same serialized array representation is intended for memory, disk, and wire use, while the file adds layout and segment organization. Editions identify stable or unstable sets of encodings. [Vortex serialization](https://docs.vortex.dev/developer-guide/internals/serialization), [Vortex editions](https://docs.vortex.dev/specs/editions), [Vortex data types](https://docs.vortex.dev/concepts/dtypes).

Implications:

- `physicalStructure` must permit a writer-defined tree and segment references rather than require known levels.
- Encoding identity is namespaced and editioned. Unknown-but-skippable metadata and unsupported encodings need explicit status.
- Statistics may be nodes within a layout strategy and participate in pruning; the adapter should expose what was actually serialized, not infer an idealized row group.
- Vortex has DataFusion, DuckDB, and Spark integrations, but query integration remains a distinct engine capability. [Vortex user guide](https://docs.vortex.dev/user-guide/).

### Zarr v3

Zarr is an important boundary case because the storage abstraction is a key/value store rather than one file. A group/array hierarchy is represented through metadata documents and chunk keys. Arrays define a data type, shape, chunk grid, chunk-key encoding, and codec chain. The store can map to a filesystem or an object store. [Zarr v3 core specification](https://zarr-specs.readthedocs.io/en/latest/v3/core/v3.0.html).

```text
Store
└── Group
    └── Array
        └── Chunk Grid
            └── Chunk keys / objects

Array data: logical values → codec chain → stored bytes
```

The sharding codec can pack many logical chunks into one object and adds an offset/length index that supports partial reads when the underlying store supports range requests. [Zarr sharding codec](https://zarr-specs.readthedocs.io/en/latest/v3/codecs/sharding-indexed/).

Implications:

- `Inspection Target` cannot mean “file.” It may be a store prefix, group, or array.
- A codec chain is a transformation pipeline, while groups and arrays form containment. Both can be shown as graphs, but their relations must remain distinct.
- Zarr core describes N-dimensional arrays, not relational table schemas or column-pruning statistics. SQL registration would require a domain-specific adapter.
- Cloud access behavior depends on the store and codec/sharding choice. The format interpreter should consume an access context rather than own S3 credentials or HTTP policy.

### Avro Object Container File

Avro OCF is a mature contrast case:

```text
File
├── Header: writer schema + metadata + sync marker
└── Data Blocks
    └── encoded objects
```

Blocks carry object counts and compressed payload sizes, and sync markers make files splittable. Readers can skip blocks, but the core format has no column chunks, min/max statistics, page index, or record-offset directory. [Avro specification](https://avro.apache.org/docs/1.12.0/specification/).

Implications:

- Sequential block inspection is a first-class capability; absence of column pruning is not an error.
- A common UI may compare high-level roles such as `data_unit`, `schema`, and `compression`, but it must not force row-oriented blocks into column-oriented terminology.
- DataFusion can expose Avro through a query adapter even though its physical evidence is much shallower than Parquet's.

## Capability model

### Capability identifiers

Adapters should advertise small namespaced capabilities rather than one large interface or a format enum. Suggested initial vocabulary:

| Capability | Meaning |
| --- | --- |
| `identity.revision` | Resolve an identity for the exact inspected version/snapshot |
| `dataModel.logical` | Logical fields/types, array shape, or another source-native logical model |
| `structure.physical` | Enumerate source-native physical structures and relations |
| `structure.byteRanges` | Report authoritative offsets/lengths for physical evidence |
| `partitions.enumerate` | Enumerate independently readable or schedulable data units |
| `encodings.describe` | Describe codecs, encoding chains/trees, dictionaries, and compression |
| `statistics.describe` | Report stored statistics and their scope |
| `indexes.describe` | Report pruning, membership, offset, scalar, vector, or system indexes |
| `values.preview` | Return a bounded, typed preview of values or records |
| `target.children` | Resolve child targets/resources, including manifests and external objects |
| `target.references` | Describe cross-resource references and index coverage |
| `access.sequential` | Read or iterate in source order |
| `access.random` | Fetch a selected unit without scanning all preceding data |
| `query.register` | Register the resolved target with a particular query engine |
| `query.pushdown` | Negotiate projection, filter, limit, ordering, or partition pruning |
| `execution.plan` | Capture authoritative plan artifacts for an execution run |
| `execution.metrics` | Capture terminal metrics from the executed plan |
| `compare.semanticKeys` | Provide stable-in-context roles/keys for cross-format comparison |

Capabilities can have adapter-specific parameters and limits. For example, `indexes.describe` may enumerate Bloom-filter metadata without supporting `indexes.load`, and `structure.physical` may be paged at different native units.

### Capability matrix

Legend: **●** native/core concept; **◐** variant-, option-, store-, or adapter-dependent; **○** not inherent to the format.

| Format | Logical model | Physical structure | Byte ranges | Partition/data units | Encoding detail | Stored statistics | Pruning/index evidence |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| Parquet | ● | ● | ● | ● row groups/pages | ● | ● | ◐ page index/Bloom filter |
| ORC v1 | ● | ● | ● | ● stripes/index strides | ● | ● | ● row indexes; ◐ Bloom filters |
| Nimble | ● | ● | ● | ● stripes/chunks | ● recursive | ◐ | ◐ optional indexes |
| Arrow IPC | ● | ● | ◐ file form | ● record batches | ◐ dictionaries/compression | ○ | ○ analytic pruning |
| Lance | ● | ● | ● | ● fragments/pages | ● | ◐ | ● separate indexes |
| Vortex | ● | ● | ● | ◐ layout-defined | ● recursive | ◐ layout-defined | ◐ layout/statistics-defined |
| Zarr v3 | ● dtype/shape | ● | ◐ store/codec-dependent | ● N-D chunks | ● codec chain | ○ core | ◐ sharding offset index only |
| Avro OCF | ● | ● | ◐ block-level | ● blocks | ◐ codec/schema encoding | ○ | ○ |

| Format | Sequential access | Selective/random access | Multi-object topology | Query registration | Pushdown / storage-plan linkage |
| --- | :---: | :---: | :---: | :---: | :---: |
| Parquet | ◐ footer first | ◐ metadata/index-dependent | ◐ external chunks permitted | ● in DataFusion | ● projection/filter; engine-dependent page evidence |
| ORC v1 | ◐ tail first | ◐ index-dependent | ○ core | ◐ engine adapter | ◐ engine-dependent |
| Nimble | ● stripe scan | ◐ chunk-index-dependent | ○ core | ◐ Velox-oriented | ◐ adapter-dependent |
| Arrow IPC stream/file | ● | ◐ file batches; stream is forward-only | ○ core | ◐ batch/source adapter | ◐ projection; no format pruning statistics |
| Lance | ◐ | ● | ● manifests/fragments/files/indexes | ● DataFusion adapter | ● projection/filter/index paths |
| Vortex | ● | ● | ◐ source layer | ● available integrations | ● adapter/layout-dependent |
| Zarr v3 | ◐ chunk iteration | ● chunk/region; range depends on store | ● store hierarchy | ◐ domain adapter | ◐ domain adapter |
| Avro OCF | ● | ◐ block seek/split, not record lookup | ○ core | ● in DataFusion | ◐ coarse block/source behavior |

The matrix is deliberately not a product-support promise. It describes what a capable adapter could expose from the underlying format. Prisena should present `supported`, `available`, `loaded`, and `observed in this run` separately.

### Availability and evidence provenance

Use explicit evidence states. At minimum:

```text
Loaded            evidence was read and normalized
NotLoaded         the source indicates it may exist, but it was not fetched
NotPresent        inspection established that it is absent
Unsupported       this adapter cannot interpret it
Inaccessible      access policy, encryption, or credentials prevented reading it
Error             an attempted read failed or data was malformed
```

This preserves the current Parquet distinction between `Loaded`, `NotLoaded`, and `NotPresent`, and generalizes it without mislabeling an unavailable feature as absent. Each evidence value should record:

- target revision;
- provider/adapter ID and version;
- source-native kind and optional specification version/edition;
- collection timestamp or run scope;
- authoritative source location, such as footer field, byte range, manifest entry, or engine metric;
- limits, truncation, paging cursor, and warnings;
- whether the value is stored, calculated, inferred, or observed during execution.

## Proposed shared contract

The following is conceptual vocabulary, not an instruction to add all interfaces before a second real adapter exists.

### Access and target identity

`ConnectionProfile` is optional saved user configuration for an endpoint, catalog, or account. It should refer to credentials through the platform's secret store; credentials themselves are not inspection evidence.

`AccessContext` is the runtime ability to perform operations such as:

- read a local or remote byte range;
- list or read key/value objects;
- fetch a table manifest or catalog object;
- execute metadata/database requests;
- report access constraints and consistency semantics.

`ResourceLocator` is a path, URI, object key/prefix, table identifier, or database namespace plus a selector. A locator is not yet proof of identity.

`InspectionTarget` is the resolved, typed subject of inspection. It contains:

- target kind and display name;
- locator and access-context reference;
- detected interpreter stack;
- immutable or best-available `TargetRevision` identity;
- advertised capabilities;
- child/reference discovery handles.

`TargetRevision` is an identity scheme plus scheme-specific values. A Lance manifest version, database snapshot/token, object generation/ETag, and local `(canonical path, size, modification time)` are all legitimate schemes with different guarantees. Prisena's current local Parquet revision is explicitly not a content digest; the generic contract must not rename it as one.

### Interpreter stack

An `InterpreterAdapter` recognizes and interprets one layer. Examples:

```text
S3 access → Iceberg table snapshot → Parquet data file
Object-store access → Lance dataset version → Lance data file
Key/value store → Zarr group → Zarr array → sharding codec
Local bytes → Arrow IPC file
Database protocol → catalog/schema/table
```

Composition avoids two common traps:

- making every file adapter implement cloud authentication and object listing;
- making a table-format adapter duplicate the file-format interpreter for every data-file type.

Adapters expose capabilities through providers. A provider owns lazy loading, paging, limits, and evidence normalization. `ViewModule` is purely a presentation consumer that declares required and optional capabilities.

### Evidence graph

An `EvidenceGraph` contains typed nodes and typed relations. A node should retain its source-native kind and can additionally publish semantic roles for comparison.

Suggested semantic roles include:

```text
logical_schema      logical_field       physical_column
scan_partition      data_unit           encoded_stream
encoding            dictionary          statistic
pruning_structure   byte_range          manifest
snapshot            fragment            deletion_vector
```

Suggested relation types include:

```text
contains       describes       maps-to       references
backs          indexes         covers        derived-from
```

Only emit a relation when the source or engine provides evidence for it. For example, a logical nested field may `maps-to` several Parquet leaf columns; a Lance index `covers` a subset of fragments; a Zarr shard `contains` inner chunks; and an ORC row-index stream `indexes` a stream or row-index stride. The adapter must not manufacture a link merely because it would be convenient for the UI.

Containment edges can still produce a familiar navigator tree. Other edges power cross-highlighting, comparison, breadcrumbs, and “why was this range read?” explanations.

### Comparison contract

Cross-format comparison should use semantic roles and adapter-provided keys, never English labels or node positions. A comparison can align:

- logical fields by stable field ID where available, otherwise a qualified path with an explicit lower-confidence marker;
- scan partitions such as Parquet row groups, ORC stripes, Lance fragments, or Avro blocks;
- physical columns/streams by their mapping to a logical field;
- encodings by family and properties while retaining exact native names;
- statistics by statistic kind, logical field, scope, and null/ordering semantics;
- indexes by purpose, coverage, false-positive behavior, and loaded state;
- physical ranges by resource revision, offset, and length.

Some pairings are intentionally unavailable. For example, Arrow IPC has no native equivalent of Parquet page min/max statistics, and Zarr arrays do not inherently expose a relational column mapping. The UI should show `NotPresent` or `Unsupported`, not an empty or fabricated module.

## Plan and query integration

### Plan is execution evidence

DataFusion represents queries as logical plans and lowers optimized logical plans to physical `ExecutionPlan`s. Its `TableProvider::scan` seam receives projection, filters, and limit and returns an execution plan, making it the appropriate place to capture source-specific pushdown decisions. [DataFusion logical plans](https://datafusion.apache.org/library-user-guide/building-logical-plans.html), [DataFusion 54.1.0 `TableProvider`](https://docs.rs/datafusion/54.1.0/datafusion/datasource/trait.TableProvider.html), [custom table providers](https://datafusion.apache.org/library-user-guide/custom-table-providers.html).

Model an immutable `ExecutionRun` with:

- query text and execution mode;
- engine, engine version, relevant configuration, and adapter versions;
- start/end timestamps and terminal status;
- target bindings pinned to exact target revisions;
- one or more `PlanArtifact`s;
- bounded result preview and result totals;
- terminal metrics and warnings/errors;
- explicit collection limits.

Use phase-specific plan artifacts:

```text
logical.unoptimized
logical.optimized
physical.planned
physical.executed
```

The current Prisena behavior—retaining the exact executed physical-plan `Arc` for terminal metrics—should remain the evidence standard. A separately rebuilt physical plan is not the executed plan.

Keep the engine's raw textual/tree representation as authoritative evidence. A normalized plan graph is additive and engine/version namespaced. Node IDs are scoped to a run and phase; they must not be assumed stable across optimization or replanning.

### Scan bindings

A `ScanBinding` connects plan evidence to storage evidence without putting the plan under a storage node:

```text
ScanBinding
├── run ID + plan phase + plan node ID
├── target revision ID
├── requested projection / filters / limit
├── accepted and rejected pushdowns
├── planned partitions or ranges, when reported
└── references to observed evidence, when reported
```

Planning claims and execution observations must be separate:

| Planning evidence | Execution evidence |
| --- | --- |
| requested filter | rows/batches actually read |
| accepted pushdown | partitions/pages actually pruned |
| estimated rows/bytes | measured rows/bytes/time |
| planned partitions/ranges | observed resource/range reads |
| selected index | index lookup outcome and coverage |

Only show detailed physical links when the engine and source adapter emit them. A DataFusion Parquet scan might report row-group pruning without exposing page-level reads; the UI must not infer page access from predicates. Likewise, a generic Arrow batch source may provide no storage pruning evidence at all.

A run may scan several targets or scan the same target at different revisions. Joins, aggregates, exchanges, and projections do not necessarily map to storage nodes. This is why Plan is a peer evidence lens with cross-links, not another child in the storage hierarchy.

### Separate query adapters

Inspection and query support are independent:

- `InterpreterAdapter` answers “what is stored and how is it structured?”
- `QueryAdapter` answers “can this resolved target be registered with this engine, with which semantics?”
- `EngineAdapter` answers “which logical/physical plans and terminal metrics can be captured?”

DataFusion 54.1.0 includes core support for several listing/file sources and allows custom `TableProvider`s, but that does not mean every inspected format has equivalent pushdown, statistics, or plan evidence. [DataFusion crate documentation](https://docs.rs/datafusion/54.1.0/datafusion/).

This separation lets Prisena inspect a Nimble file before it can query it, query an Arrow batch source without claiming page statistics, or inspect database metadata through a protocol without exposing raw database-storage pages.

## UI consequences

The shared contract supports a modular macOS workbench without coupling the UI to Parquet names:

- A document tab binds to a target revision or execution run, not merely a path.
- Split panes can show different lenses—logical model, physical layout, metadata/indexes, values, or Plan—and preserve independent navigation state.
- Selecting a scan node can highlight its bound target and any evidenced fragments/stripes/row groups/ranges. Selecting storage evidence can list runs that read or pruned it.
- Format-specific modules can coexist with shared modules. For example, a Nimble encoding-tree module and a Lance index-coverage module can plug into the same workbench.
- Modules declare required capabilities and receive semantic theme tokens. Themes change appearance, never evidence meaning or status colors.
- Native terms remain visible. Shared semantic-role labels can be secondary comparison aids, such as “Scan partition · ORC Stripe 7.”
- Unsupported, unloaded, absent, inaccessible, and failed evidence must look distinct and remain keyboard-accessible.

The contract therefore supports draggable comparison layouts and quickly swappable themes without requiring every format to fit one fixed sidebar tree or one fixed set of cards.

## Recommended decisions

1. **Use `InspectionTarget`, not `File`, as the product-level subject.** A target may resolve to a file, stream, object prefix, array, dataset version, table snapshot, or database object.
2. **Split access from interpretation.** Keep credentials, range reads, object listing, and consistency behavior in `AccessContext`; keep Parquet/ORC/Nimble/etc. semantics in interpreter adapters.
3. **Make interpreter adapters composable.** Dataset/table formats resolve referenced resources and delegate their physical interpretation.
4. **Adopt an evidence graph with a containment lens.** Preserve source-native kinds and add typed semantic roles/relations for navigation and comparison.
5. **Use capabilities rather than a format switch.** Capability support, availability, load state, and collection limits are independent.
6. **Keep evidence providers separate from view modules.** This is the key seam for modular UI and theme work.
7. **Model Plan under immutable `ExecutionRun`.** Preserve raw phase-specific plans and exact terminal metrics; use `ScanBinding` for evidenced cross-links to target revisions and storage nodes.
8. **Keep format inspection separate from query integration.** A useful inspection adapter must not be blocked on DataFusion support, and queryability must not imply deep physical evidence.
9. **Design comparison around semantic roles and explicit confidence.** Do not rename ORC stripes, Parquet row groups, Lance fragments, and Avro blocks into a fictional universal unit.
10. **Do not create empty production seams yet.** Record the contract, then introduce the first generalized interfaces when a second real adapter is implemented, in line with the repository's architecture invariant.

## Suggested canonical terms

| Term | Definition |
| --- | --- |
| **Connection Profile** | Optional saved endpoint/account/catalog configuration; contains secret references, not inspection evidence |
| **Access Context** | Runtime capability to read bytes/objects or issue source requests under defined policy |
| **Resource Locator** | User- or adapter-supplied address before exact identity is resolved |
| **Inspection Target** | Typed, resolved subject of one inspection document |
| **Target Revision** | Scheme-qualified identity for the exact inspected object/snapshot/version |
| **Interpreter Adapter** | One composable layer that recognizes and explains source semantics |
| **Evidence Provider** | Lazy, bounded, paged producer of typed evidence for named capabilities |
| **Evidence Graph** | Source-grounded nodes and typed relations, including but not limited to containment |
| **Semantic Role** | Cross-format comparison role that supplements, never replaces, a source-native kind |
| **View Module** | UI component that consumes declared capabilities and renders evidence |
| **Query Adapter** | Registers a resolved target with a specific execution engine |
| **Execution Run** | Immutable query/execution evidence bound to exact target revisions |
| **Plan Artifact** | Authoritative plan representation at a named phase of a run |
| **Scan Binding** | Evidenced link from a plan scan node to target revision and optional physical evidence |

These terms are deliberately compatible with the existing workspace vocabulary: an Inspection Document can own an Inspection Target; a Document Tab displays that document; panes render different View Modules or Plan Artifacts; and Comparison aligns semantic roles across targets or runs.

## Research limits

- This study evaluates public format contracts and official integrations, not benchmark performance.
- Optional features vary by writer and implementation. The capability tables do not claim that every file or library exposes every marked feature.
- Encryption details, geospatial extensions, variant types, and every codec are intentionally omitted because they do not change the main abstraction decision.
- Lakehouse catalog/transaction formats and database-system storage deserve companion studies. Their object graphs and protocol-only targets reinforce the target/access/evidence separation, but should not be reduced to file-format rows in this matrix.
- Time-sensitive maturity statements should be rechecked before choosing an implementation dependency.
