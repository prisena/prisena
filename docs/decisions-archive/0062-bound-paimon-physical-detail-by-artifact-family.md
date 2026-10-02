# ADR-0062: Bound Paimon physical detail by artifact family

- **Status:** Accepted design on 2026-08-22; the exhaustive typed capability
  matrix and terminal reporting contract are implemented, while Physical
  Artifact Detail is not implemented
- **Implementation:** Phase 0 serializes every family/surface cell with exact
  support, basis, reason, and dependency revision. No terminal ORC, Avro, DV,
  HASH, index-payload, Blob, Vortex, or full-text detail cell is promoted by
  that infrastructure; the family-specific decoder, fixture, scale, local,
  remote, and native gates remain pending
- **Decision owner:** Repository owner
- **Amends:** ADR-0025's rule that ORC/Avro data-file drill-in and Preview are
  unavailable, while preserving its Parquet-only standalone Target action;
  ADR-0039's single Paimon-to-Parquet physical-leaf exception; and ADR-0051's
  Parquet-only active-child capture/File Reference projection
- **Relates to:** ADR-0025's Paimon-native routes and Physical File Rows,
  ADR-0041/ADR-0045's explicit bounded
  Parquet Introspect boundary, ADR-0050's atomic Open-time Structure Snapshot,
  ADR-0051's immutable format-native arenas, ADR-0052's versioned admission
  policy, and ADR-0059's explanation-first Physical Artifact Inspection
  workflow
- **Dependency baseline:** `paimon` and `paimon-datafusion` `0.4.0` at
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`, with their current workspace
  default features; Apache Paimon `master` vocabulary is comparison evidence,
  not the Prisena capability baseline
- **Scope:** Read-only physical inspection of artifacts reached from one
  revision-bound Paimon Table Format Target. This record adds no catalog,
  mutation, standalone ORC/Avro Target, search function, index builder,
  arbitrary byte reader, or universal format/storage interface.

## Context

Prisena already gives an active Parquet child a complete Open-retained physical
arena and keeps Page payload work behind explicit Introspect. Other Paimon
artifacts currently stop at their Manifest metadata even when the pinned reader
can query them. The missing families are not interchangeable:

- ORC, Avro, and Vortex are independent file formats;
- changelog is a Paimon semantic role over a physical data-file format;
- deletion vectors and dynamic-bucket HASH files are Paimon-native index
  payloads;
- a data file's embedded index and `extra_files` use a Paimon file-index
  container whose individual payload families have their own semantics;
- primary-key and Global Index families carry coverage and search-mode
  semantics that raw bytes cannot explain; and
- `.blob` and `.vector.vortex` files are dedicated-column artifacts whose rows
  are coordinated with ordinary data files rather than independent table rows.

Treating all of them as a generic binary child would erase those distinctions,
while eagerly retaining every payload at Open would make optional detail decide
whether an otherwise coherent table can be inspected. The pinned Rust source
also differs materially from Apache Paimon `master`: some decoders are private,
some vocabulary has no accepted fixture, and the current workspace does not
enable the pin's optional `vortex` or `fulltext` features.

## Decision

### Keep five evidence surfaces independent

Every physical artifact family declares its support independently across these
surfaces:

1. **Paimon semantic evidence** identifies the artifact's role in the selected
   Snapshot, its Manifest or Index Manifest provenance, identity, active state,
   partition/bucket/level or row-range association, and declared counts and
   sizes.
2. **Retained physical structure** is a complete, format-native arena captured
   during Open. It contains structure metadata, never an unbounded payload, and
   projects with zero source I/O after publication.
3. **Physical Artifact Detail** is an explicit, replaceable, bounded Live
   Source Read for one retained artifact or structural child. It may return
   typed decoded evidence and a fixed policy-bounded stored-byte sample. It is
   not lazy completion of the Open-time structure arena.
4. **Physical-row preview** is a bounded Live Source Read of the rows or
   positions one artifact physically stores. It never claims table-level merge,
   schema-evolution, changelog-completeness, DV application, or index-use
   semantics.
5. **Whole-table Query** remains the exact pinned Paimon provider registered as
   `data`. No physical leaf module and no artifact-detail decoder substitutes
   for Paimon's table semantics.

These are capabilities, not a fidelity ladder. Typed semantic metadata may be
more authoritative for a Paimon relationship than a payload sample, and a
successful table Query does not imply that Prisena can inspect the reader's
private physical structures.

### Separate build capability from instance availability

Capability is one exhaustive typed product contract, not a collection of
optional booleans or display strings:

```text
PhysicalArtifactCapability {
  family
  surface: semantic | retainedStructure | liveDetail | physicalPreview | artifactQuery
  support: implemented | notImplemented
  basis: pinnedDependency
       | prisenaOwnedPinnedFormat
       | dependencyFeatureDisabled
       | newerUpstreamVocabulary
  reason: null | CapabilityReason
  dependencyRevision
}

