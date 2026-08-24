# CSV file-format support and a common-caller-first seam

- **Status:** Research and interface option; non-normative
- **Researched:** 2026-08-23
- **Scope:** One standalone local or contained-S3 CSV file as one
  revision-bound File Format Target. This note does not implement CSV, add a
  dependency, create a command, change GitHub state, or claim release
  acceptance.
- **Pinned implementation baseline:** Arrow CSV `58.4.0`, DataFusion and
  `datafusion-datasource-csv` `54.1.0`, `object_store` `0.13.2`, and Rust
  `csv` `1.4.0`, as resolved by this checkout's
  [`Cargo.lock`](../../Cargo.lock).
- **Source policy:** Primary sources only: the CSV and MIME RFCs, exact-version
  library documentation/source, the immutable Paimon source pin, accepted
  repository decisions, and this checkout.

## Recommendation

Add a deep `prisena-csv` leaf module, but keep its first product contract much
narrower than DataFusion's configurable CSV reader:

1. A `.csv` entry is a **candidate by suffix**, not a validated format. CSV has
   no magic bytes and Open, not Workspace discovery, decides whether the
   selected interpretation contract can read it.
2. The default is one named and versioned `csv-standard-v1` contract: UTF-8,
   optional UTF-8 BOM, comma delimiter, double-quote quoting, doubled quotes as
   the only escape, required header, no comments, no outer compression, exact
   record width, and CRLF or LF record endings. The contract is retained as
   evidence; none of these facts is guessed.
3. The default Schema uses the exact header names and `Utf8` fields. CSV does
   not serialize types or null semantics, so Prisena should not silently turn a
   bounded heuristic into an authoritative typed Schema. A separately selected
   explicit Schema contract can opt into typed decoding later.
4. Open retains `Overview -> Schema -> Record stream`, plus bounded sampling
   coverage. It does **not** invent Row Groups, Blocks, Pages, or a complete
   record-boundary index.
5. Preview is a bounded Live Source Read over rows, with an opaque
   revision/profile-bound forward cursor. Query is a sequential streaming
   scan. CSV has no honest first-version Introspect subject, so Introspect and
   Physical entries are explicitly not applicable instead of being simulated.
6. Local and S3 use the same Session lifecycle, but their access
   implementations remain distinct adapters. Every S3 read stays behind
   `prisena-core::remote_access` and its exact Object Revision guards; the stock
   DataFusion object-store reader is not registered directly.
7. A single CSV file never promotes its containing directory into a dataset.
   CSV is also not a Paimon physical artifact family at the current immutable
   Paimon pin, so this work adds no Paimon CSV child.

This is deliberately a **format capability parity** result, not structural
isomorphism. CSV gets the same honest Workspace lifecycle, Preview, Query,
revision, evidence, and failure semantics where they have native counterparts.

## What CSV actually guarantees

