# Avro and CSV interface options after the ORC charter

- **Status:** design research; no implementation or capability claim
- **Date:** 2026-08-23
- **Question:** what is the maximum-flexibility interface alternative for adding
  standalone Avro OCF and CSV without a runtime format registry, a universal
  Structure tree, or format semantics leaking into shared callers?
- **Scope:** local and contained-S3 standalone targets, the already accepted
  Paimon Avro physical-child contract, frontend composition, native commands,
  budgets, and acceptance. This note does not change the accepted Paimon Query
  Scan ownership or the accepted Paimon ORC/Avro family gate.

> **Decision follow-up:** #181 through #188 retain this note's explicit leaf
> Modules and private capability-plane analysis but supersede its flexible CSV
> and dependency paper options. The selected contract is exactly
> `csv-standard-v1`, CSV has no inference/index/options/Paimon branch and adds
> exactly three commands, Arrow Avro `async`/`object_store` stay disabled, CSV
> Open wire is candidate 24 MiB, and Paimon maps writer-Schema Physical File
> Rows above the Avro leaf. The final charter is #188.

## Answer in one paragraph

Keep `prisena-avro` and `prisena-csv` as explicit deep leaf Modules, keep Rust
Session and Paimon composition as closed exhaustive unions, and make the planned
sealed frontend Inspection Format Host **capability-shaped** rather than one
monolithic adapter call. The host has separate statically dispatched planes for
state/effects, Editor, navigation, Outline, Tools, Preview, Physical entries,
Evidence, picker, Latest-Revision route migration, and Paimon physical-child
projection. It imports a fixed compile-time set and has no registration method,
map lookup, dynamic import, downcast, arbitrary invoke, or generic Structure
node. Avro retains evidence declared by the OCF bytes. CSV instead retains an
immutable `CsvReadContract`: a revision-bound interpretation of bytes whose
dialect and effective schema may be user-selected or inferred. This wider host
Interface maximizes independent evolution of callers, but it should be composed
with the already accepted six-operation sealed host rather than replace its
ownership model: expose the six operations externally and keep the extra planes
as private host-internal seams until two callers need them.

## Fixed constraints and decisions this option does not reopen

1. The format seam stays at the Inspection Session. Format-native evidence does
   not become a universal tree. The current decision is recorded in
   [ADR-0026](../decisions-archive/0026-place-the-second-format-seam-at-the-session.md).
2. ORC's charter keeps a pure retained subject, core-owned source/operation/
   admission authority, a private streaming provider, explicit closed-world
   dispatch, and a sealed compile-time frontend host. This alternative preserves
   all of those properties.
3. The accepted future-format paper exercise already fixes one explicit
   `prisena-avro` leaf, seven Avro commands, zero peer-format implementation
   edits, and an Avro deletion gate. This note elaborates a flexible host shape;
   it does not turn that leaf into a plugin.
4. ADR-0065 fixes Paimon Query Scan evidence to the exact physical-plan instance
   through one compiled `prisena-query` contributor Interface. Avro and CSV do
   not add a runtime contributor registry, replan, parse display text, or move
   Run ownership into native core.
5. ADR-0066 fixes the Paimon Avro family gate: 64 MiB final retained
   representation, 128 MiB working high-water, 64 MiB metadata source reads,
   128 MiB contained-remote wire bytes, a 15-second family sub-deadline, and
   100,000 OCF Blocks per Session and subject. Retained Structure, Live Detail,
   and Physical Preview activate together only after the complete 1k/10k/100k
   local and contained-remote matrix passes. This note reuses that gate verbatim.
6. The accepted ADR block now ends at ADR-0066 in the implementation worktree.
   Any Avro/CSV decision record must use the next free number after that block;
   no file number should be guessed before rebasing and recounting.

## Source-grounded facts that shape the Interface

### Avro OCF is self-describing, blocked binary evidence