CapabilityReason =
    surfaceNotApplicable
  | wholeTableQueryOnly
  | productCut
  | decoderAndFixtureMissing
  | familyAdmissionGateNotPassed
  | dependencyFeatureDisabled
  | newerUpstreamVocabulary
  | unclassifiedExtraFile
```

`family` is a closed tagged union containing the rows in the two matrices below;
the decoder's original `indexType` string remains separate raw semantic
evidence and cannot invent another capability family. The five `surface`
values are exhaustive for every family. `artifactQuery` means a SQL/search
entry point against that child artifact; it does not describe
whether the independent pinned whole-table provider may internally consume the
artifact. `implemented` requires `reason = null` and may be emitted only after
the family/surface acceptance gate passes. `notImplemented` requires one typed
reason. This ADR's matrices select the target contract; because this record's
status is “not implemented,” the application must continue to report every new
surface as `notImplemented` until its corresponding gate passes.

`decoderAndFixtureMissing` means that the selected production decoder or an
accepted reference fixture is genuinely absent. Once both exist for ORC or
Avro but ADR-0066's final-layout scale, parser-safety, source-parity, or
performance gate has not passed, the exact reason is
`familyAdmissionGateNotPassed`; an implementation must not keep describing a
measured gate failure as missing decoder work. Passing that family gate changes
the selected cells and their fixed policy to `implemented` together.

`basis` has exactly four values:

- `pinnedDependency` means the exact workspace pin publicly supplies the
  typed evidence or operation used by Prisena;
- `prisenaOwnedPinnedFormat` means the format exists at that pin, but the
  inspection evidence is private, lossy, or exposed only through an interface
  that is too broad for Prisena's authority model, so Prisena owns a bounded
  read-only decoder tested against pinned/reference-written artifacts;
- `dependencyFeatureDisabled` means source exists at the pin but the accepted
  workspace feature set does not compile it; and
- `newerUpstreamVocabulary` means only newer Apache Paimon material establishes
  that typed family or semantic contract.

At `403a2b2`, only the `fulltext` and `vortex` capabilities discussed by this
record are optional-feature gated. Vector search, `vindex`, Lumina,
`VectorSearchBuilder`, `VindexIndexBuildBuilder`, `LuminaIndexBuildBuilder`,
and `HybridSearchBuilder` are default-compiled, public pin surfaces; this
decision deliberately calls none of those read/search/build interfaces. Their
absence from Prisena is `productCut` or `decoderAndFixtureMissing` with
`pinnedDependency`, never `dependencyFeatureDisabled`. Multivalue index
semantics in the surveyed taxonomy are `newerUpstreamVocabulary` at this pin.

The capability contract is separate from instance availability. Runtime
outcomes stay in their existing lifecycles:

- Open-retained structure uses Structure Availability: `available`,
  `unavailable`, `notImplemented`, `rejected`, `inactive`, `conflict`, or
  `notRetained` as legal for the subject;
- a Live Source Read returns a separate typed result:
  `available`, `unavailable { code, reason }`, or
  `notImplemented { basis, reason }`; it never rewrites Structure Availability;
- `notRetained` is an Open-only structure outcome and never a Live result;
  `rejected`, `inactive`, and `conflict` mint no live-read-capable reference;
- an invalid Session/reference/ordinal is a request error, not availability;
  and
- an unknown format version encountered by an implemented decoder is runtime
  `unavailable` with version evidence, while a recognized family whose build
  capability is absent is runtime `notImplemented` with the same typed basis
  and reason as its capability declaration.

`absent` is not a capability support value, basis, or failure. A genuinely
nonexistent optional artifact produces no artifact node or an empty complete
collection. A named artifact that should exist but is missing is
`unavailable`, `rejected`, or a root/closure failure according to its role; it
must not be softened to `absent`.

An all-or-nothing optional structure capture that cannot complete within its
frozen Open Budget is `notRetained`; it never publishes a prefix inventory.
Open Latest Revision is the only way to retry that retained structure under a
new policy. A separately implemented Live Source Read may still operate from an
independently retained artifact identity, but it must not fill or relabel the
missing structure arena.

### Address artifacts without paths, offsets, or a generic byte interface

An active ordinary or dedicated data-file identity may mint the existing File
Reference regardless of whether its physical format is Parquet, ORC, Avro, or
an implemented dedicated format. The File Reference remains one unique active
Paimon Data File Identity; it does not become a path and does not erase the
file's format.

Add a distinct **Paimon Artifact Reference** for a contained physical subject
that is not that active data-file identity: a changelog child, an active index
file named by an Index Manifest, one external file-index container, or one
declared DV/index payload relationship. Separate Manifest and Index Manifest
occurrences may retain their own provenance while sharing one captured
physical subject. A DELETE, inactive, rejected, conflicting, or unadmitted
occurrence mints no live-read-capable reference.

Only the validated Paimon walk mints either reference after containment,
Revision witnessing, deduplication, and remote object-closure admission. A
detail request supplies the Session, the correct opaque reference namespace,
and a typed structural ordinal when the retained arena defines one. It never
supplies a local path, object key, URL, source offset, length, codec, or byte
range. Returned offsets and lengths are descriptive evidence only.

The interface exposes no “read artifact bytes” command. Each implemented
family has a fixed response shape and a fixed policy-bounded stored sample.
Unknown `extra_files` and unknown index types therefore cannot turn an opaque
reference into arbitrary file access.

### Retain optional structure at Open; read payload only on explicit intent

Open always retains the complete Paimon semantic graph selected by the
Current Revision Account. It additionally attempts the optional physical
structure selected below, under format-specific count/read/retention axes in
the frozen Open Budget Policy. Every admitted local or remote source is
witnessed and final-validated exactly as ADR-0050 requires.

Failure of an optional ORC, Avro, file-index, or Blob structure decoder does
not by itself refuse Open or disable whole-table Query. It produces terminal
structure availability while the pinned provider remains the authority for a
later Query. Missing or drifted source, incomplete containment/object closure,
provider-inventory disagreement, a disabled reader needed by an active file,
or another fact that prevents correct whole-table semantics still disables
Query or refuses publication according to ADR-0050/ADR-0059.

Payload decode, positions, values, and bounded stored samples are Live Source
Reads unless the exact bytes are already retained as native Manifest evidence.
They validate the Snapshot root and exact artifact witness before and after
the operation, publish only after post-validation, and latch only the affected
artifact/Query scopes on confirmed drift. A parser failure against unchanged
bytes fails that detail request but does not make a successful Open disappear
or pre-judge whether the independent pinned table reader can query them.

### Keep physical formats in deep leaf modules and Paimon semantics in Paimon

Add `prisena-orc` and `prisena-avro` as frontend-independent leaf format
modules when their selected workflows are implemented:

- `prisena-orc` owns ORC file/type/Stripe/stream/index evidence and bounded
  physical-row reads;
- `prisena-avro` owns ordinary Avro OCF header/block evidence and bounded
  physical-row reads; and
- `prisena-parquet` remains unchanged and continues to own its Footer, Row
  Group, Column Chunk, Page, Preview, and Page Detail semantics.

Each leaf owns a small format-specific local capture entry point and, where
remote reads are required, its own format-specific caller-supplied random-read
interface. Local files and the contained S3 adapter are the two real access
adapters. The similar method shapes may duplicate a few lines deliberately;
they must not be factored into a public `FormatReader`, `ArtifactReader`,
`Storage`, or generic byte-range interface. Source authorization, credentials,
remote budgets, object revisions, and closure enforcement remain in
`prisena-core::remote_access` or the already guarded Paimon Operator and never
enter a leaf interface.

`prisena-paimon` composes these leaf arenas because the selected Paimon file is
physically Parquet, ORC, or Avro. This generalizes but preserves ADR-0039's
honest Paimon-to-Parquet exception: physical leaf modules do not call one
another, and only Paimon knows the parent artifact's table role. Core keeps the
Session union and performs no physical-format parsing.

Paimon-native DV, HASH, file-index-container, and `.blob` decoding stays in
focused private modules inside `prisena-paimon`. Those formats have no second
non-Paimon meaning, so separate public crates or decoder ports would be
hypothetical seams. A Vortex leaf module is not added while the accepted
dependency graph leaves `paimon/vortex` disabled and no accepted fixture
demonstrates its interface.

No new standalone ORC, Avro, Blob, or Vortex Inspection Target is introduced.
Nested physical inspection remains a projection of the Paimon Table Format
Target and retains its Paimon ancestry.

This explicitly amends ADR-0025's accepted statement that ORC- and Avro-backed
data files always report drill-in and Preview as unavailable. After each
family's gates pass, its nested drill-in and physical Preview become the typed
capabilities below. Until then the current `notImplemented` outcome remains
honest. ADR-0025's separate action to open a child as a standalone Inspection
Target remains Parquet-only.

## Artifact-family depth

Every cell below is
`support / basis` for `implemented`, or
`support / basis / reason` for `notImplemented`. The table is exhaustive over
the five capability surfaces. It is the selected post-acceptance target, not a
claim about the current unimplemented working tree.

| Artifact family | `semantic` | `retainedStructure` | `liveDetail` | `physicalPreview` | `artifactQuery` | Owner |
| --- | --- | --- | --- | --- | --- | --- |
| Active Parquet data | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-parquet` plus Paimon role |
| ORC data | `implemented / pinnedDependency` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-orc` plus Paimon role |
| Avro data | `implemented / pinnedDependency` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-avro` plus Paimon role |
| Parquet changelog | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` + `prisena-parquet` |
| ORC changelog | `implemented / pinnedDependency` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` + `prisena-orc` |
| Avro changelog | `implemented / pinnedDependency` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` + `prisena-avro` |
| Index Manifest occurrence | `implemented / pinnedDependency` | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |
| DV range/payload | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |
| Primary-key dynamic HASH payload | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |
| Embedded/external file-index container | `implemented / pinnedDependency` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |
| File-index family payload | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / productCut` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |
| Dedicated `.blob` | `implemented / pinnedDependency` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |
| Dedicated `.vector.vortex` | `implemented / pinnedDependency` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | future `prisena-vortex` leaf |
| Unclassified `extra_file` | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / unclassifiedExtraFile` | `notImplemented / pinnedDependency / unclassifiedExtraFile` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` | `prisena-paimon` |