RFC 4180 is informational and describes a common interoperable subset rather
than every file called CSV. In that subset, records are separated by CRLF; the
last record may omit the final line break; a header is optional; records are
expected to have a consistent field count; fields containing comma, CRLF, or a
double quote must be quoted; and a quote inside a quoted field is represented
by two quotes. Spaces are field content, not ignorable padding. The associated
`text/csv` registration defines optional `charset` and `header` parameters.
[RFC 4180](https://www.rfc-editor.org/rfc/rfc4180.html)

The media type does not make a local `.csv` file self-describing. A filesystem
path carries neither the `header` parameter nor a trustworthy `charset`
parameter. RFC 6657 also did not retroactively convert old registrations to a
UTF-8 default: it requires new text registrations to define charset handling
and says existing registrations without such a rule retain their earlier
default. Therefore Prisena must choose and display its own local-file
interpretation contract rather than claim that MIME selected it.
[RFC 6657, section 3](https://www.rfc-editor.org/rfc/rfc6657.html#section-3)

CSV consequently has no serialized equivalent of a Parquet footer, ORC
Postscript, or Avro writer Schema. It also has no format-defined Block, Page,
statistics index, record-offset table, codec field, or total-row-count field.
Those absences are format facts, not missing parser work.

## Exact fixed-stack capabilities and traps

### Arrow CSV 58.4.0

Arrow CSV is a row parser that converts records into Arrow batches. Its
`Format` accepts header, delimiter, escape, quote, terminator, comment,
null-regex, and truncated-row choices. Its schema inference reads at most a
caller-selected number of records and infers nullable Boolean, Int64, Float64,
Date32, Timestamp, or Utf8 fields from sampled strings. A headerless inference
generates `column_1`, `column_2`, and so on. This is useful implementation
machinery, but it is sampled interpretation, not evidence stored in CSV.
[Arrow CSV 58.4.0 `Format`](https://docs.rs/arrow-csv/58.4.0/arrow_csv/reader/struct.Format.html),
[exact source](https://docs.rs/crate/arrow-csv/58.4.0/source/src/reader/mod.rs)

The lower-level `Decoder` accepts arbitrary byte chunks and carries partial
record state between calls, which is the right primitive for a sequential
local reader or guarded S3 range stream. It requires an explicit Arrow Schema
and flushes complete batches only after a complete record boundary.
[Arrow CSV 58.4.0 `Decoder`](https://docs.rs/arrow-csv/58.4.0/arrow_csv/reader/struct.Decoder.html)

The Arrow implementation converts buffered field bytes through UTF-8 and
returns a CSV error for invalid UTF-8. Its record decoder also grows field-data
and offset buffers while a record is incomplete. Prisena therefore needs a
record-byte ceiling and field-count ceiling *before* untrusted input can drive
unbounded growth; merely setting a batch row count is not a record-size bound.
[Arrow CSV record decoder source](https://docs.rs/crate/arrow-csv/58.4.0/source/src/reader/records.rs)

### DataFusion 54.1.0

DataFusion's default CSV read options choose a header, comma delimiter, double
quote, no escape, no comment, no compression, and schema inference over 1,000
records. They default `newlines_in_values` to false. `CsvFormat::infer_stats`
returns unknown statistics for CSV. Prisena should reuse the parser and engine
integration, but it should not inherit those defaults invisibly.
[DataFusion 54.1.0 CSV read options](https://docs.rs/crate/datafusion/54.1.0/source/src/datasource/file_format/options.rs),
[`DEFAULT_SCHEMA_INFER_MAX_RECORD`](https://docs.rs/crate/datafusion-datasource/54.1.0/source/src/file_format.rs),
[`CsvFormat`](https://docs.rs/datafusion-datasource-csv/54.1.0/datafusion_datasource_csv/file_format/struct.CsvFormat.html)

`CsvSource` supports output projection, but it reports that byte-range
repartitioning is unsupported when quoted values may contain newlines. Its
`CsvOpener` asserts that compressed CSV is not range-partitioned. This matches
the format truth: RFC-compatible quoted records cannot be split by searching
for an arbitrary newline byte.
[DataFusion 54.1.0 `CsvSource`](https://docs.rs/datafusion-datasource-csv/54.1.0/datafusion_datasource_csv/source/struct.CsvSource.html),
[`CsvOpener` source](https://docs.rs/crate/datafusion-datasource-csv/54.1.0/source/src/source.rs)

DataFusion's schema-inference stream currently uses
`object_store::delimited::newline_delimited_stream`. That utility owns its own
quote/backslash framing assumptions. A Prisena implementation should not use
it as a second CSV grammar: the same format-specific framer and Arrow decoder
must drive Open sampling, Preview, and Query so backslash, doubled quote, and
record-boundary semantics cannot drift.
[`CsvFormat::read_to_delimited_chunks_from_stream`](https://docs.rs/crate/datafusion-datasource-csv/54.1.0/source/src/file_format.rs),
[`newline_delimited_stream`](https://docs.rs/crate/object_store/0.13.2/source/src/delimited.rs)

DataFusion can decode gzip, bzip2, xz, and zstd wrapper compression when its
compression feature is enabled. That library capability does not establish a
safe Prisena capability: compressed streams cannot use ordinary range
partitioning, and source-byte, wire-byte, decompressed-byte, decoder-working,
and expansion-ratio ceilings would all need an independent gate.
[DataFusion file-compression implementation](https://docs.rs/crate/datafusion-datasource/54.1.0/source/src/file_compression_type.rs)

### object_store 0.13.2 and the existing S3 authority

`object_store::GetOptions` can carry a bounded range, `if_match`, and a version;
`GetResult` reports the actual returned range and can stream the payload. Its
HTTP implementation rejects a non-partial response and an unexpected returned
range for a range request. These are useful transport primitives, not Prisena's
authorization model.
[`GetOptions`](https://docs.rs/object_store/0.13.2/object_store/struct.GetOptions.html),
[`GetRange`](https://docs.rs/object_store/0.13.2/object_store/enum.GetRange.html),
[`GetResult`](https://docs.rs/object_store/0.13.2/object_store/struct.GetResult.html)

Prisena's existing remote implementation is stronger: it binds either a
Version ID or ETag-conditioned Object Revision, attaches `versionId` or
`If-Match` to every GET, requires the exact returned range and length, charges
logical/source/wire/over-read axes, and keeps access inside one Access Lease.
CSV should consume that authority through a format-specific sequential-read
adapter rather than register a raw `AmazonS3` or generic object store.
[`remote_access.rs`](../../crates/prisena-core/src/remote_access.rs)

## The selected `csv-standard-v1` interpretation contract

The default contract is intentionally fixed. A later settings decision can add
named configured contracts without changing what `csv-standard-v1` means.

| Axis | `csv-standard-v1` | Reason |
| --- | --- | --- |
| Candidate | Case-insensitive final `.csv` suffix | CSV has no magic; suffix is only a discovery hint |
| Encoding | UTF-8; strip at most one UTF-8 BOM at byte zero and retain `bom = present/absent` | Matches the selected Arrow decoder while accommodating the common UTF-8 BOM safely |
| Other BOMs/encodings | UTF-16/UTF-32 BOM and invalid UTF-8 are typed failures | No silent transcoding or charset guessing |
| Delimiter | `,` | RFC 4180 common format |
| Quote | `"` | RFC 4180 common format |
| Escape | Doubled quote only; backslash is ordinary data | Keeps one grammar; Arrow's extra escape option is not enabled |
| Header | Present, one record, exact UTF-8 names | No header auto-detection |
| Header names | Non-empty and unique; otherwise `invalidHeader` | Avoid lossy renaming and ambiguous SQL bindings |
| Comments | None; a leading `#` is data | RFC 4180 defines no comment syntax |
| Record endings | CRLF or LF; one observed external style per file; final record may omit it | RFC-compatible CRLF plus the dominant Unix compatibility form, without mixed-style guessing |
| Quoted newlines | Supported | Required for RFC 4180 quoted fields |
| Bare CR / mixed external endings | Typed malformed-record failure | Keeps cursor boundaries deterministic |
| Record width | Exactly the header field count | Do not pad or truncate source rows silently |
| Empty field | Empty string, not implicit SQL NULL | CSV has no native null value; lossless default |
| Whitespace | Preserved | RFC 4180 treats spaces as field content |
| Outer compression | Uncompressed only | Defer decompression and expansion accounting to its own gate |
| Schema | Exact header names, all fields `Utf8` | CSV serializes text fields, not logical types |
| Ordering/statistics | Unknown | CSV stores neither claim |
| Predicate pruning | Unsupported | There is no format index; DataFusion residual filtering remains exact |
| Directory membership | Exactly the selected file | Loose-file directory datasets remain out of scope |

The BOM rule is a Prisena compatibility extension, not a claim from RFC 4180.
The retained contract must say so. The same BOM stripping must feed Open,
Preview, and Query; otherwise the first column name or value would differ by
operation.

Arrow CSV's default null matcher treats an empty field as null. The private
Prisena decoder configuration must override that behavior (or own the final
Utf8 conversion) for `csv-standard-v1`; otherwise the implementation would
contradict the retained `empty string` contract even though every caller used
the same visible options.
[`NullRegex` and Utf8 conversion source](https://docs.rs/crate/arrow-csv/58.4.0/source/src/reader/mod.rs)

### Schema policy: text by default, explicit types only by explicit intent

The default all-text Schema is a correctness choice. DataFusion's 1,000-record
inference is deterministic for a fixed byte stream and options, but a later
record can still contradict the sample and fail typed decoding. Empty fields
also force an application-specific choice between empty string and NULL. A
sampled type is valuable as a hint, but it is not a file fact.

The first implementation should support:

- `StandardText`: required header, exact header names, every field `Utf8`, empty
  stays empty. This is what the common caller requests without configuration.
- `Explicit`: a separately authorized and validated Schema plus explicit
  header-present/header-absent and null-sentinel choices. This creates a new
  Session and retains the complete contract as evidence.
- `HeaderlessText`: an explicit interpretation that derives only the field
  count from the first record and names fields `column_1..N`, all `Utf8`.

Automatic header detection and automatic typed inference should not be in the
first support claim. If a later product decision adds `Inferred`, it must be a
named contract whose exact record/byte sampling limits and type lattice are
retained, and the UI must distinguish inferred Schema from explicit or
format-native Schema.

### Deterministic sampling without pretending to validate the file

Open should parse the exact header and then inspect the first 1,000 complete
data records or stop earlier at EOF or a versioned source-byte ceiling. The
1,000-record value aligns with DataFusion's pinned default, but the byte,
record-size, and field-count ceilings require production calibration before
acceptance. Sampling validates UTF-8, record width, quoting, and the initial
newline style for the covered prefix only.

Retain only:

```text
CsvSampleCoverage {
  dataRecordsObserved
  sourceBytesObserved
  reachedEof
  stop: eof | recordLimit | sourceByteLimit
  newlineStyle: none | crlf | lf
}
```

Do not retain the sampled row values as Structure and do not report the whole
file valid. If the byte ceiling is reached at a complete record boundary, Open
may publish the exact bounded coverage. A header or single record that exceeds
its own ceiling is terminal. Invalid UTF-8, width, quoting, or newline evidence
later in the file remains a typed Preview/Query failure against an otherwise
unchanged source.

## Format-native structure and interactions

### Retained Structure

The immutable `CsvSubject` should contain only evidence Open can retain
completely under its policy:

```text
CSV File
├── Overview
│   ├── target revision summary
│   ├── csv-standard-v1 interpretation contract
│   ├── byte length and BOM evidence
│   ├── sample coverage
│   └── structure/live-read availability
├── Schema
│   └── ordered fields + origin: standardText | explicit | headerlessText
└── Record stream
    ├── indexed: false
    ├── total records: unknown | exact only when sampling reached EOF
    └── external newline style observed in the bounded sample
```

`Record stream` is a native description of the file's sequential organization,
not a container for one node per record. A complete record list or byte-offset
index would require a full scan and would make Open cost proportional to the
data body. It is therefore absent, not lazily incomplete.

### Preview

Preview is a Live Source Read. It supports:

- `File` scope: a bounded table of complete records;
- `Field(ordinal)` scope: the same bounded records projected to one logical
  field, with explicit evidence that tokenization still scanned each complete
  row; and
- an opaque forward cursor minted only after a complete record boundary.

The cursor is process-local and bound to Window, Session, Target Revision,
interpretation-contract version, Preview attempt, next source offset, and next
logical record ordinal. The WebView can return the opaque cursor but never a
byte offset. A new initial Preview starts at byte zero; a valid cursor resumes
at the exact native-minted record boundary with header handling disabled. A
cursor is not Structure evidence and does not form a complete index.

Preview returns only bounded decoded cell values and descriptive record
provenance. It does not claim total rows unless EOF was reached, and it does
not reuse Open's temporary sampled values. This preserves the existing rule
that Preview is current live evidence, not a fallback to retained or Query
data.

### Introspect and Physical entries

The first CSV contract has no stable retained physical child equivalent to a
Parquet Page or ORC Stream. A record observed while Preview is running is not
an Open-retained Route subject, and a line number is not a byte address when
quoted line breaks are legal.

Therefore:

- CSV exposes no Introspect command variant;
- Physical entries and Stored payload are `notApplicable` for a CSV File Tab;
- the UI does not fabricate a Block/Page or promote a transient Preview row to
  a Node Reference; and
- returned record ordinals or spans may be descriptive Preview provenance but
  are never accepted back as source coordinates.

A later measured requirement for raw-record inspection could add an opaque
Preview-owned Record Reference and a bounded record-detail surface. That is a
new interaction decision, not required for initial parity.

### Streaming Query

Each CSV Session registers exactly its selected file as read-only table
`data`, with the frozen Schema and interpretation contract. The private CSV
query source:

- starts at byte zero and streams through a fresh purpose-bound Run operation;
- sets quoted-newline handling and disables file-range repartitioning;
- may project Arrow output columns but never reports byte-column pruning;
- reports filter pushdown and source statistics as unsupported/unknown;
- lets DataFusion apply exact residual filters after decoding; and
- drains under the process-wide query gate and the Run's source, wire,
  deadline, cancellation, decoder-working, result, and retained-evidence
  limits.

Do not call `SessionContext::register_csv(path, ...)` or point a ListingTable at
the containing directory. Both would let DataFusion choose membership and
access behavior outside the Session's exact source authority. Instead,
`prisena-csv` supplies a private `FileSource`/`FileOpener` or equivalent
single-file provider over the caller-owned local/S3 adapter, while
`prisena-query` remains format-blind.

## Local and S3 revision guarantees

### Local

Only the native picker or an opaque Workspace Entry may introduce the file.
Core retains the canonical path and current local Revision Witness beside the
pure `CsvSubject`. Open, Preview, and Query revalidate the exact source before
publication according to the existing local Session rules. Open Latest creates
a new Session, reuses the selected interpretation contract, and observes a new
Target Revision; it never mutates the old subject.

This does not strengthen the repository's documented current path-based
TOCTOU guarantee. CSV must not be described as descriptor-bound until the
shared local source implementation actually becomes descriptor-relative and
no-follow.

### Contained S3

Discovery binds one exact Object Revision under the Mount's still-live
Connection Revision and Access Lease. Open, each Preview, and each Run obtain a
fresh purpose budget/ledger over that exact Session binding; they do not
acquire or silently adopt a newer Connection Revision merely because an
operation is fresh.

The CSV S3 adapter reads increasing exact ranges through
`RemoteReadOperation::read_range`, feeds them to the CSV framer/decoder, and
stops at EOF or the operation limit. Every request therefore carries the
Object Revision's Version ID or `If-Match`, participates in the shared range
cache and monotonic accounting, and fails closed on ignored ranges, redirects,
identity drift, late completion, revocation, or full-object fallback.

CSV needs sequential access, but that is not permission for an unbounded GET.
The adapter can present a stream while implementing it as bounded exact ranges
under one operation. No URL, bucket, key, range, ETag, Version ID, credential,
or continuation token crosses IPC.

## Explicit non-goals and Paimon boundary

### No directory dataset

The selected target is one file. Sibling CSV files, Hive-style partition
directories, schema merging, file globs, and partition columns are separate
directory-dataset decisions. DataFusion can read a listing of CSV files, but
that library feature does not authorize Prisena to redefine a Workspace Root
as a dataset.

### No Paimon CSV physical child

The immutable Paimon reader factory at
`403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` recognizes Parquet, Blob, ORC,
Avro, Row, Mosaic, and optionally Vortex readers; `.csv` falls into its typed
unsupported-format result. CSV is not a physical data-file family at this pin.
[Pinned Paimon format factory](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/mod.rs#L161-L230)

The current Prisena Paimon occurrence classifier is likewise the closed union
`Parquet | Orc | Avro | Unknown`; only Parquet currently receives a retained
child arena in this checkout.
[`prisena-paimon` data-file classification](../../crates/prisena-paimon/src/lib.rs)

The accepted Paimon follow-up keeps physical-family capability explicit and
does not provide a generic format escape hatch. CSV must remain outside that
composition unless a later primary Paimon specification/source revision and a
separate product decision add a real CSV family.
[#176](https://github.com/prisena/prisena/issues/176)

## Safety and resource contract

CSV's simplicity does not make untrusted text cheap. A legal quoted field can
span many transport chunks; a malicious file can withhold the closing quote,
declare millions of fields, or place one enormous record before the first
boundary. Before production support, the frozen CSV sub-policy needs
independent, calibrated axes for:

- header bytes and header fields;
- bytes in one record and one field;
- sample records and sample source bytes;
- retained Schema fields, names, and owned string bytes;
- decoder buffer high-water and in-flight source buffers;
- Preview rows, cell bytes, cursor count, and IPC payload bytes;
- Run source/wire bytes, record count, decoder high-water, deadline, and
  result/Plan evidence; and
- S3 logical requests, attempts, over-read, cache residency, and concurrency.

The implementation must frame and reserve before growing Arrow decoder
buffers. Equality tests and one-smallest-over-limit tests should prove every
axis. Cancellation/revocation must stop admission, drain the decoder worker and
buffers, and publish no partial Structure or Run.

Recommended fixed-fixture families:

1. RFC CRLF, LF compatibility, no final terminator, quoted comma, doubled
   quote, quoted CRLF/LF, spaces, empty fields, and a leading `#` data row.
2. UTF-8 BOM, multibyte UTF-8 split across range chunks, invalid UTF-8, and
   UTF-16/UTF-32 BOM rejection.
3. Empty file, header-only file, empty/duplicate header names, width mismatch,
   unterminated quote, mixed/bare-CR endings, huge field, huge record, and many
   columns.
4. Deterministic sample boundaries at EOF, record limit, byte limit, exact
   equality, and one-over; later malformed data proves that sampled Open does
   not claim whole-file validation.
5. Preview first/next cursor, stale Session/Revision/profile/attempt cursor,
   source drift, cancel/retry, and File/Field projection equivalence.
6. Query projection, residual filter exactness, late conversion failure under
   an Explicit Schema, exact immutable Run Tabs, and no predicate-pruning
   claim.
7. Local/S3 outcome parity, Version-ID and ETag tiers, ignored range, full-body
   fallback, redirect, retry, range-cache over-read, late completion, lease
   revocation, and endpoint-stop retained-Structure behavior.
8. Shipping exclusion and string scans proving that test credentials,
   endpoints, fixture servers, and raw object identities do not enter the app.

## Radical interface option: optimize the common caller

This option is intentionally different from a flexible format registry. The
most common caller is `prisena-core`: it already owns an exact native-minted
source grant, one Open Attempt, and the fixed product-default interpretation.
It should not learn 15 CSV knobs merely to open an ordinary file.

### External seam: one explicit closed dispatch

Illustrative Rust shape:

```rust
pub enum FileOpen<'a> {
    Parquet(ParquetOpen<'a>),
    Orc(OrcOpen<'a>),
    Avro(AvroOpen<'a>),
    Csv(CsvDefaultOpen<'a>),
}

impl<'a> FileOpen<'a> {
    pub fn csv_default(
        source: CsvSourceGrant<'a>,
        capture: &'a mut CaptureRuntime,
    ) -> Self;
}

pub enum OpenedFile {
    Parquet(ParquetSubject),
    Orc(OrcSubject),
    Avro(AvroSubject),
    Csv(CsvSubject),
}

pub async fn open_file(open: FileOpen<'_>)
    -> Result<OpenedFile, FileOpenFailure>;
```

The names are illustrative; the important Interface is the behavior:

- `FileOpen` is a closed tagged union owned at the core composition seam, not a
  runtime registry or public `FormatReader` trait.
- `csv_default` freezes `csv-standard-v1`; the ordinary caller supplies no
  delimiter, quote, escape, comment, header, Schema, encoding, compression, or
  sampling flags.
- `CsvSourceGrant` is core-minted and non-serializable. It can be backed by the
  local or contained-S3 adapter, but exposes neither locator nor credentials.
- `open_file` returns a pure format-native subject. Core retains the source
  binding, Access Lease, live-read availability, operation ledgers, and final
  Session admission beside it.
- Configured CSV is a deliberately separate constructor such as
  `FileOpen::csv_contract(validated_contract, ...)`; it cannot change the
  meaning of `csv_default`.
- Routes, Preview requests, and outcomes remain explicit closed native unions.
  CSV contributes no Introspect variant, so a caller cannot construct one.

Usage for the common case is one line at dispatch:

```rust
let subject = open_file(FileOpen::csv_default(source_grant, capture)).await?;
```

Core then uses the same Session façade it already uses for other formats:

```rust
let preview = workbench
    .preview_file(session, FilePreview::Csv(CsvPreview::first(100)))
    .await?;

let run = workbench.run_query(session, "select * from data limit 100").await?;
```

`preview_file` and `run_query` mint purpose-bound operations internally. The
shell never chooses a path, source adapter, cursor payload, or CSV reader
configuration.

### Leaf seam hidden behind the common call

`prisena-csv` itself should expose at most three format-specific operations to
core:

```rust
pub async fn capture(
    input: CsvCapture<'_>,
) -> Result<CsvSubject, CsvOpenError>;

pub async fn preview(
    subject: &CsvSubject,
    read: CsvLiveRead<'_>,
    request: CsvPreviewRequest,
) -> Result<CsvPreview, CsvLiveError>;

pub fn query_source(
    subject: &CsvSubject,
    read: CsvRunRead,
) -> Result<Arc<dyn TableProvider>, CsvLiveError>;
```

`CsvCapture`, `CsvLiveRead`, and `CsvRunRead` are format-specific,
caller-supplied capabilities. The local and S3 adapters make this a real seam.
They are not a universal storage interface and are not serialized. The module
implementation hides framing, BOM handling, UTF-8 validation, sampling,
Schema construction, cursor minting, Arrow decoder configuration, private
DataFusion source construction, error sanitization, resource accounting, and
the no-pruning contract.

### Interface invariants

1. One call consumes one exact source grant, one interpretation contract, and
   one Open Attempt; it cannot discover another file.
2. `CsvSubject` is immutable and owns no source, path, object identity, lease,
   cursor registry, or query provider.
3. The interpretation contract and Schema used by Preview/Query are byte-for-
   byte the ones retained by Open.
4. A successful Open publishes complete retained CSV Structure or nothing.
   Sampling coverage may be bounded, but it is never presented as a partial
   Structure arena or whole-file validity.
5. Every Live operation is independently budgeted, cancelable/revocable,
   revision-validated, drained, and finally admitted by core.
6. CSV cannot manufacture Parquet/ORC/Avro Routes or Paimon ancestry, and those
   modules cannot call `prisena-csv`.
7. No default or configured call can broaden one file into a directory
   dataset.

### Error surface

The leaf returns typed internal errors; core maps them to bounded, secret-free
Open/Live failure evidence. The stable reasons need at least:

```text
unsupportedProfileVersion
unsupportedEncoding
unsupportedCompression
invalidHeader
invalidUtf8
malformedRecord
recordWidthMismatch
recordTooLarge
fieldCountLimit
openBudgetExceeded
previewCursorStale
explicitSchemaMismatch
sourceChanged
operationExpired
canceled
revoked
remoteProtocolViolation
```

Parser text, source paths, object keys, URLs, ETags, Version IDs, raw records,
and credentials never become the stable error. An unchanged-source parser
failure affects only that Open/Preview/Run; a failed Live operation does not
erase the retained subject.

### Dependency categories and adapters

| Dependency | Category | Strategy |
| --- | --- | --- |
| CSV framing, BOM/UTF-8 validation, sample coverage, Schema/evidence projection | In-process | Keep inside `prisena-csv`; test through its Interface |
| Arrow CSV and DataFusion | In-process libraries | Pin at workspace policy; wrap configuration so callers cannot drift the contract |
| Local file read | Local-substitutable | Production local adapter plus bounded in-memory/test-file adapter; no external port at the shell Interface |
| Contained S3 read | True external behind an owned native authority | `remote_access` retains signing/revision/budget logic; a format-specific S3 adapter satisfies the CSV read seam; tests use an in-memory scripted adapter |
| Tauri/WebView | Consumer, not a parser dependency | Tauri calls the core façade; `prisena-csv` depends on neither |
| Paimon | Excluded | No CSV family at the pin, so no adapter or hypothetical seam |

The two real source adapters justify the internal read seam. They do **not**
justify a runtime format registry, public object-store port, or generic
`read_bytes(path, range)` command.

### Deletion test

If `prisena-csv` were deleted, quote-aware framing, UTF-8/BOM rules, sampled
coverage, exact-width validation, forward-cursor semantics, Arrow decoder
configuration, no-pruning claims, and error/resource rules would reappear in
core Open, Preview, Query, the local adapter, the S3 adapter, tests, and UI
normalization. The module therefore earns locality and leverage.

If the common `FileOpen` façade were deleted, picker activation, Workspace
activation, Open Latest, local/S3 dispatch, Open Attempt publication, and
command error mapping would each need format switches. The façade is deep only
if it owns that orchestration; a pass-through façade that immediately exports
all CSV knobs would fail the deletion test.

### Trade-offs

This option gives the ordinary caller the smallest useful Interface and makes
the fixed product behavior hard to bypass. Its cost is deliberate friction for
non-standard CSV: an explicit contract is a distinct path, and adding a new
contract version requires a product decision. The closed union also requires a
small core edit for every new format. That compile-time edit is desirable in
Prisena because format capability, route shape, commands, budgets, and release
gates must remain exhaustive; a plugin registry would hide those obligations.

## Rejected routes

- **Register the selected path with DataFusion's stock `register_csv`.** This
  leaks source membership/access and does not compose Prisena's guarded S3
  operation or exact Session admission.
- **Auto-detect delimiter, quote, header, encoding, or types.** Heuristics can
  be useful suggestions, but they are not file evidence and make Open Latest
  or Preview/Query interpretation drift.
- **Use DataFusion's sampled inferred Schema as the default authority.** A
  later row can contradict it; empty-string/null behavior is also invented.
- **Build a complete record-offset index at Open.** This turns a lightweight
  Open into a full data scan and creates retained state proportional to row
  count.
- **Call each physical newline a record boundary.** Quoted fields may contain
  line breaks.
- **Rename records as Blocks or Pages.** CSV has neither.
- **Ship wrapper compression in the first lane because DataFusion can decode
  it.** Library availability is not a decompression/resource acceptance gate.
- **Treat sibling CSV files as one dataset.** Source membership and schema
  reconciliation are undecided.
- **Add CSV to the Paimon physical-family union.** The current pin supplies no
  such family, and a generic escape hatch would weaken the accepted closed
  composition.

## Implementation-ready follow-ups

This research is sufficient to split later work without reopening the format
truth:

1. Record the standalone CSV product scope, fixed profile, explicit-schema
   boundary, no-Introspect decision, and Paimon exclusion in one ADR using the
   next unreserved number after ADR-0066.
2. Build a disposable framer/Arrow decoder prototype covering chunk splits,
   doubled quotes, quoted newlines, BOM, empty fields, width errors, and
   pre-allocation ceilings.
3. Generate deterministic clean/worst/malformed fixtures and calibrate the
   versioned Open/Preview/Run sub-policies at exact and one-over boundaries.
4. Add `prisena-csv` and the explicit core union locally first; prove immutable
   Structure, forward Preview, streaming Query, cancellation/drain, and Open
   Latest before adding S3.
5. Add the contained-S3 adapter through existing `remote_access`; run the same
   outcome matrix plus revision/range/retry/cache/lease adversarial cases.
6. Add the sealed frontend CSV host and Browser Mock only after the native
   response contract is fixed. Browser evidence remains presentation evidence,
   never native file/S3 proof.
7. Activate local and S3 capability claims independently only after their full
   deterministic, native WKWebView, and shipping-exclusion gates pass.