An Avro Object Container File starts with `Obj\x01`, a metadata map containing
the required writer schema and optional codec, a 16-byte sync marker, and data
blocks containing a record count, encoded payload size, payload, and repeated
sync marker. The schema is stored with the file; those facts are format-native
claims made by the bytes, not application settings. See the official
[Avro 1.12 Object Container File specification](https://avro.apache.org/docs/1.12.0/specification/#object-container-files).

The workspace currently resolves Arrow `58.4.0` and carries
`apache-avro 0.21.0` transitively through the pinned Paimon graph. DataFusion `54.1.0`
ships Avro only behind its non-default `avro` feature, while CSV is an ordinary
dependency of the default graph; this is explicit in the
[DataFusion 54.1.0 manifest](https://github.com/apache/datafusion/blob/54.1.0/datafusion/core/Cargo.toml#L41-L73).

The published DataFusion Avro opener is not an acceptable contained-S3 adapter
for Prisena. It receives a general `ObjectStore`, performs `get` for the object,
and, for a streaming payload, calls `bytes()` and materializes the complete
object before constructing its synchronous reader. It also probes the writer
schema before building the real reader. See the exact
[DataFusion 54.1.0 `AvroSource`](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-avro/src/source.rs#L114-L234).
Prisena therefore needs a private FileSource/FileOpener over a purpose-bound
reader, not the built-in opener and not a raw `ObjectStore` passed into
DataFusion.

Arrow Avro `58.4.0` has useful asynchronous range-reader machinery, but the
published decoder is not itself an untrusted-input admission boundary. Its
Header decoder grows metadata buffers and casts declared key/value lengths to
`usize`, while its Block decoder reserves the declared stored block size before
a caller-owned Prisena limit can intervene. See the exact
[Header decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/header.rs#L188-L344)
and [Block decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/block.rs#L65-L138).
An audited upstream fix or immutable fork with caller-owned ceilings is a
prerequisite; merely reserving outside those calls is not a bound.

### CSV is an interpretation contract, not embedded metadata

RFC 4180 describes a common CSV grammar but explicitly permits a header to be
present or absent, and quoted fields may contain commas, quotes, and line
breaks. A newline is therefore not always a record boundary. See
[RFC 4180](https://www.rfc-editor.org/rfc/rfc4180.html#section-2).

Arrow's CSV reader makes the interpretation choices explicit: header,
delimiter, escape, quote, terminator, comment, null regex, and truncated-row
policy; its schema inference reads either all records or a caller-bounded number
of records. See Arrow `58.4.0`
[`arrow_csv::reader::Format`](https://docs.rs/arrow-csv/58.4.0/arrow_csv/reader/struct.Format.html).
DataFusion adds `newlines_in_values`, schema-inference record count, explicit
schema, compression, and related options; it disables byte-range repartitioning
when values may contain newlines. See
[`CsvReadOptions`](https://docs.rs/datafusion/54.1.0/datafusion/datasource/file_format/options/struct.CsvReadOptions.html)
and the exact
[`CsvSource`](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-csv/src/source.rs#L274-L405).

Consequently, `.csv` plus readable UTF-8 cannot prove a dialect or a schema.
Recognition is suffix-only and non-authoritative. Open must freeze one explicit
interpretation; Preview and Query must consume that exact same interpretation.

### Paimon composition is not symmetric for these two formats

The pinned Paimon Rust reader at
`403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` dispatches physical data readers for
Parquet, ORC, and Avro but not CSV, and its current Avro implementation reads
the complete file into memory before decoding. See the immutable
[`FormatFileReader` dispatch](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/mod.rs#L166-L211)
and [Avro reader](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/avro.rs#L38-L78).
Apache Paimon 1.3's `file.format` configuration likewise names Parquet, ORC,
and Avro for ordinary table data, even though separate format-table surfaces
can support CSV. See the official
[Paimon 1.3 configuration reference](https://paimon.apache.org/docs/1.3/maintenance/configurations/#file-format).

Therefore this design composes Avro into the already accepted Paimon physical
family. It does **not** invent a Paimon CSV data-child or whole-table CSV bridge.
That would require a later dependency, semantic, fixture, and admission decision
after ADR-0066.

## Maximum-flexibility design: static capability planes

### Module topology

```text
prisena-model       prisena-capture       prisena-query
      ^                    ^                    ^
      |                    |                    |
      +---- prisena-avro --+                    |
      +---- prisena-csv  --+                    |
               ^                                |
               |                                |
       prisena-paimon ---------------------------+
               ^
               |
          prisena-core
               ^
               |
           src-tauri

frontend:
  inspectionFormats/avro   inspectionFormats/csv
             \                 /
              sealed Inspection Capability Host
                           |
                  Workbench callers and Views
```

`prisena-paimon` depends on `prisena-avro` only for the already accepted Avro
physical family. It does not depend on `prisena-csv`. The two new leaf Modules
do not depend on each other, Parquet, ORC, Paimon, core, Tauri, or React.
`prisena-query` remains format-blind and retains ADR-0065's contributor
Interface unchanged.

### Why explicit leaves and a capability-shaped host are complementary

| Concern | Explicit leaf Module | Capability-shaped host |
| --- | --- | --- |
| Wire/parser/decoder semantics | Owns them; Avro and CSV are unrelated | Must not own them |
| Retained evidence | Native Avro arena or CSV contract/index | Carries only typed leaf state |
| Source seam | Leaf-private, with local/S3/test adapters | Receives no source authority |
| Query provider | Private per leaf | Only dispatches a typed effect |
| UI state/effects/projections | Leaf frontend implementation | Concentrates repeated caller handoff |
| Future format cost | New leaf plus explicit composition arms | One static arm per capability plane |
| Deletion behavior | Deleting leaf removes format complexity | Deleting host redistributes repeated dispatch |

A native `dyn FileFormatAdapter` would be a shallow mixture of both columns.
The maximum-flexibility alternative is instead rich **inside the frontend host**
and format-specific everywhere evidence or authority appears.

## Rust Interfaces

The sketches fix responsibilities, ordering, and error modes, not exact Rust
lifetimes.

### Leaf-private source seams

Do not add one public `Storage` or `FileReader` trait. Each leaf owns the
smallest source Interface its implementation actually needs:

```rust
pub trait AvroInput: Send + Sync {
    fn len(&self) -> u64;
    fn read_exact(&self, range: Range<u64>) -> AvroReadFuture<'_>;
}

pub trait CsvInput: Send + Sync {
    fn len(&self) -> u64;
    fn open_ordered_stream(&self, start: u64) -> CsvStreamFuture<'_>;
    fn read_exact(&self, range: Range<u64>) -> CsvReadFuture<'_>;
}
```

Avro needs checked random access to skip payload extents while indexing OCF
framing. CSV needs a restartable ordered stream and exact prefix/range reads;
those are deliberately different Interfaces. Core supplies three adapters for
each seam: local opened-object witness, contained-S3 purpose operation, and a
deterministic in-memory test adapter. Two production adapters make each seam
real. Credentials, URL, bucket, key, Access Lease, Object Revision, cache mode,
and final-admission handle never cross it.

The ORC-charter core-private `FileOpen` purpose governs both remote adapters.
Avro uses exact ranges. CSV uses monotonically increasing exact chunks; it does
not stage the whole object or register a raw `AmazonS3`/`ObjectStore` with
DataFusion.

### Avro leaf

```rust
pub struct AvroOpenPolicy { /* explicit Avro axes, policy versions */ }
pub struct StagedAvroOpen<R> { /* not publishable */ }
pub struct FinalizedAvroOpen<R> {
    pub subject: RetainedAvroSubject,
    pub account: RetainedAccount,
    pub source: R,
}

pub async fn stage_avro_open<R: AvroInput>(
    source: R,
    policy: FrozenAvroOpenPolicy,
    capture: &CaptureRuntime,
) -> Result<StagedAvroOpen<R>, AvroOpenFailure>;

impl<R> StagedAvroOpen<R> {
    pub async fn final_validate(
        self,
        capture: &CaptureRuntime,
    ) -> Result<FinalizedAvroOpen<R>, AvroOpenFailure>;
}

impl RetainedAvroSubject {
    pub fn overview(&self) -> &AvroOverview;
    pub fn schema_page(&self, parent: AvroSchemaNodeRef, page: PageRequest)
        -> Result<AvroSchemaPage, AvroProjectionError>;
    pub fn metadata_page(&self, page: PageRequest)
        -> AvroMetadataPage;
    pub fn blocks_page(&self, page: PageRequest)
        -> AvroBlockPage;
    pub fn block(&self, block: AvroBlockRef)
        -> Result<AvroBlockEvidence, AvroProjectionError>;
    pub fn retained_value(&self, value: AvroRetainedValueRef, page: BytePageRequest)
        -> Result<RetainedValueWindow, AvroProjectionError>;
}

pub async fn preview_avro<R: AvroInput>(
    subject: &RetainedAvroSubject,
    scope: AvroPreviewScope,
    operation: AvroPreviewOperation<R>,
    page: PageRequest,
) -> Result<AvroPreviewCandidate, AvroLiveFailure>;

pub async fn introspect_avro_block<R: AvroInput>(
    subject: &RetainedAvroSubject,
    block: AvroBlockRef,
    operation: AvroDetailOperation<R>,
) -> Result<AvroBlockDetailCandidate, AvroLiveFailure>;

pub fn bind_avro_query<R: AvroInput>(
    subject: &RetainedAvroSubject,
    operation: AvroRunOperation<R>,
) -> Result<AvroQueryBinding, AvroQueryFailure>;
```

`RetainedAvroSubject` contains the exact checked Header wire evidence, stable
encoded metadata-entry order, writer Schema, codec, sync marker, every OCF
Block's ordinal/count/stored extent/sync evidence, lookup indexes, warnings,
and terminal optional slots. It owns no path, reader, lease, Session, provider,
or mutable availability. Structure projections are zero-I/O.

The hidden implementation owns the checked Header/map/block parser, safe Schema
normalization, codec preflight, immutable arenas, a fork adapter if needed, and
the private unpruned FileSource/FileOpener. Planning and `execute()` do no I/O;
first stream poll starts I/O. Every SQL filter is initially `Unsupported`, so
DataFusion's residual filter remains authoritative. Self-joins get fresh
readers sharing one Run ledger and first-failure channel.

Core caller usage remains explicit:

```rust
let attempt = workbench.begin_file_open(FileKind::Avro, request_id)?;
let source = attempt.bind_avro_source(authority).await?;
let staged = prisena_avro::stage_avro_open(
    source,
    attempt.frozen_policy().avro(),
    attempt.capture(),
).await?;
let finalized = staged.final_validate(attempt.capture()).await?;
attempt.final_admit_and_publish(
    InspectionSession::Avro(finalized.subject, finalized.source),
    finalized.account,
).await
```

### CSV leaf and the immutable read contract

CSV has two distinct values:

```rust
pub struct CsvReadIntent {
    pub contract_version: u32,
    pub dialect: CsvDialectIntent,
    pub schema: CsvSchemaIntent,
    pub row_width: CsvRowWidthPolicy,
    pub nulls: CsvNullIntent,
}

pub struct CsvReadContract {
    pub contract_version: u32,
    pub contract_fingerprint: String,
    pub encoding: CsvEncoding,              // first slice: UTF-8 only
    pub dialect: CsvDialect,                // effective, never "auto"
    pub row_width: CsvRowWidthPolicy,
    pub nulls: CsvNullPolicy,
    pub schema: ArrowSchemaEvidence,
    pub schema_origin: CsvSchemaOrigin,      // explicit or inferred
    pub inference: CsvInferenceEvidence,
    pub scan_partitioning: CsvPartitioning,
    pub policy_version: String,
}
```

`CsvReadIntent` is caller intent and is not evidence. `CsvReadContract` is the
native-validated, revision-bound interpretation admitted by Open. Its schema
origin is exhaustive:

```rust
pub enum CsvSchemaOrigin {
    Explicit { intent_fingerprint: String },
    Inferred {
        records_examined: u64,
        source_bytes_examined: u64,
        source_extents: Box<[CsvSourceExtent]>,
        header_evidence: CsvHeaderEvidence,
        per_field_observations: Box<[CsvFieldInferenceEvidence]>,
        coverage: CsvInferenceCoverage,
    },
}
```

An inferred type is a bounded derivation from those records, never “the file's
declared schema.” `hasHeader`, delimiter, null matching, and truncated-row
behavior are interpretation decisions, even when the retained first record
provides supporting evidence. UI copy must say **Read contract** and
**Inference evidence**, not Footer, metadata, or file-declared schema.

Changing a CSV dialect or schema creates a new Session. It never mutates the
meaning of an existing Tab or Run. Open Latest Revision replays the source
Session's `CsvReadIntent`; an explicit schema is reused, while an inferred
schema is inferred again from the new Revision and produces a new contract
fingerprint. A Run Target Binding carries that fingerprint.

Ordinary Explorer activation uses one named, versioned `CsvDefaultV1` intent:
UTF-8, comma delimiter, double-quote quoting, header present, no separate escape
or comment byte, strict equal row width, empty-string nulls, quoted newlines
enabled, and bounded inference. It is a product default, not a detected fact.
**Open CSV with Options** may supply a different typed intent before the native
picker or Workspace activation starts. `focusOrOpen` compares both the exact
source Revision and the resulting contract fingerprint; the same bytes under a
different contract are a different Inspection Session. Explicit Fresh always
creates a new Session. There is no remembered global “last CSV dialect” that
silently changes later Opens.

```rust
pub async fn stage_csv_open<R: CsvInput>(
    source: R,
    intent: CsvReadIntent,
    policy: FrozenCsvOpenPolicy,
    capture: &CaptureRuntime,
) -> Result<StagedCsvOpen<R>, CsvOpenFailure>;

impl RetainedCsvSubject {
    pub fn overview(&self) -> &CsvOverview;
    pub fn read_contract(&self) -> &CsvReadContract;
    pub fn schema_page(&self, page: PageRequest) -> CsvSchemaPage;
    pub fn record_index_page(&self, page: PageRequest)
        -> CsvRecordIndexPageOutcome;
    pub fn retained_value(&self, value: CsvRetainedValueRef, page: BytePageRequest)
        -> Result<RetainedValueWindow, CsvProjectionError>;
}

pub async fn preview_csv<R: CsvInput>(
    subject: &RetainedCsvSubject,
    scope: CsvPreviewScope,
    operation: CsvPreviewOperation<R>,
    page: PageRequest,
) -> Result<CsvPreviewCandidate, CsvLiveFailure>;

pub async fn introspect_csv_record<R: CsvInput>(
    subject: &RetainedCsvSubject,
    record: CsvRecordRef,
    operation: CsvDetailOperation<R>,
) -> Result<CsvRecordDetailCandidate, CsvLiveFailure>;

pub fn bind_csv_query<R: CsvInput>(
    subject: &RetainedCsvSubject,
    operation: CsvRunOperation<R>,
) -> Result<CsvQueryBinding, CsvQueryFailure>;
```

The format-native routes are File Overview, Read Contract, Schema, Schema
Field, Record Index, and Record. Record Introspect may expose exact record byte
extent, terminator evidence, quote/escape framing, field byte extents, one
retained stored prefix, and bounded decoded values. It does not call a Record a
Page, Block, Stripe, or Stream.

The complete Record Index is optional Open structure. It is either fully
`available`, `notRetained`, `malformed`, or `unsupportedByContract`; Open never
publishes a prefix index. A known full-file parse error disables Query for that
Session, while a contract validated only over its inference coverage may still
encounter a later typed Run error. The contract never claims whole-file
well-formedness unless the complete index scan proved it.

The hidden CSV implementation owns dialect validation, bounded UTF-8/parser
state, schema inference, contract fingerprinting, optional complete record
indexing, Arrow conversion, chunk-boundary handling, and a private
FileSource/FileOpener. First-version Query uses one ordered stream for every
contract. A later safe byte-range partitioning mode can be added only when the
contract proves quoted newlines are disabled and split-boundary tests pass.

## Paimon physical-child composition

Do not replace ADR-0062's artifact-family model with a four-format enum. For
the ordinary data/changelog physical leaf, the relevant closed union is:

```rust
pub enum PaimonDataPhysicalLeaf {
    Parquet(PaimonParquetFamilyOutcome),
    Orc(PaimonOrcFamilyOutcome),
    Avro(PaimonAvroFamilyOutcome),
    UnsupportedDeclaredFormat(UnsupportedDeclaredFormatEvidence),
}
```

The Avro outcome points to exactly one unique heavy `RetainedAvroSubject` per
active identity and retains ADR-0062's File Reference or Paimon Artifact
Reference namespace and Paimon role. Nested drill-in does not create a child
Session. The whole-table Query remains the pinned Paimon provider, and its
Query Scan Account remains ADR-0065's exact-plan contributor evidence. A leaf
Avro provider never substitutes for Paimon table semantics.

CSV is intentionally absent. A `.csv` occurrence at the current pin remains
`UnsupportedDeclaredFormat` with its exact declared/suffix evidence. Adding a
CSV branch later requires a new post-0066 decision and cannot be inferred from
standalone CSV support.

ADR-0066 remains the sole gate for Paimon Avro retained Structure, Block Detail,
and Physical Preview. Standalone Avro acceptance neither activates nor relaxes
that family gate.

## Frontend Interface: a rich but sealed capability host

The maximum-flexibility shape separates caller projections that the accepted
six-operation host may internally compose:

```ts
interface InspectionCapabilityHost {
  openTargetPicker<K extends PickerTargetKind>(
    request: PickerRequest<K>,
    commands: PickerCommandFacade<K>,
  ): Promise<PickerResult<K>>;

  createFileInspection<K extends FileTargetKind>(
    overview: OverviewFor<K>,
  ): FileInspectionFor<K>;

  transitionFileInspection<K extends FileTargetKind>(
    inspection: FileInspectionFor<K>,
    action: ActionFor<K>,
  ): TransitionFor<K>;

  performFileInspectionEffect<K extends FileTargetKind>(
    effect: EffectFor<K>,
    commands: FormatCommandFacade<K>,
  ): Promise<CompletionFor<K>>;

  projectEditor<K extends FileTargetKind>(binding: BindingFor<K>): EditorFor<K>;
  projectNavigation<K extends FileTargetKind>(binding: BindingFor<K>): NavigationFor<K>;
  projectOutline<K extends FileTargetKind>(binding: BindingFor<K>): OutlineProjection;
  projectTools<K extends FileTargetKind>(binding: BindingFor<K>): ToolProjectionFor<K>;
  projectPreview<K extends FileTargetKind>(binding: BindingFor<K>): PreviewFor<K>;
  projectPhysicalEntries<K extends FileTargetKind>(binding: BindingFor<K>): PhysicalEntriesFor<K>;
  projectEvidence<K extends FileTargetKind>(binding: BindingFor<K>): EvidenceFor<K>;
  migrateLatestRoute<K extends FileTargetKind>(request: LatestRouteRequest<K>): RouteFor<K>;
  projectPhysicalChild(request: PaimonPhysicalChildRequest): PaimonPhysicalChildProjection;
}
```

`OverviewFor`, `ActionFor`, and the other `*For<K>` names are compile-time type
functions over explicit discriminated unions. They are not serialized generic
actions and do not create a `GenericFormatAction`. Each branch remains the
actual `Parquet*`, `Orc*`, `Avro*`, `Csv*`, or `Paimon*` type.

The implementation has one exhaustive switch per plane and statically imports
exactly five built-in frontend implementations. It cannot register a sixth
implementation at runtime. There is no `Record<string, Adapter>`,
`registerFormat`, dynamic import, plugin manifest, format string lookup,
downcast, or fallback adapter. Unknown native discriminants are rejected in
`src/api/decode.ts` before they reach the host.

This rich Interface is intentionally different from both a one-to-three-entry
minimal design and a default-caller facade: it optimizes independent evolution
of Workbench callers. Its cost is more Interface surface and more exhaustive
contract tests. The recommended composition is to keep the ORC-charter's six
public operations and implement `projectFileInspection` by calling the private
Editor/navigation/Outline/Tools/Evidence planes above. Promote a plane to a
public operation only when a second real caller needs it.

The exact narrow command facades are compile-time picks:

```ts
type AvroFormatCommands = Pick<InspectorApi,
  | "getAvroSchema"
  | "getAvroMetadataEntries"
  | "getAvroDataBlocks"
  | "getAvroRetainedValue"
  | "previewAvroData"
  | "introspectAvroDataBlock"
>;

type CsvFormatCommands = Pick<InspectorApi,
  | "getCsvReadContract"
  | "getCsvSchema"
  | "getCsvRecordIndex"
  | "getCsvRetainedValue"
  | "previewCsvData"
  | "introspectCsvRecord"
>;
```

Neither receives the complete `inspectorApi`, another format's commands,
Workspace/Connection commands, or `invoke`.

## Native command and IPC delta

The ORC charter's no-consolidation target is 48 commands. The accepted Avro
paper delta is exactly seven:

```text
pick_avro
get_avro_schema
get_avro_metadata_entries
get_avro_data_blocks
get_avro_retained_value
preview_avro_data
introspect_avro_data_block
```

This maximum-flexibility CSV shape adds exactly seven:

```text
pick_csv
get_csv_read_contract
get_csv_schema
get_csv_record_index
get_csv_retained_value
preview_csv_data
introspect_csv_record
```

With no intervening command change, the post-Avro/CSV count is therefore 62.
The durable assertion is `recounted post-ORC baseline + 7 Avro + 7 CSV`; the
allowlist must be recounted immediately before implementation because the
accepted Paimon Deep Inspection decisions are not yet implemented.

Recognition, Workspace activation, Open Latest, Open Attempt polling/cancel,
close, Query, and Paimon lifecycle remain existing generic commands. There is
no `get_structure_node`, `execute_format_action`, arbitrary path/key/range/
dialect command, or WebView-selected read purpose.

Every wrapper derives the Window-owned Workbench and accepts only opaque
Session/Node/Retained-Value references. `pick_csv` accepts a bounded typed
`CsvReadIntent`; it does not accept a path. A forged or stale reference fails
before source I/O. Native payloads enter the frontend as `unknown` and are
strictly normalized.

The existing `activate_workspace_entry` request gains one closed optional
branch `Csv { readIntent }`; absence means the named `CsvDefaultV1`. No other
format receives a CSV option bag, and the request still identifies its source
only through Root/Entry references.

## Operation ordering and errors

Every Open follows the same ownership order while retaining native failures:

```text
1. validate request/intent without I/O
2. acquire Window Open Attempt and freeze typed policy
3. bind local Revision Witness or guarded Object Revision and source adapter
4. run format preflight and staged capture
5. finish all workers and audit the complete candidate
6. final-validate the exact source binding
7. seal Retained Account
8. process-admit Session + Account atomically
9. publish, or drop every provisional value
```

No parser result can publish before steps 6-8. Preview, Detail, and Run use a
fresh purpose operation over the Session's unchanged authority, drain real
readers/workers, revalidate after the read, and only then replace evidence or
publish a Run.

Format errors stay format-native. Representative exhaustive codes are:

```text
AvroOpenFailure =
  incorrectMagic | malformedHeaderMap | duplicateMetadataKey |
  missingWriterSchema | invalidWriterSchema | unsupportedCodec |
  malformedBlockFraming | syncMismatch | fixedDecoderCeiling |
  openBudgetExceeded

CsvOpenFailure =
  invalidReadIntent | unsupportedEncoding | invalidUtf8 |
  invalidHeader | duplicateHeaderName | schemaInferenceFailed |
  recordWidthMismatch | fieldLimitExceeded | recordLimitExceeded |
  fixedDecoderCeiling | openBudgetExceeded
```

Common authority/transport/cancellation/revision/admission failures remain the
existing typed core envelope. If several failures coexist, selection is
deterministic and does not trust evidence from an unstable source: invalid
request first; then cancellation/revocation/deadline or Revision/guard failure;
then transport/protocol failure; then format framing/interpretation failure;
then fixed ceiling or adjustable budget; and finally process admission. Within
one rank the lowest source byte/Block/record ordinal wins; ties use a fixed code
order. A final Revision failure always discards the candidate and outranks a
provisional parser result. Completion timing cannot choose the visible error.

## Budget shape

### Already fixed: Paimon Avro family

Do not recalibrate or replace these ADR-0066 values in this work:

| Axis | Fixed value |
| --- | ---: |
| Final retained representation, shared and per Avro family | 64 MiB |
| Accounted working high-water | 128 MiB |
| Metadata source reads | 64 MiB |
| Contained-remote wire bytes | 128 MiB |
| Family sub-deadline | 15,000 ms |
| OCF Blocks per Session and subject | 100,000 |
| Activation | complete 1k/10k/100k clean, worst-legal, malformed matrix |

Every measured sample and the fixed `d[23]` p95 must be strictly below the
deadline. Failure keeps Structure, Detail, and Physical Preview together at
`notImplemented / familyAdmissionGateNotPassed` with no production decoder.

### Standalone candidate profiles

The values below are implementation candidates, not acceptance evidence. Every
hard axis must pass exact/one-smaller production calibration and independent
account sealing before a lane is exposed.

| Axis | Avro candidate | CSV candidate |
| --- | ---: | ---: |
| Subject retained bytes | 64 MiB | 64 MiB |
| Accounted working high-water | 128 MiB | 128 MiB |
| Open metadata/inference source bytes | 64 MiB | 16 MiB |
| Contained-remote Open wire bytes | 128 MiB | 128 MiB |
| Required leaf sub-deadline inside 60 s Open | 45 s | 30 s |
| Header metadata entries / flat fields | 4,096 | 4,096 |
| Schema nodes / inference records | 8,192 | 10,000 |
| Complete Blocks / optional complete Record Index | 100,000 | 100,000 |
| Retained raw value window | 64 KiB | 64 KiB |
| Stored payload sample per Detail | 64 B | 4 KiB UTF-8 or byte sample |

Fixed decoder ceilings are not adjustable settings: at most 10 bytes for one
Avro long, checked nonnegative lengths, 128 levels of Avro Schema recursion,
64 MiB one stored Avro Block, 128 MiB one decoded Block, 4,096 CSV fields,
8 MiB one CSV record, 4 MiB one CSV field, 1 KiB null-pattern source, and 32 MiB
one Arrow decoder batch. A larger adjustable policy never authorizes a larger
allocation.

Preview keeps the existing UI defaults of 50 and maximum 100 rows, 64 projected
columns, 4 KiB display per cell, and approximately 2 MiB retained response.
Candidate Live operations use separate source/decoder/response ledgers. Run
reuses the shared process Run permit and bounded SQL/Results/Plan/Arrow
transaction; neither new leaf adds a generic Run owner. First-version Avro and
CSV report filter pushdown as `Unsupported` and rely on DataFusion residual
filtering.

CSV inference has both record and byte ceilings. A single huge first record
cannot bypass the byte/field/record limits. Exhausting optional Record Index
retention produces one complete `notRetained` outcome, never a prefix.

## Dependency strategy

1. Keep DataFusion on published `54.1.0` and the unified Arrow family on
   `58.4.0`; do not use a local path or moving Git dependency.
2. Add explicit `arrow-avro = "=58.4.0"` only after an upstream fix or immutable
   audited fork supplies caller-owned Header, Block, decompression, Schema, and
   batch ceilings. Enable only the required codecs plus `async`; do not enable
   its `object_store` feature, because core owns the contained transport.
3. Keep DataFusion's top-level `avro` feature disabled unless a later audit
   proves the built-in opener is unreachable. `prisena-avro` owns the private
   FileSource/FileOpener and uses the accepted Arrow decoder directly.
4. `apache-avro 0.21.0` remains dependency-owned by Paimon manifests and its
   pinned whole-table provider until an explicit Paimon dependency decision
   changes it. Prisena must not expose two fallback Avro row readers for one
   lane.
5. Reuse the already resolved `arrow-csv 58.4.0`. `prisena-csv` owns a private
   FileSource/FileOpener rather than passing core authority to DataFusion's
   general ObjectStore-based CSV opener.
6. Lock one Arrow family, one DataFusion family, one chosen leaf Avro decoder
   revision, and the existing same-revision Paimon pair in `Cargo.lock`.

## Acceptance and test matrix

### Shared Module and source contracts

- staged Open, cancellation/drain, final-revision race, exact accounting,
  process-admission winner, close/account release, and zero-I/O retained
  projection;
- local opened-object and contained-S3 adapters produce equal format DTOs;
  Version-ID/ETag guards, wrong/short/overlong/full-object responses, retries,
  endpoint stop, revocation, late body, cache authority, and safe summaries;
- Preview/Detail replacement preserves the previous committed result after
  failure or cancellation;
- Query projection, filter-truth traps, LIMIT, self-join fresh readers/shared
  ledger, first-failure side channel, complete drain, immutable Run Tab, and
  exact Plan instance; and
- strict IPC normalizers, wrong-Window/Session/reference namespace rejection,
  allowlist/capability metadata, no source facts over IPC, and artifact scans
  excluding alternate stores/readers.

### Avro

- `Obj\x01`, positive/negative/multiple Header map blocks, exact negative-block
  byte size, zero terminator, stable encoded order, duplicate reserved/ordinary
  keys, missing/invalid schema, absent/invalid codec, and sync-marker coherence;
- unterminated/overlong/i64-min varints, negative/overflow lengths, count/size
  plus/minus one, truncated Header/Block, huge declared allocation, decompression
  bomb, malformed logical values, and worker unwind without panic or leak;
- every accepted Avro OCF codec, nested/logical Schema mappings, projection and
  schema-evolution truth, empty and 100,000-Block files, exact Block relations,
  bounded Block Detail, Stored payload zero-I/O, and Preview scope truth;
- poison DataFusion's built-in whole-object opener and Paimon's private
  whole-file inspection path so neither can satisfy standalone or nested
  inspection; and
- retain ADR-0066's complete Paimon 1k/10k/100k local/remote family matrix and
  do not count standalone acceptance as its substitute.

### CSV

- comma/tab/semicolon delimiters; header present/absent; quote/escape/comment/
  terminator/null policies; CRLF/LF; BOM/no BOM; empty file/header/field;
  duplicate/empty names; strict and null-fill row widths;
- quoted delimiters, doubled quotes, escaped quotes, quoted newlines, UTF-8
  sequences, CRLF, and terminators split at every source chunk boundary;
- invalid UTF-8, unmatched quote, mixed widths, huge field/record, too many
  fields, null-pattern bound, inference record/byte exact boundaries, and a
  sample trap whose later string contradicts an inferred integer;
- explicit versus inferred schema, contract fingerprint stability, new Session
  on contract change, Open Latest intent replay/re-inference, route migration,
  and Run Target Binding attribution;
- complete/terminal Record Index behavior and proof that rendering contract/
  schema/index performs no source read; and
- single-stream Query truth first; any later range partitioning requires a
  separate boundary matrix and must remain disabled for quoted-newline
  contracts.

### Frontend, native, and shipping

- one contract suite per capability-host plane, exhaustive target switches,
  narrow command facades, and an assertion that no runtime registration path
  exists;
- format-native Route/Breadcrumb/Outline/Quick Navigation/Editor/Tools for
  Avro Block and CSV Record, with Preview and Physical entries independent;
- Paimon Avro ancestry/reference preserved and CSV absent from the accepted
  Paimon physical union;
- production build, full frontend tests, Rust locked tests, rustfmt, all-target
  Clippy with warnings denied, Browser presentation matrices, and separate
  fresh native WKWebView local/contained-S3 workflows; and
- Browser Mock remains presentation evidence only. Signed/provider/shipping
  gates remain distinct and no result implies production readiness.

## Extension and future-format budget

Measure each format against the immediately preceding accepted baseline, not
against one combined diff that can hide leakage from Avro inside CSV or vice
versa.

- Avro keeps its already accepted paper budget unchanged: zero Parquet/ORC
  implementation edits, 19 expected and 20 maximum existing production files,
  at most 700 changed lines in those files, 16 or fewer new production files,
  at least 70% of new non-test implementation under Avro-owned paths, and
  exactly seven commands.
- CSV is measured against the post-Avro baseline with the same isolation
  envelope: zero Parquet/ORC/Avro leaf or frontend-implementation edits, at most
  20 existing production files and 700 changed lines, 16 or fewer new CSV-owned
  production files, at least 70% of new non-test implementation under CSV-owned
  paths, and exactly seven commands.
- Both gates name every allowed composition arm and every removable syntax
  node. A temporary worktree removes only the named format paths and AST nodes,
  regenerates the lock from the pinned offline graph, formats the result, and
  compares it byte-for-byte with the immediately preceding baseline. Reversing
  the entire feature commit is not a deletion test.
- A later JSON/Arrow/Vortex file target repeats the CSV rule against its own
  preceding baseline. If it must edit a peer leaf or exceeds 20/700, stop and
  identify the exact repeated caller behavior. Deepen only that cluster, or
  record a deliberate budget amendment; do not introduce a registry or generic
  Structure command.

This sequential budget is how the richer internal capability planes pay for
future formats: the accepted external host stays stable, while a new static arm
is added only in the plane that truly varies.

## Deletion-test result

This is a paper deletion test, not implementation evidence.

| Deleted Module | What happens | Result |
| --- | --- | --- |
| `prisena-avro` plus Avro frontend implementation and explicit arms | OCF parser, arena, provider, Routes, DTOs, and Views disappear; peer formats remain | **Pass: leaf earns ownership** |
| `prisena-csv` plus CSV frontend implementation and explicit arms | Dialect validation, contract, inference/index, provider, Routes, DTOs, and Views disappear; peer formats remain | **Pass: leaf earns ownership** |
| leaf-private `AvroInput` or `CsvInput` seam | Local/S3/test source behavior reappears inside parser/provider call sites or is duplicated | **Pass: two production adapters justify each seam** |
| sealed capability host | State/effect and projection dispatch reappears across reducer I/O, Session Route, navigation, Outline, Tools, Preview, Physical entries, Evidence, picker, native menu, and Paimon child callers | **Pass: host earns locality** |
| hypothetical runtime `FileFormatAdapter` or universal Structure tree | Parser, evidence, Route, provider, and UI complexity remains in format branches; only small exhaustive matches return | **Fail: rejected shallow Module** |

The rich public 13-plane host does not yet pass the *small Interface* criterion
as strongly as the accepted six-operation host. Its useful deletion result is
the repeated implementation cluster, not every public method. Therefore the
recommended composable result is: keep the six public operations, use the
planes as private internal seams, and expose one only after a second caller
demonstrates independent variation.

## Trade-offs and recommendation

This option maximizes flexibility because Editor, Outline, Tools, Evidence,
Preview, physical-child, and Latest-route behavior can evolve independently,
and future formats touch one exhaustive plane at a time. It also makes the
extension topology obvious to tests and keeps every runtime value typed.

Its costs are a wider compile-time Interface, more generic type machinery,
more exhaustive host contract tests, and the temptation to treat a presentation
projection as format evidence. The explicit leaf-only design has the opposite
trade-off: the smallest shared Interface, but repeated mechanical branching can
spread through Workbench callers. A runtime registry appears cheaper still but
loses exhaustiveness and semantic locality and is rejected.

**Recommendation:** combine, do not choose one globally. Preserve explicit Rust
leaf Modules and closed unions. Preserve the accepted sealed six-operation
frontend host as the external Interface. Implement the capability planes behind
that Interface as private host structure, because they are the strongest part
of this maximum-flexibility alternative. Keep `CsvReadContract` as a first-class
format-native value and keep Paimon Avro under ADR-0062/0066 unchanged. Do not
add Paimon CSV, a native format host, or any runtime registration mechanism.

## Possible post-0066 decision allocation

After rebasing the accepted ADR block and rechecking the next free number, the
smallest durable decision set is expected to be:

1. next free ADR: pin/harden the Avro decoder and add standalone Avro OCF behind
   `prisena-avro`, while relating to—not amending away—ADR-0062/0066;
2. next free ADR: freeze immutable CSV Read Contracts, standalone CSV structure,
   local/contained-S3 sources, and Query semantics behind `prisena-csv`; and
3. next free ADR: record the sealed host's private capability-plane composition,
   exact +7/+7 command deltas, deletion test, and extension budget.

Implementation order is dependency hardening and fixtures, Avro/CSV leaf
capture, core source/admission composition, private providers, Paimon Avro
composition only where already accepted, frontend host/adapters, shell
allowlist, deterministic gates, Browser, native, provider, and shipping. Every
entry point remains withheld until its exact lane passes.