### Parquet data and changelog children

The existing Parquet contract is the reference implementation and is not
broadened:

- active Parquet data files continue to retain Schema, Row Groups, Column
  Chunks, Pages, and optional Offset Index evidence at Open;
- Page Detail and its stored 64-byte sample remain explicit Live Source Read
  evidence admitted only by Introspect;
- Physical File Rows Preview remains distinct from table rows; and
- opening an active Parquet data child as a standalone Target remains the one
  supported child-as-target action.

A Parquet changelog child uses the same leaf structure and Preview
implementation through a Paimon Artifact Reference, but Paimon labels its role
and physical rows as produced changelog rows. It is never registered as the
table `data`, never shares the active-data File Reference namespace, and does
not synthesize missing changelog.

### ORC data and changelog children

`prisena-orc` captures a complete policy-admitted structure arena at Open:

- exact format/version, writer and compression provenance available from the
  postscript/footer;
- the physical type tree, field IDs where present, file row count, and
  file/column statistics with explicit declared-versus-derived provenance;
- every Stripe's ordinal, byte extent, row count, footer extent, column
  encodings, and stream descriptors; and
- typed presence and declared coverage of row indexes and Bloom filters.

The arena does not retain data streams, complete row-index postings, or Bloom
bitsets merely because they exist. A selected Stripe/column/stream Introspect
is an explicit Physical Artifact Detail Live Source Read and may return a
bounded decoded row-index/Bloom summary plus fixed stored samples. A physical
Preview returns bounded file rows under the file's write Schema and Paimon
system-column semantics.

