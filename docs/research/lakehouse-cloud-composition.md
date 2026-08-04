# Lakehouse tables and cloud-backed storage composition

- **Status:** Research note for design decisions
- **Researched:** 2026-07-30
- **Scope:** Apache Iceberg, Delta Lake, Apache Hudi, Apache Paimon,
  local files, Amazon S3, Google Cloud Storage, Azure Blob Storage, and the
  relationship between storage inspection and query-plan evidence
- **Source policy:** Primary sources only: project specifications and official
  project, cloud-provider, and Tauri documentation

## Decision summary

The proposed chain

> Connection → Inspection Target → Adapter → Structure Node / Evidence Module

has the right intent but is too linear for the systems surveyed.

Keep **Inspection Target** as the user-facing document concept, but revise the
underlying model in four ways:

1. Split `Connection` into an optional **Reference Provider** (catalog,
   metastore, or path resolver) and one or more **Access Providers** (local
   filesystem, S3, GCS, Azure Blob). A catalog can resolve a name without being
   the service that reads the resulting objects, and in some formats it is also
   part of revision authority.
2. Split the target into a **Target Reference** (what the user asked to open)
   and a **Resolved Target** (identity, root location, format, selected
   revision, and declared capabilities).
3. Make adapters compositional. A **Table Format Adapter** resolves a table
   revision into referenced resources; a **File Format Adapter** then inspects
   a referenced Parquet, ORC, Avro, Lance, or other file. An
   **Execution Adapter** separately owns query planning and execution evidence.
4. Represent truth as a typed **Resource Graph** and render one or more tree,
   timeline, and table projections from it. A single canonical parent/child
   tree is not faithful: Iceberg reuses manifests across snapshots, Hudi's
   metadata table is itself a Hudi table, and table metadata can point to
   auxiliary or externally located objects.

The recommended composition is:

```mermaid
flowchart LR
  Ref["Target Reference<br/>catalog name, path, or object URI"]
  RP["Reference Provider<br/>optional catalog / metastore / path resolver"]
  RT["Resolved Target<br/>identity + revision anchor + capabilities"]
  TF["Table Format Adapter<br/>Iceberg / Delta / Hudi / Paimon"]
  Graph["Typed Resource Graph"]
  AP["Access Provider(s)<br/>local / S3 / GCS / Azure"]
  FF["File Format Adapter(s)<br/>Parquet / ORC / Avro / Lance / …"]
  EA["Execution Adapter<br/>DataFusion / future engines"]
  Art["Evidence Artifacts<br/>plans / metrics / results / scan evidence"]
  Views["View Modules<br/>tree / timeline / table / plan / compare"]

  Ref --> RP --> RT
  Ref -. "path-only targets" .-> RT
  RT --> TF --> Graph
  TF --> AP
  Graph --> AP --> FF --> Graph
  RT --> EA --> Art
  Graph --> Views
  Art --> Views
```

`Connection` may remain a convenient UI label for a session-bound bundle of
reference and access providers. It should not be the identity of a target or a
required domain layer.

## The taxonomy must remain explicit

The surveyed systems occupy different layers:

| Layer | Examples | What it owns |
| --- | --- | --- |
| Access provider | local filesystem, S3, GCS, Azure Blob | locating, listing, metadata lookup, and byte-range reads under a provider-specific authorization context |
| Reference provider | Iceberg REST/Hive/Glue/JDBC catalog, a Delta metastore or catalog, Hudi HMS/Glue sync, Paimon filesystem/Hive/JDBC/REST catalog | resolving a logical identifier or reference; sometimes also selecting the authoritative current revision |
| Table format | Iceberg, Delta, Hudi, Paimon | table identity, schema/history, snapshot or timeline semantics, and the set of files visible at a revision |
| File format | Parquet, ORC, Avro, HFile, Lance, and newer format-specific choices | physical organization within one file |
| Execution engine | DataFusion now; possibly other engines later | logical, optimized, and physical plans; execution metrics and results |

