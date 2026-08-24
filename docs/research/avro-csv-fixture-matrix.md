# Deterministic Avro and CSV fixture matrix

- **Status:** research/test charter; no implementation or capability claim
- **Prepared:** 2026-08-23 for GitHub issue #180
- **Scope:** standalone Avro OCF, standalone `csv-standard-v1`, local and
  contained-S3 parity, Live reads, Query, and shared lifecycle
- **Reuse:** reference the accepted #176 Paimon Avro corpus; do not duplicate it
- **Source policy:** primary sources already cited by the three preceding notes;
  no new broad web research

## Resolution

Use three reproducible layers: byte artifacts prove format and row truth;
source scripts present the same artifact through local/S3 behavior; accounting
probes prove resource and lifecycle boundaries without encoding allocator facts
into a portable file. Every fixture has a lane oracle and expected range/account
transcript.

Avro retains its native Header, writer Schema, and ordered Data Blocks. The
specification fixes `Obj\x01`, a metadata map with required `avro.schema` and
optional `avro.codec`, a 16-byte sync marker, and Block count/size/payload/sync
framing
([OCF specification](https://avro.apache.org/docs/1.12.0/specification/#object-container-files)).
CSV instead freezes an application interpretation. RFC 4180 permits a header
and quoted commas, quotes, and line breaks, so a newline is not always a record
boundary
([RFC 4180 section 2](https://www.rfc-editor.org/rfc/rfc4180.html#section-2)).

This note deliberately resolves the conflict between the CSV-specific research
and the broader interface paper in favor of the narrower first slice. CSV v1
has no Record Index, Record Introspect, Stored payload, or Physical entries. It
does not test tab/semicolon delimiters, headerless input, comments, null-fill,
backslash escapes, or inferred/explicit typed Schema. Those require later named
contracts and do not block `csv-standard-v1`.

## 1. Corpus identity and layout

Generate into one disposable run root:

```text
<run>/
├── provenance.json
├── artifacts/{avro,csv}/
├── expected/{structure,rows,failures,transcripts}/
└── source-scripts/{local,s3}.json
```

Small canonical artifacts may be tracked; scale and fault artifacts remain
disposable. Artifact bytes contain no credentials, endpoints, bucket/key,
Version ID, ETag, host path, timestamp, or test-server marker.

Stable fixture IDs use `<format>.<family>.<case>.<boundary>`, for example
`avro.codec.snappy.clean`, `avro.block.sync-mismatch.block-000002`, and
`csv.utf8.four-byte.split-3`. An ID denotes semantics, not a hash. Regeneration
under identical provenance must reproduce every artifact and oracle digest.

Local and S3 lanes refer to the same artifact SHA-256. Do not copy artifacts
into source-specific trees. A source script selects an artifact and describes
adapter replies, retries, guards, cache behavior, cancellation, and expected
account charges.

## 2. Provenance manifest

`provenance.json` is canonical sorted-key UTF-8 JSON. Required top-level fields:

```text
schema_version, corpus_id, generated_at_utc
generator, source_pins, generation_environment
artifacts, source_scripts, expectation_sets, paimon_reuse
```

### Recorded-at-generation pins

| Field | Required value |
| --- | --- |
| `schema_version` | fixture-manifest version, initially `1` |
| `corpus_id` | stable logical corpus name, never a random run UUID |
| `generated_at_utc` | RFC 3339 UTC generation time |
| `generator.repository_revision` | full clean Prisena commit SHA |
| `generator.entrypoint` | repository-relative path |
| `generator.command` | argument vector; no shell expansion/host path |
| `generator.definition_sha256` | normalized fixture-definition digest |
| `generator.seed` | explicit seed even when randomness is unused |
| `generator.output_schema` | generator output version |
| `source_pins.avro_spec` | `1.12.0`, exact OCF/resolution URLs |
| `source_pins.rfc4180` | RFC and exact section URL |
| `source_pins.arrow_avro` | exact `58.4.0` source revision/digest |
| `source_pins.arrow_csv` | exact `58.4.0` source revision/digest |
| `source_pins.datafusion` | exact `54.1.0` source revision |
| `source_pins.apache_avro` | exact source revision if used to cross-write |
| `source_pins.paimon_rust` | `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8` |
| `source_pins.paimon_fixture_manifest` | accepted #176 manifest digest |
| `source_pins.cargo_lock_sha256` | workspace lockfile digest |
| `source_pins.rust_toolchain` | full `rustc -Vv` release/commit/host |
| `source_pins.generator_image` | immutable OCI digest or explicit `none` |

Do not invent a generator SHA that the current research did not establish. If
an Avro 1.12.0 writer or other upstream generator is used, generation must first
resolve and record its immutable commit/digest, release artifact checksum,
repository-relative upstream path, project URL, and license. A missing pin is a
regeneration blocker, never something reconstructed from a modification time.

Record only environment facts that can change bytes/oracles: OS/architecture;
forced locale/timezone; invoked Java/Python/Rust versions; compression-library
versions; codec levels/checksum settings; deterministic byte order; and safe
values or redacted markers for consumed environment-variable names. Force sync
markers, locale, newline bytes, ordering, and compression settings.

Arrow Avro is useful decoding machinery but its published Header and Block
paths can grow/reserve from declarations before a Prisena-owned admission
boundary; fixture acceptance therefore targets the hardened leaf Interface,
not the upstream decoder alone
([Header decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/header.rs#L188-L344),
[Block decoder](https://github.com/apache/arrow-rs/blob/58.4.0/arrow-avro/src/reader/block.rs#L65-L138)).

### Per-fixture record and lane oracle

Each `artifacts[]` record contains:

```text
fixture_id, format, family, case, relative_path
origin_kind, origin_url, origin_revision, origin_path, origin_license
byte_length, sha256, definition_sha256, generation_mode, logical_seed
writer_name, writer_version, writer_revision, format_parameters
mutation_base_id, mutation_recipe, mutation_extent
boundary_claims, expected_structure, expected_rows_sha256
lane_oracles, source_script_ids
```

Self-generated fixtures use `origin_kind = generated`; unavailable upstream
fields are explicit `notApplicable`, not omitted. A mutation names one base
artifact, exact operation/offset/bytes, and expected first failing position.

Every lane oracle fixes:

```text
lane: open | preview | detail | query
source: local | s3-version | s3-etag | paimon-local | paimon-s3
expected: success | typed-failure | notApplicable
failure_code, failure_byte, failure_block, failure_record
structure_sha256, rows_sha256, zero_io_projection
range_transcript_id, account_transcript_id
```

CSV `detail` and both Paimon CSV lanes are always `notApplicable`. Expected
rows use canonical typed values and stable map/float/binary/decimal/timestamp
encoding, not implementation-dependent JSON spelling. Stable typed failure and
earliest byte/Block/record are golden; free-form decoder text is not.

### Provenance gate

1. Generate twice in clean temporary roots and compare all artifact/oracle SHAs.
2. Reject missing/extra/duplicate-ID entries, escaping paths, symlinks, devices,
   and non-regular files.
3. Scan artifacts for host paths, secrets, endpoints, object identities, and
   nondeterministic time.
4. Cross-read clean files with an independently pinned reader where available;
   Prisena's typed evidence remains authoritative.
5. Fail setup if any upstream or #176 reference digest changed; do not silently
   regenerate a similar replacement.

## 3. Avro OCF matrix

The metadata map itself uses positive blocks, negative blocks followed by their
encoded byte size, and a zero terminator
([map encoding](https://avro.apache.org/docs/1.12.0/specification/#maps)).
Oracles preserve signed block form, encoded entry order, exact extents, and the
terminator rather than reconstructing a decoded map.

### Clean Header, Schema, and Blocks

| Family | Required cases/oracle |
| --- | --- |
| magic | exact `Obj\x01`; one trusted Header |
| map-positive | one positive block; ordered entries/extents/terminator |
| map-negative | declared size equals observed encoded bytes |
| map-multiple | positive + negative + positive; one stable order |
| user metadata | empty and bounded binary values, lossless extents |
| empty OCF | valid Schema, no Blocks, exact EOF |
| Blocks | one/many, empty/nonempty where legal, cumulative rows, exact EOF |

Schema fixtures cover every primitive, fixed, enum, array, map, record, union,
named reference, namespace, alias, default, and supported logical type, plus
flat-wide, deep, recursive named, mutually referenced, and union-heavy shapes.

### Closed six-codec set

First support targets exactly `null`, raw `deflate`, `snappy`, `bzip2`, `xz`,
and `zstandard`. The specification requires the first two and defines the other
four optional codecs
([codec specification](https://avro.apache.org/docs/1.12.0/specification/#required-codecs)).

For every codec generate: zero/small/multi-Block; seeded incompressible;
high-ratio; corrupt stream; valid/corrupt checksum where defined; truncated
framing; exact stored/decoded ceiling; and one decompression bomb. Assert exact
row digest, per-Block order/accounting, stable typed failure, and no panic/leak.
Absent codec means `null`; unknown/misspelled/disabled/duplicate codec never
falls back to `null`.

### Schema resolution

Avro resolution matches records by name, ignores writer-only fields, supplies
reader defaults, permits only specified promotions, and rejects missing required
or incompatible values
([schema resolution](https://avro.apache.org/docs/1.12.0/specification/#schema-resolution)).

Pair writer/table Schemas for identical/reordered fields; writer-only ignored;
table-only defaulted or rejected; every permitted promotion; record name/alias
match/mismatch; enum present/default/missing; fixed name/size match/mismatch;
writer/table union combinations; nested defaults; recursive named references;
incompatible logical types; and projected-out fields consumed without shifting
later values. The required bridge emits complete ordered writer-Schema Physical
File Rows and stable physical ordinals. Paimon compiles and owns the mapping,
defaults, promotions, system fields, merge, deletion-vector, and evolution
semantics above that output; it never passes a table reader Schema into the
leaf. Each oracle therefore checks writer-row truth separately from final table
row truth, and mapping failure is `schemaResolutionFailed` before publication.
Resolution never rewrites retained writer evidence. Standalone Avro has no
reader-Schema fixture or option.

### Worst-legal and malformed

- incorrect/truncated magic; unterminated map; missing zero terminator;
- negative map block with exact, short, and long declared byte size;
- duplicate reserved/ordinary keys; missing/empty/invalid/deep/wide Schema;
- unsupported codec; unterminated/overlong/overflow long; `i64::MIN` length;
- negative count/size; checked extent overflow/outside Revision;
- truncated Block framing/payload/marker; sync mismatch; trailing garbage;
- legal maximum stored/decoded Block and single-axis `+1` counterpart;
- malformed logical value, corrupt projected-out value, worker unwind; and
- a valid first Block followed by every later malformed family.

Worst-legal fixtures maximize one dimension with all others small. Each `+1`
mutation changes only that dimension. Combined faults separately prove fixed
earliest-error ordering.

### No-pruning Query and exact ranges

DataFusion's Avro source declares file repartitioning unsupported
([`supports_repartitioning`](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-avro/src/source.rs#L163-L170)).
Prisena v1 reports every filter `Unsupported` and leaves the residual exact.

Use at least three Blocks with matches only in the last; poisoned early Blocks
that an illicit pushdown would skip; projection/aggregate/order/LIMIT/self-join;
provider-LIMIT hint trap; unexpected-filter rejection before I/O; zero I/O in
planning/`execute()`; first-poll I/O; and fresh self-join readers sharing one
Run ledger. Assert observed Blocks and typed Plan evidence, not display text.

The range transcript records every expected `read_exact(range)` or explicitly
allowed coalescing alternative. Split Header/Block varints, keys, values, stored
prefixes, and markers at every byte. Payload skipping jumps by its admitted
extent without staging the object.

Run clean/worst/malformed files through local, S3 Version-ID, and S3 ETag plus
`If-Match`; exact/short/overlong/ignored/full-body/wrong-content-range replies;
retry before and after charged body; redirect; drift; cache hit/over-read; late
completion; revoke/cancel; endpoint stop; and final-Revision race. Honest local
and S3 DTOs match; every fault publishes no partial arena.

## 4. CSV `csv-standard-v1` matrix

The contract is UTF-8; strip at most one leading UTF-8 BOM; comma; double quote;
doubled-quote escape; required unique nonempty header; no comments; CRLF or LF
with one external style; quoted newlines; strict width; empty string not NULL;
preserved whitespace; uncompressed; all fields `Utf8`; no source statistics or
predicate pruning. These are explicit reader choices, not detected file facts
([Arrow CSV `Format`](https://docs.rs/arrow-csv/58.4.0/arrow_csv/reader/struct.Format.html)).

### Grammar, BOM, UTF-8, and chunks

Clean grammar: unique ASCII/Unicode headers; CRLF/LF; missing final terminator;
quoted comma; doubled quote; quoted CRLF/LF; empty quoted/unquoted field; spaces;
leading `#` data; exact 1/2/many-field widths; header-only zero-row file.

Malformed: empty file/no header; empty/duplicate header; mixed endings; bare CR;
unmatched quote; junk after closing quote; short/long row; too many fields;
field/record ceiling; invalid UTF-8; UTF-16/UTF-32 BOM; and a clean prefix before
each error. Header-only is valid; no first data record is required.

Split `EF BB BF` after bytes 0/1/2, use one-byte chunks, and end after each
truncated prefix. Strip exactly one BOM; a second is ordinary field content.
Split representative 2/3/4-byte scalars after every byte in a header, unquoted
field, quoted field, and before delimiter/quote/terminator. Include invalid
continuation, overlong, surrogate, out-of-range, and EOF-mid-scalar.

Run every case as one chunk; one byte per chunk; fixed 2/3/7/16/4,096/64-KiB;
seeded nonuniform; and surgical BOM/UTF-8/CRLF/doubled-quote/quoted-newline/
delimiter/terminator/limit splits. Arrow's Decoder retains partial records, so
all schedules must yield the same rows or earliest typed failure
([Arrow CSV `Decoder`](https://docs.rs/arrow-csv/58.4.0/arrow_csv/reader/struct.Decoder.html)).

### Sample and later-malformed truth

StandardText Open parses the header and first 1,000 complete data records, EOF,
or sample-byte ceiling. Retain records/bytes observed, EOF, stop reason, and
newline style—not sample rows and not a whole-file-valid claim.

Cases: 0/1/999/1,000/1,001 clean records; EOF exactly at a boundary; record
limit with clean suffix; byte limit exactly at a boundary and one byte into the
next record; exact header/field/record limit; malformed record 1,001; error just
past byte coverage; and later invalid UTF-8/quote/width/newline. Valid sampled
Open succeeds; later Preview fails without replacing prior evidence; Query
publishes no partial Run.

Future Explicit/Inferred contracts and their proposed 10,000-record inference
candidate are outside this gate. They neither alter nor block the fixed 1,000
record StandardText coverage.

### Preview cursor and Query

Preview tests File/Field equality; first/next/final/EOF pages; quoted-newline
records across pages/chunks; and cursors bound independently to Window, Session,
Revision, contract fingerprint/version, attempt, policy profile, next offset,
and record ordinal. Reject stale/wrong/replayed/cross-format/scope cursors before
I/O. Test replacement, cancel/retry, drift, and no raw offset over IPC. A cursor
is not Structure evidence.

Query starts at byte zero with a fresh ordered stream. Quoted newlines disable
range repartitioning; filter/statistics remain unsupported/unknown
([DataFusion `CsvSource`](https://github.com/apache/datafusion/blob/54.1.0/datafusion/datasource-csv/src/source.rs#L274-L405)).
Test projection, residual filter with match only in final record, aggregate,
order, LIMIT, self-join, empty-string/null truth, `#`, quoted newline, and late
malformed input. Planning/`execute()` read zero bytes; first poll starts I/O;
self-join readers are fresh but share the Run ledger.

Present each file through local and monotonically increasing exact S3 ranges.
Exercise Version-ID, ETag/`If-Match`, every chunk schedule, cache, retries,
short/overlong/ignored/full-body ranges, redirect, drift, late completion,
revoke/cancel, and endpoint stop. `object_store` range/condition types are only
transport primitives; Prisena verifies exact range/length and accounts them
([`GetOptions`](https://docs.rs/object_store/0.13.2/object_store/struct.GetOptions.html),
[`GetResult`](https://docs.rs/object_store/0.13.2/object_store/struct.GetResult.html)).

## 5. Exact and first-rejected boundaries

The normative form uses the **same required input**: it succeeds with
`limit = observed` and fails with `limit = observed - 1`. An equivalent helper
may hold limit `L` and compare input `L` with input `L + 1`; reports must name
which form was run. Keep one axis variable and all other dimensions small.

| Axis | Exact accepted observation `L` | Equivalent `+1` input |
| --- | ---: | ---: |
| Avro long | 10 bytes, valid terminal form | 11-byte overlong form |
| Header metadata entries | 4,096 | 4,097 |
| Avro Schema nodes | 8,192 | 8,193 |
| Avro Schema recursion, standalone candidate | 128 | 129 |
| Avro complete Blocks | 100,000 | 100,001 |
| one stored/decoded Block | 64/128 MiB | each + 1 B |
| CSV fields | 4,096 | 4,097 |
| CSV one field/record | 4/8 MiB | each + 1 B |
| CSV decoder batch | 32 MiB | 32 MiB + 1 B |
| CSV sampled records | 1,000 observed | 1,001st remains unsampled, not failure |
| retained value window | 64 KiB | request + 1 B rejected by contract |
| Preview columns/rows | 64/100 | 65/101 |
| Preview cell bytes | 4 KiB | 4 KiB + 1 B |

Standalone 64-MiB retained, 128-MiB working, source/wire, Live/Run, and deadline
values remain candidates until real calibration. Test injected accounting at
observed/observed-1 plus measured corpus. Deadlines are half-open: completion
and drain must be strictly before the deadline; use a deterministic clock for
the boundary and separately measure real p95.

The standalone recursion row is not the Paimon family policy. #176 already
fixes Paimon Avro Schema nesting and parser recursion at 64/65; the standalone
Structure decision may keep or lower its 128 candidate but cannot raise or
substitute for the Paimon gate.

## 6. Shared lifecycle/source matrix

| Phase | Cases |
| --- | --- |
| request | invalid kind/intent/reference rejected before I/O |
| Open | stage, unwind, cancel, deadline, drain, audit, final Revision race |
| admission | Account observed/observed-1, deterministic process winner/cleanup |
| projection | zero-I/O retained DTO, stale reference |
| Live | replacement success/failure/cancel, fresh reader, final validation |
| Query | filter/LIMIT/self-join, first failure, drain, immutable Run |
| close/Latest | release once; new Revision/Session; old evidence immutable |

Assert one Open Attempt per Window; no partial Session; worker guards inside
real work; late completion rejected; retry/cache accounting monotonic; final
source instability outranks parser evidence; errors ordered by lowest byte/
Block/record then fixed code; no source secrets over IPC; honest local/S3 DTO
equality; and no generator/test server/fixture secret/alternate whole-object
reader in production artifacts.

## 7. Reuse #176 Paimon Avro, do not copy it

#176 already fixes 64-MiB retained, 128-MiB working, 64-MiB metadata reads,
128-MiB contained-S3 wire, a 15,000-ms family deadline, 100,000 Blocks, and
complete 1k/10k/100k clean/worst/malformed local/remote matrices
([accepted summary](https://github.com/prisena/prisena/issues/176#issuecomment-5374700656)).

`paimon_reuse` pins that manifest SHA, exact fixture IDs, and child-object SHAs.
#180 may present those child bytes through standalone Avro, but Paimon lanes open
the original tables through the required bridge and same-pass Query observer.
Missing/changed material fails setup; never regenerate a similar substitute.
Standalone and Paimon gates do not substitute for each other despite sharing
bytes. CSV has no Paimon lane: pinned dispatch has no CSV physical reader
([format dispatch](https://github.com/apache/paimon-rust/blob/403a2b2e9bfc4ea66cd7e633619f1460efd18bc8/crates/paimon/src/arrow/format/mod.rs#L166-L211)).

## 8. Report and pass rule

Each report row records corpus/fixture/artifact SHA; lane/source/guard; operation
and policy; expected/actual outcome/failure position; range/account transcript
SHAs; source/wire/retained/working; requests/attempts/cache/over-read; worker
start/drain; elapsed; rows/structure/Run SHAs. The run header records Prisena
commit, lockfile SHA, profile, OS/architecture, and clock mode. It excludes raw
paths, keys, guards, endpoints, credentials, and payloads.

A family passes only when provenance reproduces; every clean/worst/malformed/
boundary lane matches its oracle/transcripts; honest local/S3 pairs agree;
faults fail closed; retained projection is zero-I/O; replacement/drain holds;
no-pruning residual truth holds; and reused #176 SHAs match. Native WKWebView,
signed/provider, shipping, locked tests/build/lint, and release acceptance remain
separate named gates. Until all relevant gates pass, these formats remain
unaccepted prototype work.

## Suggested #180 resolution comment

Fixture planning is complete in `docs/research/avro-csv-fixture-matrix.md`. It
fixes generation-time provenance, per-lane oracles and range/account transcripts;
Avro Header/Schema/Block, six-codec, resolution, no-pruning, and local/S3 cases;
the narrow `csv-standard-v1` grammar, BOM/UTF-8/chunk/sample/later-error/cursor/
Query cases; shared lifecycle; and exact/first-rejected boundaries. It reuses
#176's Paimon Avro 1k/10k/100k manifest/objects by digest instead of duplicating
the corpus. This is a research/test charter only; no production capability is
implemented or accepted.