The pinned Paimon reader already queries ORC, but its ORC metadata builder is
private. Structure and Preview therefore use a
`prisenaOwnedPinnedFormat` adapter over the exact `orc-rust` version resolved by
the workspace, with reference-written fixtures. Table Query continues through
the pinned Paimon provider; ORC structure success never proves Stripe pruning
or observed I/O for a Query Run.

### Avro data and changelog children

`prisena-avro` captures an ordinary Avro OCF arena at Open:

- magic/version, exact writer Schema, container metadata, codec, and sync
  marker evidence;
- every block's ordinal, declared record count, stored payload size, and
  framing extent; and
- complete block totals and any decoder warnings.

The inventory is complete or terminal. A range-aware implementation may skip
block payloads while walking framing records, but it may not publish the first
N blocks when the deadline, byte, or block-count budget is exhausted. A block
Introspect is a Live Source Read that may retain one fixed stored sample and a
bounded decompressed/decoded-record projection. Physical Preview reads bounded
rows through block ordinals and opaque cursors, never caller-provided byte
offsets.

The pinned Paimon query reader supports Avro but its implementation is private
and materializes an entire OCF file. Prisena therefore owns a range-aware
bounded adapter for inspection instead of reusing that whole-file behavior.
This is `prisenaOwnedPinnedFormat`; it does not change the provider's Query
path.