These layers cannot be collapsed into one `format` field. Iceberg v1 tables can
contain Parquet, Avro, or ORC data files; Hudi 1.2 table version 9 can use
Parquet, ORC, HFile, or Lance base files; and Paimon chooses a data-file format
independently of its snapshot/manifest table format. Delta's current
user-facing creation path uses Parquet data files even though its protocol has
a format-provider field. See the
[Iceberg table specification](https://iceberg.apache.org/spec/),
[Hudi technical specification](https://hudi.apache.org/learn/tech-specs/),
[Paimon file-format specification](https://paimon.apache.org/docs/master/concepts/spec/fileformat/),
and [Delta protocol](https://github.com/delta-io/delta/blob/master/PROTOCOL.md).

Version and feature negotiation also belong to the table-format adapter, not
to the access provider. Iceberg format versions 1–3 are adopted while version
4 is under active development; Delta advertises reader/writer protocol
versions and table features; Hudi persists `hoodie.table.version`; and Paimon
persists schema and snapshot format versions. An adapter should report
`supported`, `partially supported`, or `unsupported` rather than attempting a
best-effort interpretation of unknown semantics.

## What is actually nested

### Apache Iceberg

A normal catalog-backed traversal is:

```text
catalog → namespace → table identifier
        → current table-metadata location
        → table metadata (table UUID, schemas, specs, refs, snapshots)
        → selected snapshot
        → manifest list
        → data manifests and delete manifests
        → data files and delete files
        → leaf file-format structure
```

The table metadata file records the table UUID, schemas, partition specs,
snapshot references, and snapshots. Each snapshot points to a manifest list;
each manifest lists data or delete files with partition data and metrics.
Manifests are immutable and may be reused across snapshots, so the truthful
shape is a graph rather than a tree. Iceberg v2 adds equality and position
delete files, and v3 can represent deletion vectors. The underlying data files
may be Parquet, Avro, or ORC.
[Iceberg specifies these relationships directly](https://iceberg.apache.org/spec/).

A catalog is more than a folder in the common metastore-backed scheme: it
atomically swaps the current table-metadata pointer. Iceberg also supports
path-based Hadoop tables, but the specification explicitly describes the
filesystem-table commit scheme as unsafe on object stores and local
filesystems. The REST catalog protocol additionally supports credential
vending or remote signing, demonstrating that reference resolution and byte
access are separate concerns even when a catalog helps authorize both.
See the [Iceberg table commit schemes](https://iceberg.apache.org/spec/) and
[Iceberg REST catalog specification](https://iceberg.apache.org/rest-catalog-spec/).

Iceberg versions 3 and earlier store fully qualified locations. The
in-development version 4 permits relative locations resolved against a table
base location, while still permitting absolute locations outside that base.
Therefore an Iceberg document cannot safely assume that every referenced file
uses the root target's provider or authorization scope.

### Delta Lake

A filesystem-managed Delta traversal is:

```text
table path
  → _delta_log JSON commits + checkpoint(s)
  → selected log version / reconstructed snapshot
  → active add actions + retained remove tombstones
  → logical file = data-file path + optional deletion vector
  → Parquet file structure and optional DV bytes
```

Each zero-padded JSON log file transforms version `v-1` into version `v`.
Checkpoints encode the reconciled actions needed to accelerate reconstruction.
A snapshot contains protocol and table metadata, the active file set,
tombstones, and application transactions. The metadata action contains a table
ID and the current schema and partition columns. A logical file is identified
by the data-file path plus its optional deletion-vector identity; a deletion
vector may be inline, relative to the table, or stored at an absolute
location. These are protocol facts, not directory inferences.
See the [Delta transaction-log protocol](https://github.com/delta-io/delta/blob/master/PROTOCOL.md).

Delta can be opened by path or by a name registered in a metastore; official
batch documentation shows both forms.
[Delta batch reads](https://docs.delta.io/delta-batch/) do not by themselves
make every metastore the commit authority.

The newer `catalogManaged` table feature changes that relationship materially.
For such a table, the managing catalog is authoritative for ratified commits,
readers must contact it for unpublished commits, and direct filesystem access
is unsupported. A staged file's existence does not prove that its commit won.
This is decisive evidence that `Catalog → storage path` cannot be modeled as a
one-time lookup followed by an independent format adapter.
See [Delta's catalog-managed table protocol](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#catalog-managed-tables).

### Apache Hudi

A Hudi traversal is:

```text
optional catalog name → table base path
  → .hoodie/hoodie.properties
  → .hoodie timeline and timeline history
  → selected completed instant
  → storage partition
  → file group (stable file ID)
  → file slice at the selected instant
  → optional base file + ordered log files
  → leaf base/log file structure
```

The base path is the self-describing storage root. The `.hoodie` directory owns
the timeline, table properties, metadata, and indexes. A snapshot read first
selects a timeline instant, then selects the applicable file slice for each
file group. A slice can combine an optional base file with log files; treating
the visible directory contents as the snapshot would include uncommitted,
replaced, or obsolete files. See the
[Hudi technical specification](https://hudi.apache.org/learn/tech-specs/) and
[storage-layout documentation](https://hudi.apache.org/docs/storage_layouts/).

Hudi's metadata table under `.hoodie/metadata` is itself a merge-on-read Hudi
table. It stores file listings, column and partition statistics, Bloom filters,
record indexes, and secondary/expression indexes. This recursion alone rules
out a closed enum of hard-coded physical levels.

Hudi's database and table names are persisted in `hoodie.properties`, and
engines can register or synchronize the table with HMS or Glue. The storage
timeline remains the source needed to construct a snapshot; a synchronized
external catalog should be represented as a discovery/mirror relationship
unless a concrete integration proves stronger authority.
[Hudi's SQL DDL documentation](https://hudi.apache.org/docs/next/sql_ddl/)
distinguishes catalog definitions from external table locations, while the
[Hudi specification](https://hudi.apache.org/learn/tech-specs/) defines the
on-storage state.

### Apache Paimon

A Paimon traversal is:

```text
catalog → database → table
  → selected branch/tag and snapshot ID
  → schema file
  → base/delta/changelog manifest list(s) + optional index manifest
  → manifests
  → partition → bucket
  → data, changelog, table-index, and per-file index resources
  → leaf file-format structure
```

Snapshot files are JSON. Snapshot IDs begin at 1 and are continuous; a snapshot
references its schema, base and delta manifest lists, optional changelog
manifest list, and optional index manifest. Manifest lists and manifests are
Avro files. Data files live under partition and bucket paths and can have
separate index files or embedded index bytes. See the
[Paimon snapshot specification](https://paimon.apache.org/docs/master/concepts/spec/snapshot/),
[manifest specification](https://paimon.apache.org/docs/master/concepts/spec/manifest/),
[data-file specification](https://paimon.apache.org/docs/master/concepts/spec/datafile/),
and [file-index specification](https://paimon.apache.org/docs/master/concepts/spec/fileindex/).

Paimon supports filesystem, Hive, JDBC, and REST catalog metastores and
recommends catalog access. The catalog identifier is `database.table`; a
metastore can supply a true table UUID, but the table API's fallback UUID is
the full name, so code must not assume a stable UUID exists across all catalog
implementations. See the
[Paimon catalog documentation](https://paimon.apache.org/docs/master/concepts/catalog/),
[catalog API](https://paimon.apache.org/docs/master/program-api/catalog-api/),
and [official Table API](https://paimon.apache.org/docs/master/api/java/org/apache/paimon/table/Table.html).

Paimon branches and tags are first-class references to table state, while tags
can retain manifests and data files that snapshot expiration would otherwise
remove. A target reference therefore needs an explicit ref selector instead of
overloading the table name.
See [Paimon branch management](https://paimon.apache.org/docs/master/maintenance/manage-branches/)
and [tag management](https://paimon.apache.org/docs/master/maintenance/manage-tags/).

## Cross-format comparison

| Table format | Logical entry | Durable format identity | Revision anchor | Principal metadata route | Referenced leaf content |
| --- | --- | --- | --- | --- | --- |
| Iceberg | catalog + namespace + table, or a location-based table | required table UUID in table metadata | selected snapshot ID, table-metadata location, and catalog pointer observation | table metadata → snapshot → manifest list → manifests | data files plus position/equality delete files or deletion vectors; Parquet/Avro/ORC |
| Delta | catalog/metastore name or table path | `metaData.id` UUID | log version; for `catalogManaged`, latest ratified version returned by catalog | log commits + checkpoint → reconciled snapshot | Parquet data files plus optional inline/relative/absolute deletion vectors |
| Hudi | base path, optionally discovered through a catalog registration | base path plus persisted database/table configuration; no portable table UUID is established by the surveyed spec | completed timeline instant and table version | `.hoodie` properties/timeline → partitions → file groups → file slices | base files and log files; base format can be Parquet/ORC/HFile/Lance |
| Paimon | catalog + database + table | catalog UUID when supplied; otherwise full-name fallback | branch/tag plus snapshot ID and schema ID | snapshot → manifest lists → manifests → partition/bucket | data/changelog/index files; selected leaf format is independent |

The table's revision anchor and an individual object's revision are different.
For example, an Iceberg snapshot identifies the expected file set, while an S3
version ID or GCS generation identifies the exact bytes observed for one file.
Both should be captured when available.

## Object location, identity, and revision

### Local file

Prisena currently treats canonical path, byte length, and modification time as
a source revision and explicitly does not call it a content digest. That is a
reasonable local observation stamp, but the generalized type should call it a
`RevisionObservation`, not a universal `RevisionId`. See the current
[architecture description](../ARCHITECTURE.md#source-revision).

### Amazon S3

S3 has a flat bucket/object model. A key uniquely identifies an object name
inside a bucket; slash-separated folders are a prefix/delimiter projection.
With versioning enabled, bucket + key + version ID identifies a specific
object version. Without a version ID, retain the observed ETag, size, and last
modified time and use conditional requests throughout an inspection.
[AWS documents object keys and prefix projections](https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-keys.html)
and the
[bucket + key + version identity](https://docs.aws.amazon.com/AmazonS3/latest/userguide/UsingObjects.html).

An S3 ETag must not be labeled a content digest. It is not an MD5 digest for
multipart uploads or several encryption modes.
[AWS's object-integrity documentation](https://docs.aws.amazon.com/AmazonS3/latest/userguide/checking-object-integrity-upload.html)
states those exceptions explicitly.

### Google Cloud Storage

GCS object identity is bucket + object name + generation. Every replacement
gets a new generation, and name + generation identifies an immutable object
even when old generations are not retained. Metageneration separately tracks
metadata changes for that generation.
[GCS defines this identity and immutability](https://docs.cloud.google.com/storage/docs/objects)
and its
[object metadata model](https://docs.cloud.google.com/storage/docs/metadata).

GCS specifically warns that successive range reads without a generation can
mix bytes if the object is replaced. That maps directly to footer-oriented
file inspection: resolve a generation first, then pin all metadata and range
reads to it.
See [GCS consistency guidance](https://docs.cloud.google.com/storage/docs/consistency)
and [request preconditions](https://docs.cloud.google.com/storage/docs/request-preconditions).

### Azure Blob Storage

Azure's resource path is storage account → container → blob, normally exposed
as
`https://<account>.blob.core.windows.net/<container>/<blob>`.
When blob versioning is enabled, each version has an immutable version ID; if
no version is selected, ETag-based conditional reads can bind an inspection to
the observed current blob.
See the [Azure storage-account namespace](https://learn.microsoft.com/en-us/azure/storage/common/storage-account-overview),
[blob versioning](https://learn.microsoft.com/en-us/azure/storage/blobs/versioning-overview),
and [conditional header semantics](https://learn.microsoft.com/en-us/rest/api/storageservices/specifying-conditional-headers-for-blob-service-operations).

### Consequences for the common model

Use a structured locator rather than an unparsed display string:

```text
ResourceLocator {
  scheme,
  authority,       // local volume, bucket, storage account, endpoint, ...
  pathOrKey,
  providerOptions  // region/endpoint/tenant hints, never credentials
}

ObjectRevision {
  providerRevision // local observation, S3 versionId, GCS generation,
                   // Azure versionId, or a conditional ETag observation
}
```

Do not infer directory semantics from `/` in object names. Provider adapters
may emit typed `prefix` projection nodes for navigation. Listings must remain
lazy and paged: S3 uses continuation tokens, GCS returns `nextPageToken`, and
Azure returns `NextMarker`.
See the official [S3 ListObjectsV2](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html),
[GCS Objects.list](https://docs.cloud.google.com/storage/docs/json_api/v1/objects/list),
and [Azure List Blobs](https://learn.microsoft.com/en-us/rest/api/storageservices/list-blobs)
contracts.

## Proposed interfaces and terminology

These are domain terms, not a request to implement production remote seams
now.

### Reference and resolution

- **Target Reference** — user intent: a local path, object URI, table location,
  or `{ referenceProvider, namespace, name, refSelector }`.
- **Reference Provider** — resolves a logical reference and states its
  authority role:
  `discovery-only`, `metadata-pointer`, or `commit-authority`.
- **Resolved Target** — immutable session description containing logical
  identity, format identity, root locator, selected revision anchor, and
  advertised capabilities.
- **Revision Anchor** — format-specific state selector: Iceberg snapshot,
  Delta version, Hudi instant, Paimon snapshot/ref, or provider object version.
  It is typed, never a generic string called `version`.

### Reading and interpretation

- **Access Provider** — provider-specific, read-only operations such as
  metadata lookup, bounded range read, and paged listing. One resolved table
  may require multiple access providers because its metadata can reference
  absolute or external locations.
- **Table Format Adapter** — validates format version/features, resolves a
  table revision, and emits typed nodes and references.
- **File Format Adapter** — inspects one pinned object revision and emits the
  file's physical structure.
- **Resource Node** — an identified table, revision, metadata object, partition,
  manifest, file group, file slice, file, index, or format-internal structure.
- **Resource Edge** — a typed relationship such as `resolves-to`,
  `snapshot-of`, `references`, `contains-logically`, `materialized-by`,
  `deletes-from`, or `encoded-as`.
- **Resource Graph** — canonical inspection truth. A tree or timeline is a
  view projection and may repeat a shared node with a link badge rather than
  inventing ownership.

### Evidence and presentation

- **Evidence Artifact** — immutable observed or derived evidence with
  provenance and revision bindings: schema, statistics, scan selection, plan,
  metrics, result preview, warning, or error.
- **View Module** — a presentation plugin that declares which node/artifact
  capabilities it can render. Themes style semantic tokens exposed by modules;
  they do not change evidence semantics.
- **Comparison Capability** — an adapter-declared common projection such as
  schema, snapshot history, file statistics, or physical file structure.
  Merely sharing a label such as `partition` is not enough to promise a valid
  cross-format diff.

## Plans are a separate evidence axis

Storage structure and query plans meet at revision bindings, but neither is a
child of the other.

There are at least two different kinds of planning evidence:

1. **Format scan-planning evidence** — why a table-format adapter selected or
   pruned manifests, partitions, files, delete files, or indexes for a
   revision. Iceberg, for example, uses manifest-list and manifest statistics
   during scan planning; Paimon manifests likewise carry partition and file
   statistics. See the
   [Iceberg manifest specification](https://iceberg.apache.org/spec/#manifests)
   and
   [Paimon manifest specification](https://paimon.apache.org/docs/master/concepts/spec/manifest/).
2. **Execution-engine plan evidence** — the engine's logical, optimized,
   physical, and terminal-metrics representations for a query over one or more
   bound targets.

An execution artifact should minimally bind:

```text
PlanArtifact {
  engineId,
  engineVersion,
  planKind,              // logical, optimized, physical, terminal metrics, ...
  queryOrOperation,
  targetBindings: [
    { documentId, exposedName, targetIdentity, revisionAnchor }
  ],
  representationKind,    // authoritative text or structured graph
  payload,
  provenance
}
```

The current DataFusion integration preserves the exact executed physical-plan
`Arc` and renders terminal metrics after draining it; its plans are
authoritative text projections, not a stable node/edge DAG. Preserve that
honesty in the generalized interface.
See the current [plans and metrics contract](../ARCHITECTURE.md#plans-and-metrics).

A plan view module can sit beside a structure view and follow selection, but it
may draw a `scans` or `produced-by` edge only when the execution adapter emits
real identifiers that can be resolved to graph nodes. It must not parse
display text and present guessed lineage as evidence.

This separation also handles multi-target queries naturally: one Plan artifact
can bind several pinned table revisions, while each document retains its own
resource graph and comparison panes.

## Security and capability implications for a local macOS inspector

This research does not choose a credential storage or login design. It does
establish constraints that any later remote-source decision must satisfy.

1. **Keep authorization in the native layer.** AWS SDKs, Google Application
   Default Credentials, and Azure's default credential chain all resolve
   credentials from provider-specific environments and can refresh temporary
   tokens. Credentials, signed URLs, SAS query strings, session tokens, and
   catalog-vended credentials must not enter WebView DTOs, evidence text,
   errors, logs, or document-tab identity. See the
   [AWS credential provider chain](https://docs.aws.amazon.com/sdk-for-swift/latest/developer-guide/credential-providers.html),
   [Google ADC overview](https://docs.cloud.google.com/docs/authentication),
   and [Azure DefaultAzureCredential](https://learn.microsoft.com/en-us/python/api/azure-identity/azure.identity.aio.defaultazurecredential).
2. **Grant read capabilities, not generic remote access.** A first remote
   inspector would need narrowly scoped catalog discovery/metadata reads and
   object metadata/list/range-read operations. It should not receive object
   write/delete, table commit, maintenance, shell/process, or arbitrary network
   proxy capabilities.
3. **Authorize every followed reference.** Table metadata can point outside
   its root. Resolve each locator through an allowed provider and scope; do not
   let a trusted catalog silently turn the application into a reader for an
   arbitrary local path or host.
4. **Pin revisions throughout multi-request reads.** Prefer immutable provider
   versions. Where they are unavailable, use conditional requests and fail the
   document as changed rather than combining bytes from different observations.
5. **Preserve paging and budgets.** Catalog listings, object listings,
   snapshots, manifests, plans, and schema text all need independent item,
   depth, text, and total-response budgets. A prefix tree is a paged projection,
   not permission to enumerate a bucket recursively.
6. **Make capability changes explicit.** Tauri capabilities constrain which
   WebViews can invoke commands, but do not repair overly broad Rust-side
   checks. Adding native networking and provider-config access requires a new
   capability and security review. Tauri also recommends a restrictive CSP and
   warns against remote WebView content. See the
   [Tauri capabilities model](https://v2.tauri.app/security/capabilities/) and
   [Tauri CSP guidance](https://v2.tauri.app/security/csp/).

An **Access Context** should be a process-local handle referenced by opaque ID,
not serialized credential material. Whether such contexts can be saved,
shared, or restored is a separate product and threat-model decision.

## Assessment of the original model

| Original concept | Assessment | Revision |
| --- | --- | --- |
| Connection | Useful UI grouping, unsound as one semantic dependency | Split into `Reference Provider`, `Access Provider`, and process-local `Access Context` |
| Inspection Target | Keep as the document-level concept | Distinguish `Target Reference` from immutable `Resolved Target` |
| Adapter | Too broad | Compose reference, table-format, file-format, access, and execution adapters |
| Structure Node | Keep, but not as a fixed universal tree | Use typed `Resource Node` + `Resource Edge` in a canonical graph |
| Evidence Module | Conflates evidence with its renderer | Split immutable `Evidence Artifact` from pluggable `View Module` |
| Version / revision | Too easy to flatten into one string | Use format-specific `Revision Anchor` plus per-object `Object Revision` |
| Plan | Missing from the chain | Model as an execution evidence artifact bound to one or more resolved target revisions |

## Recommended design decisions to carry forward

1. Adopt the five-way distinction among reference provider, access provider,
   table format, file format, and execution engine.
2. Make `Target Reference → Resolved Target@Revision` the open-document
   boundary.
3. Use a typed resource graph as truth and let the macOS UI project it into
   navigators, timelines, tables, and comparison panes.
4. Require explicit format/version capabilities and recursive adapter
   composition for leaf files and metadata tables.
5. Bind every plan, metric set, and result preview to exact resolved target
   revisions. Keep text plans labeled as text until an engine supplies a real
   structured graph.
6. Treat cloud access and credential persistence as a later security decision;
   do not let the abstraction itself imply that remote access is implemented.

Open implementation choices deliberately left unresolved by this research:

- which catalog and cloud providers are supported first;
- which official/native SDKs implement each access provider;
- credential acquisition, persistence, renewal, and logout behavior;
- whether a table opened by path may later be associated with a catalog;
- exact graph-node identity and cache eviction rules;
- which cross-format comparison capabilities are product-worthy;
- total metadata, listing, plan, and IPC byte budgets.