Manifest Lists, Manifests, and the Index Manifest also happen to use Avro, but
their product authority is the Paimon-native decoded occurrence/artifact graph.
They do not gain a second generic OCF route or an extra source read merely to
show container framing. Decoder-native values carry the exact dependency pin;
bounded raw Avro is not a replacement for their typed Paimon semantics.

### Changelog semantics

Paimon owns changelog meaning above the selected Parquet/ORC/Avro leaf:

- retain the declaring Snapshot and Changelog Manifest List, Manifest and entry
  occurrences, producer option, declared counts, physical format, write Schema,
  and association to the selected revision or admitted revision range;
- expose the physical child only when that exact changelog artifact was
  materialized and admitted;
- label bounded Preview rows as **Physical Changelog Rows**, preserving
  producer row kinds and system columns; and
- never render absence of a changelog list/file as “no logical changes.”

No changelog child receives a SQL editor or Execution Run. Table-level
`$audit_log`-like semantics, history ranges, and completeness belong to the
Revision Change Account, while this record owns only the physical child.

### Index Manifest and table-index metadata

Open retains every complete Index Manifest occurrence rather than only its
count. Its Paimon projection includes ADD/DELETE kind, partition, bucket,
index type, file identity, declared size and row count, provider-visible active
state, DV ranges/cardinalities, and Global Index row-range/field/source metadata
when the exact pinned decoder supplies them.

Index presence, coverage, provider visibility, planned use, and observed use
remain separate facts. This projection never labels every decoded occurrence
as active and never infers query use from an ADD entry or payload presence.

### Deletion-vector payloads

Open retains and relates the selected Index Manifest range, active data-file
identity, offset, length, optional declared cardinality, and provider-plan DV
association. It does not retain bitmap payloads or deleted positions.

Explicit DV Introspect uses a Paimon Artifact Reference that internally binds
the declared range. A focused Prisena-owned Paimon decoder reads only that
range, validates bounds, magic, format version, declared length, bitmap width,
and stored checksum when the format carries one, and returns:

- stored and decoded cardinality with an explicit agreement result;
- the bitmap representation/version and verified-versus-declared checksum
  status;
- a bounded ordered page of physical row positions through an opaque cursor;
  and
- a fixed bounded on-disk sample.

The WebView never submits the Index Manifest offset or length. Positions are
physical row ordinals in one associated data file, not primary keys, logical
rows, manifest DELETEs, or changelog rows. DV detail has no row Preview and no
standalone Query. The table provider remains responsible for applying the DV.

At the exact pin, DV metadata is public but the decoder and reader are private,
and its current internal byte decoder skips CRC verification. Inspection is
therefore `prisenaOwnedPinnedFormat`; it must not claim checksum verification
until Prisena actually performs it. The existing `pk_dv` history is sufficient
for metadata and non-empty/empty payload fixtures.

### Dynamic-bucket HASH payloads

Open retains the active HASH Index Manifest entries and their partition,
bucket, declared size, and row count. Payload bytes are not Open-retained.

Explicit HASH Introspect validates that the file length is four-byte aligned
and returns a bounded ordered page of signed big-endian `i32` key hashes plus
the declared/observed count and a fixed stored sample. It never presents a hash
as a key, reconstructs the original key, asserts a universal hash-to-bucket
mapping, or claims that one SQL predicate consulted the file.

The exact pin implements this flat format behind private table-write/read
code, so Prisena owns the small read-only decoder. The `dynamic_pk` fixture
provides four real HASH shards and their partition/bucket topology. HASH detail
has no Physical File Rows Preview or standalone Query.

### Per-data-file embedded indexes and extra files

The Paimon projection always retains a data file's complete embedded-index
bytes, `extra_files` occurrence order, declared relationship, and containment/
witness result. It never infers an extra file's role from a suffix alone.

When bytes decode as the pinned Paimon file-index container, Open may retain a
complete container arena containing version, header length, column names,
index-family names, empty/present state, and validated payload extents/lengths.
For an embedded container, this projection uses already retained bytes and
performs no Live Source Read. For an external sidecar, only the header and
extent inventory are Open-retained; payload samples are explicit Live Source
Reads through its Paimon Artifact Reference.

The exact pin publicly exports `FileIndexFormatReader` and `FileIndex`, but the
decoded header and its `IndexInfo` extents remain private. Its public
`read_bytes(start, length)` also accepts an arbitrary range, which is broader
authority than Prisena permits. Prisena therefore uses
`prisenaOwnedPinnedFormat`: a focused private decoder returns the fixed
container arena above, and no shell/core/leaf interface wraps or re-exports
`read_bytes`, its offsets, or its lengths as request authority.

The first physical-depth contract stops at the container envelope. Bloom,
Bitmap, Range Bitmap, BSI, or an unknown payload name remains typed semantic
inventory plus `notImplemented` payload detail until an exact pinned/reference
fixture and family decoder are accepted. A fixed bounded stored sample may
accompany an implemented container entry, but there is no generic payload dump,
row Preview, or index Query. Presence never becomes use.

An `extra_file` that does not validate as a selected known container retains
its Paimon relationship and terminal `notImplemented` detail with an
`unclassifiedExtraFile` reason. A parse attempt against a claimed known
container that fails on stable bytes is `unavailable`, not silently reclassified
as an arbitrary file.

### Primary-key and Global Index families

Prisena projects only what the exact pinned Index Manifest decoder actually
retains: type string, fields, source metadata, and row-range coverage. It may
derive bounded coverage gaps only from admitted row-range evidence under the
separate state/scan decisions. It does not enable an index-build, vector,
full-text, Hybrid Search, or index-specific query builder.

The families are distinct and use the same exhaustive cell notation as the
artifact matrix:

| Index family | Exact pin / feature / fixture fact | `semantic` | `retainedStructure` | `liveDetail` | `physicalPreview` | `artifactQuery` |
| --- | --- | --- | --- | --- | --- | --- |
| Primary-key dynamic HASH | Default-compiled private flat-`i32` decoder; `dynamic_pk` fixture | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `implemented / prisenaOwnedPinnedFormat` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / wholeTableQueryOnly` |
| Primary-key vector | Default-compiled private PK-vector readers; public default-compiled `VectorSearchBuilder`; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / productCut` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / productCut` |
| Primary-key full-text | PK full-text read/scan and public `FullTextSearchBuilder` require optional `fulltext`; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` |
| Sorted Global BTree | Default-compiled public BTree/build types, private scan composition; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / productCut` |
| Sorted Global Bitmap | Default-compiled private Bitmap reader and private scan composition; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / productCut` |
| Global vector Lumina | Public default-compiled Lumina reader/build surface; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / productCut` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / productCut` |
| Global vector IVF / `vindex` | Public default-compiled `vindex` reader/build surface; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / pinnedDependency / decoderAndFixtureMissing` | `notImplemented / pinnedDependency / productCut` | `notImplemented / pinnedDependency / surfaceNotApplicable` | `notImplemented / pinnedDependency / productCut` |
| Global full-text | Public Full Text search surface requires optional `fulltext`; no accepted fixture | `implemented / pinnedDependency` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` | `notImplemented / dependencyFeatureDisabled / dependencyFeatureDisabled` |
| Global Multivalue | Typed family semantics occur only in the surveyed newer upstream vocabulary at this pin | `notImplemented / newerUpstreamVocabulary / newerUpstreamVocabulary` | `notImplemented / newerUpstreamVocabulary / newerUpstreamVocabulary` | `notImplemented / newerUpstreamVocabulary / newerUpstreamVocabulary` | `notImplemented / newerUpstreamVocabulary / newerUpstreamVocabulary` | `notImplemented / newerUpstreamVocabulary / newerUpstreamVocabulary` |

For the two full-text rows, `semantic / pinnedDependency` means only the generic
Index Manifest type string and fields that the always-compiled decoder can
retain. Full-text-specific interpretation and every physical/search surface
remain `dependencyFeatureDisabled`. Likewise, the generic decoder may retain
an unknown string that a newer release calls Multivalue, but Prisena must not
label or interpret it as the typed Multivalue family; that row remains
`newerUpstreamVocabulary`.

`vindex` is not the optional Vortex data-file reader. `vindex`, Lumina,
`VectorSearchBuilder`, `VindexIndexBuildBuilder`, `LuminaIndexBuildBuilder`,
and `HybridSearchBuilder` are public/default-compiled at the pin. Prisena
deliberately does not call them: build methods are writes, search builders
would add an index-specific Query surface, and Hybrid Search is a query-route
composition rather than a physical artifact family. Their physical/search
cells are therefore `productCut` or `decoderAndFixtureMissing` under
`pinnedDependency`. Only `.vector.vortex` uses the optional `vortex` basis.

None of these payloads is routed through the per-data-file index container or
described as HASH or DV merely because all of them are “indexes.”

### Dedicated `.blob` files

Recognize an active `.blob` DataFileMeta as a Paimon dedicated-column file, not
an unknown ordinary data format. Paimon semantic evidence retains its write
columns, file write Schema, first-row-id/range, sequence/level/source facts,
physical record count, and relationship to the ordinary files with which
Paimon composes table rows.

A focused private Paimon decoder captures at Open the footer version, index
extent, complete row-position index, value/null/placeholder classification,
and payload-range coverage. It retains only policy-bounded raw footer/index
evidence, not all Blob values. Explicit Live detail/Preview may read selected
positions and return bounded value or array-element samples with truncation;
the presentation is **Dedicated Column Values**, not independent table rows.
Placeholders remain placeholders and are never rendered as null or empty
values.

The exact pin compiles this format but keeps `BlobFileIndex` and its reader
private, so the basis is `prisenaOwnedPinnedFormat`. No current tracked Paimon
table fixture exercises it; implementation cannot change the capability from
`notImplemented` to implemented until a reference-written fixture fixes scalar,
array, null, placeholder, rolling-file, and malformed-index oracles.

Whole-table Query may continue through the pinned provider when its normal
read path can compose the dedicated file. Prisena does not register a
`BlobReaderRegistry`, follow a BlobDescriptor URI, or expose an external Blob
read capability under this decision. A descriptor that would escape the
validated table closure remains non-authoritative bytes; supporting descriptor
dereference needs a separate access/closure decision.

### Dedicated `.vector.vortex` files

Recognize the suffix and retain its Paimon DataFileMeta, write columns,
file-write Schema, row range, physical counts, and dedicated-vector role as
semantic evidence. Do not treat it as an ordinary `.vortex` table or infer a
search index merely from the suffix.

The workspace's exact pin contains Vortex source behind the optional
`paimon/vortex` feature, but current dependency policy keeps only default
features. Therefore retained Vortex structure, payload detail, physical-row
Preview, and Query of a revision that requires such a file are
`notImplemented` with `dependencyFeatureDisabled`; whole-table Query is disabled
for that Session rather than allowed to fail into quietly incomplete rows.
No bounded raw prefix is offered as a substitute for the absent decoder.

If a later dependency-policy decision enables Vortex and a reference fixture
is accepted, create a `prisena-vortex` leaf module for Vortex-native structure
and rows, while `prisena-paimon` retains dedicated-vector role and composition.
That later record must measure the added dependency/retention cost and must not
enable vector search, Hybrid Search, or index builders merely to inspect the
file. A `.vector.parquet` child continues to reuse `prisena-parquet` and does
not wait for Vortex support.

## Acceptance contract

An implementation may mark a selected family/surface implemented only after:

- serialization/normalization tests cover every family × surface cell, reject
  unknown `support`, `basis`, or `reason` values, require a reason exactly when
  support is `notImplemented`, and keep capability distinct from retained
  Structure Availability and Live Source Read results;
- a reference-written clean fixture and malformed/adversarial variants fix the
  exact format version, structure, semantic, and terminal-availability oracle;
- local and contained S3 adapters return the same typed evidence through their
  independently guarded source implementations;
- deletion, mutation, or replacement after Open leaves retained structure
  unchanged while a later detail/Preview result is discarded on failed
  post-validation;
- every complete Open-retained collection hits an exact count/read/retention
  boundary with no prefix publication, and every Live response remains
  independently bounded;
- browser-mock evidence remains labelled mock and cannot satisfy native or
  remote acceptance;
- query tests prove that optional inspector failure does not replace Paimon's
  provider semantics, while a missing/disabled required reader closes Query;
  and
- dependency-feature tests prove that only `fulltext` and `vortex` use
  `dependencyFeatureDisabled`, that default-compiled vector/Lumina/`vindex`/
  Hybrid Search surfaces are never invoked, and that Multivalue remains
  `newerUpstreamVocabulary`; and
- dependency-pin, feature, parser-version, checksum, offset, physical-row, and
  index-use claims remain exact.

The current corpus already supplies ORC, Avro, Avro changelog, DV, and HASH
subjects. File-index sidecar, `.blob`, Global/primary-key index, and Vortex
capabilities need their selected fixtures before implementation. Exact numeric
limits belong to the later Paimon Deep Inspection budget decision and the
versioned Open/Live policies; this record fixes which bytes and counts require
limits, not their values.

## Consequences

Physical Artifact Inspection becomes deep where the current pin and real
fixtures provide a trustworthy contract: complete ORC/Avro container
structure, changelog physical rows, DV positions, HASH values, file-index
container envelopes, and Paimon `.blob` layout. It remains explicitly terminal
for families that would otherwise be guessed from `master`, a private builder,
or a disabled feature.

The Rust graph gains ORC and Avro leaf modules when those workflows are
implemented, and `prisena-paimon` becomes the explicit composer of several
physical child arenas. That cost buys locality: format upgrades stay in the
format leaf, while Snapshot/Manifest/index/changelog meaning remains in one
Paimon module.

Open becomes more expensive only for selected complete metadata arenas and
continues to admit or terminally classify them under one frozen policy.
Potentially large payloads and values remain explicit Live Source Reads. A
reader can therefore inspect a coherent table even when one optional physical
detail is unavailable, without allowing physical inspection to weaken
containment, Revision identity, or Query correctness.

## Rejected alternatives

### Add one universal physical-artifact tree and byte reader

Rejected because ORC Streams, Avro Blocks, DV positions, HASH values, Blob
placeholders, and index coverage have different identities and failure modes.
A generic tree would erase semantics, while a generic byte reader would bypass
the deep Session/reference interfaces.

### Put every decoder in `prisena-paimon`

Rejected for ORC, Avro, Parquet, and any later Vortex implementation because
their physical semantics are independent formats and have local/remote reuse.
Paimon-native DV, HASH, file-index, and Blob formats remain there because no
second real meaning justifies a public leaf seam.

### Retain every payload and decoded value at Open

Rejected because bitmap positions, index bodies, Blob values, and data streams
can dominate Open cost and would make optional curiosity control Session
publication. Open retains complete navigable structure; explicit intent admits
bounded payload evidence.

### Reuse Preview or Query as a generic artifact viewer

Rejected because physical rows, changelog rows, bitmap positions, and index
hashes are not interchangeable, and a child query cannot reproduce Paimon's
table merge semantics. Preview is offered only for row-shaped file families;
Query remains table-owned.

### Claim Apache Paimon `master` families from type strings

Rejected because a decoded name or newer documentation does not prove the
workspace pin, feature set, on-disk decoder, search mode, coverage, or fixture
oracle. Prisena retains the evidence and reports the exact terminal basis.

### Enable Vortex/full-text features or invoke vector/hybrid/build surfaces

Rejected because Vortex/full-text would broaden the accepted feature policy,
while default-compiled vector/hybrid/build interfaces would broaden the query
or write surface. Either change introduces behavior unrelated to read-only
structure and needs its own product/dependency decision plus a real inspection
fixture.

## Revisit conditions

Revisit this depth only when a real artifact and diagnostic workflow prove one
of the following:

- an accepted family-specific payload decoder can answer a question that the
  retained container envelope cannot;
- measured over-fetch requires a family-specific opaque detail cursor rather
  than the fixed bounded snapshot;
- the workspace dependency pin or feature policy changes;
- a standalone ORC, Avro, Blob, or Vortex Target becomes a separate product
  decision; or
- two genuinely substitutable physical adapters demonstrate a deeper common
  interface without erasing format-native evidence.

None of those conditions authorizes a WebView path, object key, source offset,
byte range, universal format registry, or Paimon-owned cloud FileIO.
