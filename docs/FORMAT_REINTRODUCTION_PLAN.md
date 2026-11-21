# ORC and Avro reintroduction

Approved on 2026-10-21 by the repository owner's request to implement through
incremental pull requests. [ADR-0184](decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md)
owns the scope; [PLUGINS.md](PLUGINS.md) owns the implementation contracts.
This is an execution ledger: implementation, automated checks and native
acceptance are recorded separately below.

## Outcome and scope

Add local, read-only ORC and Avro Object Container File plugins through the
existing generic path. Preserve the default Parquet build. Each format's
development selection now provides Open, Schema and structure
inspection, bounded Preview, read-only Query and bounded source-byte details.
Use the current Parquet presentation grammar and shared Tools with each
format's own subjects and evidence. Generate, remote reading, non-OCF Avro
encodings, table formats and default-product promotion are deferred.

The archived branch `archive/v1-formats-20260926` supplies algorithms and
regression cases, not current adapters, routes or acceptance. Its DataFusion
54.1 / Arrow 58.4 cohort differs from the application's 55.1 / 59.3 cohort.
Decoder hardening tracked in [#198](https://github.com/prisena/prisena/issues/198)
must be checked against the exact candidate sources before adoption.

## Pull-request sequence

Each row is a reviewable slice. Split a row further when a decoder change or
cross-stack verification warrants it. Merge a slice only after its own gates
pass, then start its dependent slice from the merged main branch.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| P0 | Scope decision, this plan and current-document routing | Review facts, relative links, immutable ADR bodies and `git diff --check` | Merged [#686](https://github.com/prisena/prisena/pull/686) |
| P1 | Isolated dependency probes for both formats, exact-cohort read/Query evidence and comparison with archived hardening | Locked probe tests and Clippy; no application dependency or support claim; record any failed capability gate explicitly | Merged [#687](https://github.com/prisena/prisena/pull/687); unmodified row readers rejected, checked successors admitted in P3/P6 |
| P2 | ORC bounded local capture and metadata-only plugin: recognition, Overview, Schema, Stripe/Column/Stream pages and development selection | Parser/extent/budget/cancellation tests; generated/selection/conformance gates; full automated checks and native Open smoke | Merged [#688](https://github.com/prisena/prisena/pull/688) |
| P3 | ORC bounded Preview and guarded Query through the shared runtime | Type/codec support matrix, source-change and failure tests, exact query results, native Preview/Query/Run smoke | Merged [#689](https://github.com/prisena/prisena/pull/689) |
| P4 | ORC bounded Stream/index detail and Bytes pages, format marks, complete inspection presentation | Evidence/offset/codec bounds; light/dark/system and minimum-window smoke; native detail and cancellation smoke | Merged [#690](https://github.com/prisena/prisena/pull/690) |
| P5 | Avro bounded Header/Writer Schema/Block capture and metadata-only plugin, development selection | Framing/sync/varint/schema/budget tests, generated/selection/conformance gates and native Open smoke | Merged with P6 in [#691](https://github.com/prisena/prisena/pull/691) |
| P6 | Avro bounded Preview, guarded Query and Block Bytes/detail | Exact/one-smaller codec ceilings, fragmented sync and first-error termination regressions, type support matrix, native Preview/Query/detail smoke | Merged with P5 in [#691](https://github.com/prisena/prisena/pull/691) |
| P7 | Both-format acceptance and current-document reconciliation | All selections pass; native acceptance tied to tested commits; default build remains Parquet; all outstanding limitations explicit | Complete for local development; evidence and limitations below |

## Interfaces and page design

- Each declaration lives in `plugins/formats/<id>/plugin.json`; its native
  crate uses `prisena-plugin-sdk`. The Worker's feature and dependency entries
  are handwritten. Generated Worker test entries register plugin-owned
  Host-path coverage with the compiled adapter. Add format-owned marks, copy
  and generated wire roots as needed.
  [Avro tests](../plugins/formats/avro/native/host_tests/), [ORC tests](../plugins/formats/orc/native/host_tests/).
- Open publishes a complete admitted capture under explicit bounds or fails;
  retained projections read that capture without source I/O. Detail, Bytes
  and Preview are declared live reads. Large inventories use deferred pages,
  paged tables and lazy Outline listings within the existing Document bounds.
- ORC pages use File, Schema, Stripes, Stripe, Column and Stream subjects.
  Index/Bloom presence and decoded payload are separate evidence; unsupported
  encryption or codecs receive actionable failures or honest unavailability.
- Avro pages use File, Header, Writer Schema, Data Blocks and Data Block
  subjects. Inventory follows actual framing and sync markers while skipping
  stored payload where possible; its work is bounded even when the file has
  no footer directory. Schema inspection preserves unions and named types;
  Preview/Query document the admitted Arrow mappings separately.
- A layer page opens with figures, one picture of its parts and then details.
  Properties, Preview, Physical entries and Bytes use the existing rendering
  and lifetime rules. Only measured or decoded ranges and fields are drawn.
  Missing statistics, row mappings or decoder capabilities remain absent.
- Query returns the format's DataFusion provider and Revision guard to the
  shared runtime; it does not add an executor or private Run presentation.
  Providers consume delivered readers/stores rather than reopening paths.

## Verification and merge discipline

The repository has no CI workflow. Every PR records local commands, tested
commit, results and material limits. Read the entire diff and obtain an
independent review before merging; resolve actionable findings first. Use the
verified head SHA when merging and confirm the resulting main commit before
the next PR. Do not treat the absence of GitHub checks as passing evidence.

- Documentation: facts, local links and `git diff --check`.
- Dependency probes: independent lockfiles, locked tests and warnings-denied
  Clippy; inspect the resolved engine/Arrow cohort. Passing probes prove only
  their named scenarios, not application containment or native integration.
- Application additions: Rust format, workspace locked tests and
  warnings-denied Clippy; frontend build and Bun tests; wire, plugin
  generation/imports, frontend selection, Host and Worker gates. Apply the
  [repository verification matrix](../AGENTS.md#verification-matrix).
- Native paths: follow [LOCAL_ACCEPTANCE.md](LOCAL_ACCEPTANCE.md), adding
  format-specific cases for Open, structure navigation, Preview, Query/Run,
  source changes, cancellation and Session retirement as those slices land.
  Browser Mock recordings prove presentation only and must come from real
  Worker replies. Check all appearance modes and minimum-window behavior.
- Preserve the canonical Parquet fixture. New format fixtures need a tracked,
  deterministic generator and must be small, deliberate and described.

## Execution evidence

- P0 began from `main` at `5dc00b6e` on 2026-10-21. The working tree was clean;
  no open PR targeted this change. [PR #686](https://github.com/prisena/prisena/pull/686)
  merged as `fbc21426` after local-link/diff checks, exact preservation of the
  earlier ADR body and independent review. Implementation is not yet present.
- P1 probes run independently under `spikes/`, outside the Cargo workspace.
  [ORC reproduction and source audit](../spikes/orc-reintroduction/README.md)
  exercise published `orc-rust =0.9.0`; [Avro reproduction and source audit](../spikes/avro-reintroduction/README.md)
  exercise published `arrow-avro =59.3.0`. Both independent locks preserve every
  shared Arrow package at 59.3.0 and every DataFusion component at 55.1.0;
  the application manifest and lock remain unchanged.
- ORC's three base tests and four Query-feature tests pass, as do format and
  warnings-denied Clippy checks. The fixture is generated deterministically in
  memory; SQL uses decoded batches in a `MemTable`, proving type/SQL handoff
  only. The SQL executable's macOS linker emits a compact-unwind warning;
  it still executes successfully. Upstream metadata, codec and nested-value
  allocation paths lack the required checked handoff and resource limits.
- Avro's eight tests, format and warnings-denied Clippy checks pass, including
  three test observations that intentionally
  reproduce unsafe published behavior: fragmented Header sync corruption,
  accepting a corrupt repeated Block sync marker and a caught short-Snappy
  panic. Those observations reject the unmodified reader for application
  input. Codec roundtrips, a small union mapping and in-memory SQL do not
  establish source-backed provider or native integration.
- Both probe diffs passed independent source/evidence review with no actionable
  findings. Their READMEs give exact locked reproduction commands and limits.
- P2 may implement its own bounded metadata-only parser using public ORC
  protobuf definitions, initially rejecting encryption and compressed
  metadata. It must not call the unbounded upstream reader, schema converter
  or decompressor. P3 and P6 require separate decoder-hardening/source-policy
  reviews and adversarial bounds tests before Preview/Query admission.
- P2 implements the source-neutral ORC metadata leaf and generic adapter under
  [ADR-0185](decisions/0185-use-published-orc-declarations-behind-bounded-capture.md).
  It reuses public protobuf declarations behind its own bounded capture and
  NONE/ZLIB/SNAPPY/LZ4/ZSTD metadata decoding; it rejects encryption, LZO and v2.
  The development selection adds no row decoder, remote source or Generator.
  Its four-row/two-Stripe fixture has a tracked deterministic generator.
  Open retains metadata only; the Stream Bytes page requests its first real
  source window on demand. No upstream row reader is reachable in this slice.
- P2 native acceptance on 2026-10-21 binds to `4a239954`, using the ORC
  development selection in a freshly built debug `Prisena.app`. A disposable
  fixture opened with four rows, two Stripes and the correct LONG schema.
  Schema/Stripe/Column/Stream navigation, the streamless STRUCT Column and
  raw `fe 02 04` at file offsets 3–5 passed. Binary/hex and relative/file
  offsets agreed. After mutating only the disposable source, retained pages
  remained readable and a previously unread Bytes window failed
  `sourceChanged (revision)`. The Session closed cleanly. Light, dark and
  system appearances passed; system was restored. Parquet retained its
  Preview/Query controls and a native `SELECT COUNT(*) AS rows FROM data`
  returned 6,000, with real Run Evidence. This is local development acceptance,
  not signing, distribution or row-decoder acceptance.
- P2 automated gates passed: 1,000 workspace Rust unit/doc tests (22 ignored),
  warnings-denied workspace Clippy, Rust format, 2,357 Bun tests, frontend
  build, generated plugin/wire/mark checks, plugin import boundaries, eight
  frontend selections, both engine-free Host targets and the complete Worker
  feature/selection gate. The ignored recorder produced the ORC Browser Mock
  documents from actual Worker replies, including deferred first Bytes windows;
  every recorded payload passes its generated Rust-schema validator. A
  follow-up replay fix and its regression test affect only the Browser Mock,
  recorder and test evidence. Browser presentation showed the recorded
  `fe 02 04` and representative Overview/Bytes layouts at 400×270. The native
  pass used the normal-sized window; native minimum-window acceptance remains
  in P4/P7. macOS emitted the existing linker compact-unwind warning; executable
  and native checks passed.
- P3 adds the checked reader and measured-tail handoff of
  [ADR-0186](decisions/0186-adopt-an-inventoried-checked-orc-reader.md), cached
  admitted schema/metadata, incremental Preview and fresh descriptor-backed
  Query scans through SDK blocking producers. Independent reviews resolved
  the raw tail-proof gap and a numeric Preview/Stripe/Outline total boundary:
  capture now explicitly refuses declared rows above the exact wire-integer
  ceiling. `Value::count` already preserved larger values as text; the defect
  was in numeric contracts. The read-only source verifier and all 26 checked
  reader tests pass, as do the leaf's 26 tests and its strict Clippy.
- P3 native acceptance on 2026-10-21 binds to implementation `bbbcadd4`.
  The ORC development debug bundle opened a disposable 488-byte, three-row,
  two-Stripe fixture. Preview and `SELECT *` returned the exact nullable
  Unicode text, sparse Union, List and Struct values. Count/sum/count(label)
  and nested score sum were 3/6/2/400; a fresh self-join returned 12 and LIMIT
  returned id 1. Results, all four Plan phases and real Profile observations
  were readable (225 observations for the aggregate Run). A held Query
  canceled without Results; the next Query returned 3. DELETE was refused.
  With a new unread Session, mutating only the disposable source left Schema
  readable but refused Preview and Query with `sourceChanged (revision)`.
  After restoring bytes, Open Latest acquired a fresh Revision and Query
  returned 3. Light/dark/system appearances passed and
  system was restored. Native minimum-window acceptance remains in P4/P7.
- That pass found an empty Caveats group when row binding succeeded.
  Independently reviewed follow-up `27c0a41d` omits only the empty group,
  preserving real warnings. Its 18 adapter tests and refreshed real Worker
  recordings pass. A fresh debug bundle of that commit showed the correct
  complex Preview with no empty group, returned count/sum 3/6, and passed a
  Parquet Preview plus count Query of 6,000; both Workers remained ready.
- P3 final automated evidence: 1,029 workspace Rust tests passed (22 ignored),
  strict workspace/all-target Clippy and format; 2,359 Bun tests, frontend
  build, eight selections, generated plugin/wire/mark checks and import gate;
  both engine-free Host targets and the complete Worker selection gate.
  Reader-source verification checks 60 original files, 18 explicit patches
  (including the corrected Rust floor) and four added checked-source files.
  Real Host conformance verifies cross-Stripe Preview, exact sums and fresh
  self-joins. Post-recording schema/Bytes/Union tests pass (13 tests before
  the empty-group-only refresh, then the 11 relevant recording tests).
  Every resolved package version and unrelated lock edge is preserved.
  Existing macOS compact-unwind linker and Vite chunk-size notices remain;
  these passes establish local development behavior, not distribution.
- P4 implements bounded ROW_INDEX/BLOOM_FILTER/BLOOM_FILTER_UTF8 reads with
  fixed Stream summaries and separate 100-row entry/raw-vector pages. Its
  shared preflight, codecs, source/decoded/protobuf/retained bounds and
  72 MiB per-read component policy are documented in the leaf/plugin guides;
  it adds no Query-pool reservation or Session detail cache. The new 183-byte
  deterministic index fixture leaves the 114-byte fixture unchanged.
  Stripe/Column/Stream reuse the existing physical-group/field-segment/bytes
  silhouettes through explicit aliases and three palette slots.
- Independent P4 source/native review found one lossy int32 nanos boundary
  in protobuf preflight. It now rejects narrowing before Prost; canonical
  negative int32 and Date ZigZag boundaries stay exact. The leaf's 40 tests,
  adapter's 27 tests, direct independent reproduction, final workspace's
  1,052 tests (22 ignored), strict Clippy, frontend build, eight selections,
  Host/wire/source/mark/plugin gates and complete Worker combinations pass.
  The Browser Mock uses real index-fixture replies; visual testing found its
  recorder skipped deferred page actions, now covered by bounded crawling
  and a real navigation regression. A 400×270 browser viewport can open and
  scroll the positions table. This is presentation evidence; P4 native
  detail acceptance is recorded after the implementation commit.
- P4 native acceptance on 2026-10-21 binds to `1b2802e3`. A fresh ORC
  development debug bundle opened a disposable copy of the 183-byte fixture:
  automatic Row Index detail reported two entries, positions `[0,0]` and
  integer value count/min/max/sum 1. Fixed64 Bloom reported hash count 3,
  64 bits/two set bits and raw word `0000000000000081`; UTF-8 Bloom reported
  eight bits/two set bits and raw byte `81`. Entry/raw-vector links worked.
  Mutating only that disposable source before a new Stream read produced
  `sourceChanged (revision)` and no decoded-entry claim; restoring the source
  and Open Latest recovered a new Session. Both old Sessions closed normally.
  A freshly generated ZLIB fixture reported 37 stored/42 decoded Row Index
  bytes, two entries with three raw positions each, and its raw Bytes page
  matched `44 00 00 e3…` at file offset 3. Light/system and dark pages were
  inspected; system and the three visible Tool regions were restored.
  Parser cancellation at every checkpoint and adapter cancellation/authority
  cases are unit evidence; the shared native Query cancellation pass is P3.
  No timing-dependent mid-index cancel is claimed. The 400×270 scrolling
  positions check is Browser Mock presentation evidence; the native pass used
  a representative 1280×705 window. A complete native size/theme matrix remains
  outside this local pass, as in the main acceptance guide.

- P4 merged as `18543f8f` in [PR #690](https://github.com/prisena/prisena/pull/690).
  P5 and P6 are implemented together in the next reviewable slice: the same
  bounded Header/schema handoff is needed for metadata admission and checked
  row construction. Their decoder work was independently prepared and reviewed
  before activation. This combines implementation stages without promoting
  product scope or treating checks as native acceptance.
- Avro activation uses the source policy of ADR-0187, adds only its leaf, native
  declaration/feature and explicit development selections, and keeps every
  existing resolved package version/source. The lock adds checked Arrow Avro
  59.3.0 plus registry crc/crc-catalog/strum_macros, preserving the engine and
  credential pins. The new 1,446-byte rich fixture is generated deterministically
  by the leaf example; neither canonical Parquet nor original ORC changes.

- Avro implementation commit `3f79cbc6` passes 1,088 workspace Rust tests
  (22 ignored), strict workspace/all-target Clippy and Rust format. Its active
  leaf/adapter have 21/15 tests; the independent checked source has 26 locked
  regressions and strict Clippy. Offline verification covers 30 original files
  and seven patched source files. All existing package identities/versions
  remain unchanged. An independent integration/Host review and a separate
  adapter/lifecycle/presentation review have no remaining actionable findings.
- The Avro Host lane has six passing checks, including 1,025-row cross-batch
  Preview/Query, source-change refusal with retained Schema, recursive-schema
  metadata-only behavior and operation conformance. Its explicit real Worker
  recorder produced 12 projections, one Preview window and Query collect/off
  frames with all 15 columns. Independent frontend raw-Deflate comparison and
  the actual grid readers verify stored/decoded Bytes, dense Union, nulls and
  empty records. Final frontend suite: 2,367 passed, zero failed.
- Frontend build and 11 selection profiles pass, including Avro alone, its
  development selection, the combined selection and unchanged default Parquet.
  The engine-free Host checks both macOS targets; 96 wire schemas/two generated
  TypeScript outputs, ten plugin outputs, 114 marks and import boundaries pass.
  All 18 Worker feature combinations and their strict Clippy pass. The selected
  combined frontend contains no Browser Mock recordings. Browser presentation
  at 400×270 reaches Block/Bytes pages; normal-size decoded Bytes shows 184
  measured bytes in Payload offsets without file coordinates. This browser
  evidence does not establish native integration. Existing macOS compact-unwind
  linker and Vite bundle-size notices remain; native acceptance follows below.

- Avro native acceptance on 2026-10-21 binds to `3f79cbc6`, in a freshly
  built debug `Prisena.app` with `format-development.json` (Parquet/ORC/Avro).
  A disposable 1,446-byte Deflate OCF opened with three declared records, two
  Blocks and 26 writer-schema types. Header showed real codec/metadata/sync;
  Writer Schema preserved logical types, both Union branches and the named
  empty-record reference. Explicit Sample rows and `SELECT * FROM data ORDER BY id`
  returned all 15 correct columns: Unicode text, nullable Boolean, decimal,
  microsecond timestamp, date, binary/fixed/enum, array/map/nested record, dense
  Union and empty/nullable empty records. The aggregate returned 3/6/−6,
  self-join 12 and LIMIT id 1. The real aggregate Run offered four Plan phases
  and 223 Profile observations on seven operators. DELETE failed; a held
  Query canceled without Results and the next count returned 3.
- Native Block #0 showed 174 stored bytes (three framing, 155 payload, 16 sync)
  beginning `04 b6 02 5d…` at file offset 1,153, matching the fixture. Its
  separately measured Deflate output had 184 bytes beginning `02 1e 72 6f…`
  in Payload offsets, without file coordinates. Hex/Binary and Selected bytes
  showed the same data. Dark, explicit Light and System appearances were
  inspected and System restored. The native pass used representative windows;
  the 400×270 check above is Browser Mock presentation, not native-size proof.
  A complete native size/theme matrix remains outside this local pass.
- In a fresh native Avro Session, appending one byte to only its disposable
  file refused the first Block detail, explicit Preview and Query with
  `sourceChanged (revision)`. Retained Writer Schema remained readable, and no
  decoded-byte length was fabricated. Restoring bytes and Open Latest created
  a different Revision and its count returned 3. That temporary Workspace
  closed normally. A 1,025-row/205-Block Deflate source paged through windows
  0–99, 100–199 and 200–204; aggregate returned 1,025/525,825. A fresh SQL scan
  returned ids 1,023/1,024/1,025 with Union values `"choice-1023"`, `10240`,
  `"choice-1025"` and correct empty/nullable empty records across the decoder's
  batch boundary. Its Tabs/Sessions closed normally.
- The same native application then opened the ORC index fixture: Preview
  returned ids 1/2, UTF-8 Bloom detail decoded two entries and count/sum returned
  2/3. Parquet retained automatic Preview and its count returned 6,000. All
  three actual Workers were ready, System appearance was restored, and the app
  quit through its normal command to retire the remaining Sessions/Workers.
  These are local development checks, not signing/distribution, remote access
  or default-product promotion.

## ORC failure diagnostics

The ORC adapter records the origin where Open maps the capture failure.
The existing public metadata diagnostic explains malformed ORC content.
For metadata source read or seek errors and out-of-scope Stream reads,
the local development selection can carry a fixed Developer Detail.

```sh
PRISENA_BUILD_CONFIG=build-configs/orc-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-orc,query,developer-detail,test-support \
  host_query_tests::spawned_worker::orc_failure_smoke::orc_reports_corrupt_open_and_out_of_scope_stream_reads \
  -- --ignored --exact
```

The confined test opens a disposable four-byte ORC fixture with an invalid
postscript length, then opens the tracked inspection fixture and requests
a Stream outside its retained inventory. It checks each failure's code,
subject, explanation and origin, and correlates both Worker Log records
through their actual Epoch and owning Window Job.

Verification on 2026-11-17 passed this paired ORC development test,
27 ORC adapter unit tests, 50 ORC-selected Worker unit tests and both
strict Clippy checks. The original ORC source inventory check passed.

## Avro failure diagnostics

The Avro adapter records the origin at the Open and read mappings.
Source read, seek and Header verification failures use fixed Developer
Detail text. A seek past a stored Block uses a fixed public diagnostic.
An out-of-scope Block read keeps `unknownBlock (avro)` and identifies the
retained framing boundary.

```sh
PRISENA_BUILD_CONFIG=build-configs/format-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-avro,plugin-orc,query,developer-detail,test-support failure_smoke:: \
  -- --ignored
```

The paired tests check an OCF Header truncated after its magic and an
out-of-scope Block request on the tracked Avro fixture. Both failed Jobs
carried their expected explanations and correlated Worker Log records.
The ORC failure test also passed on the same paired build. On 2026-11-17
the 15 Avro adapter tests, 57 Avro-selected Worker unit tests, strict
Clippy and the Arrow Avro source inventory check passed.

## ORC SDK defaults

[PR #1137](https://github.com/prisena/prisena/pull/1137) binds ORC's local
source and its owning Session through the SDK and uses the common
retention estimate, result constructors and generated release.
Open reports its measured capture through the Open scope and supplies the
existing checked capture, policy and format-specific refusals.

Preview admits the read in `LiveReadScope` and streams the shared batch
window into the bounded encoder. The checked ORC reader keeps its per-source
and per-delivery gates. Early EOF within the admitted window still fails.
Preview checks completion and the final Revision after the reader drops.
Stream detail uses the scope's range read between its existing bounded
component checks, and Stream Bytes preserves its own read checkpoints.

The shared local Query guard drains the actual blocking producers before
calling ORC's final read fence. ORC retains the original source checks and
its first recorded source refusal, ahead of a later observed Revision failure.

Measured across handwritten production code in `lib.rs`, `rows.rs`,
`document.rs` and `stream_detail.rs`, the adapter goes from 2,770 physical
lines to 2,675. Direct `JobExecutionContext` calls go from 20 to 9 including
clones, and from 18 to 6 without clones.

Both SDK feature modes passed 199 tests at `c9db44ea2`. A new regression
requires admission before the descriptor read and again before delivering
its bytes. The ORC leaf and adapter passed 40 and 27 tests. The ORC-only
Host runs passed 67 without Query and 68 with Query.

Real recordings at `e2b1ae55c` and `c9db44ea2` matched 42 of 43 ORC files
byte for byte. The normal Query evidence kept its 9,146-byte length and
changed only durations and timestamps. The Avro regression matched 20 of
21 files with timing differences in one same-length evidence segment.
CSV matched eight of ten files. The normal Query timing changed the
evidence from 15,733 to 15,726 bytes and changed its derived count.

The paired `orc-development.json` Worker had SHA-256
`5552831180b7f33ee7ceb978085aa030a75386838a1996f0cabd22c7f2474c70`.
The CLI opened the fixture, projected its schema, previewed two rows and
returned count 4. The paired corrupt Open and out-of-scope Stream probes
kept their classifications. Avro and CSV passed their paired CLI flows
and confined probes. ORC Session source refusals now originate at the
SDK binding. The prior drain and projection classifications may carry
fixed Developer Detail, and the failure-cause gate passed with those
two obsolete discard entries removed.

The independent ORC source verifier checked 60 published files, 18
patches and four added files. All 26 locked reader tests and both strict
source and harness Clippy commands passed. The frontend build, 2,544
Bun tests, plugin and frontend selection, Host graph and wire gates passed.
`bun run default-worker:check --plugin orc` used the full matrix because
the SDK changed. All 39 Worker selections and warnings-denied Clippy
checks passed at `c9db44ea2`, with 6,034 tests across 72 test processes.

## Avro SDK defaults

[PR #1136](https://github.com/prisena/prisena/pull/1136) uses the SDK's
ordinary local-file Session binding, retained-byte estimator, Document
result helpers and generated Session release in Avro. The
capture and checked row schema are still Avro's, under the existing OCF
reader and memory budgets.

Preview uses a `LiveReadScope` that streams one bounded batch window into
the existing incremental Rows encoder. Admission is checked before each
batch. If a decoder fails, a changed Revision or a failed read admission
takes precedence. Preview still asks the checked decoder for the exact
admitted prefix. It finishes the source checks after the encoder returns.
The Block Bytes and detail paths use the shared read start and completion
gates around their existing reads, codec checks and encoding.

The local Query scope validates the retained row schema before read admission.
The format supplies the checked blocking provider and its drain. The guard
stops and joins its producers before the final read admission and Revision
check. Revision and read admission failures take precedence over the
provider's recorded failure. The provider continues to pay its working
allowance before starting its reader.

Measured across the handwritten `lib.rs`, `reads.rs`, `query.rs` and
`document.rs`, the adapter goes from 1,909 physical lines to 1,805.
Direct `JobExecutionContext` calls drop from 33 to 15 including clones, or
from 27 to 11 counting only context operations.

The Session source-refusal Origin now points at the SDK binding.
The adapter still maps decoder failures and the blocking drain failure.
The drain and batch projection preserve their code and subject and can
include a fixed Developer Detail in development builds. The
failure-cause check passed with the two obsolete discard exceptions removed.

Real Browser Mock recordings at `cea233623` and `d90343041` matched
20 of 21 Avro files byte for byte. Only the executed plan timing and
observation and summary timestamps varied in one evidence segment.
Both versions of that segment were 20,142 bytes. The SDK change was also
tested against the CSV recordings from E3a. Eight of ten files were
byte-identical. Timing changed the normal Query evidence from 15,726 to
15,733 bytes and the derived count in its envelope.

The Avro-only Host suites at `d90343041` passed 73 tests without Query
and 75 with Query. Both SDK feature modes passed 198 unit tests each.
The Avro leaf and adapter passed 21 and 15 tests. The paired
`avro-development.json` Worker had SHA-256
`48d4e413ea555b3c75d15e020bfee530396d512577af782cda6dcff2d0d43b14`.
The CLI opened the fixture, projected its schema, previewed two rows
and returned count 3. Its truncated Header and the paired failure probe's
out-of-scope Block retained the existing classifications. The CSV CLI
returned two rows and count 2. Both confined CSV probes passed.

The source inventory verified 30 published Arrow Avro files and seven
patched source files. All 26 tests in the independent locked harness
passed, as did strict Clippy for the source and harness. The frontend
build, Bun's 2,544 tests, build selection, Host graph and wire gates passed.
`bun run default-worker:check --plugin avro` used the full matrix because
the SDK changed. All 39 Worker selections and warnings-denied Clippy
checks passed at `d90343041`, with 6,033 tests across 72 test processes.

## Avro legacy cause reductions

Avro's Open Document retains the writer-schema reason in its existing
warning. Query classifies the `StreamingTable` schema mismatch into a fixed
Developer Detail under `queryProviderFailed (avro)`. The normal constructor
supplies the same schema to the partition and table, so the smoke tests
exercise provider construction without inducing that invariant failure.

The checked OCF decoder's read-admission stop marker is an intentional
classification. The owning operation rechecks Revision and read admission
for the typed failure. The ordinary scan checkpoint's consumer or drain
closure uses the existing cancellation marker. [O5](https://github.com/prisena/prisena/issues/1066)

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Avro | 4 → 0 | 0 → 1 | 0 → 1 | 0 → 0 |
| Repository | 1,061 → 1,057 | 45 → 46 | 3 → 4 | 15 → 15 |

At `6a5a25e55`, the four Avro-only Worker selections passed 523 tests across
10 executions and strict Clippy. The paired `avro-development` CLI opened
the tracked OCF, read its Schema, previewed two rows and returned count 3.
The confined Worker probe retained `avroReadFailed (metadata)` on the
truncated Header and `unknownBlock (avro)` for the out-of-scope Block.
The offline inventory verified 30 published files and seven patched files.
The 26 independent locked reader tests and the source and reader Clippy,
format and failure-cause gates passed.

## Completion on 2026-10-21

P5/P6 merged in [PR #691](https://github.com/prisena/prisena/pull/691) as
`2247c617`. P7 reconciles that merged tree and the acceptance above; this
closing change alters documentation only and creates no new native acceptance.
The approved local development scope is complete: both plugins use the current
generic Document/Tools/Query path, with real format-owned evidence and no
frontend module. The existing default selection remains byte-for-byte Parquet.

Use each format's development configuration, or both together:

```sh
PRISENA_BUILD_CONFIG=build-configs/format-development.json bun run dev
```

Select the format's button on Start. Local read-only inspection/Preview/Query
and bounded Bytes are delivered; new Generate, remote reads, table formats,
non-OCF Avro and default-product promotion remain deferred. Checked-source
maintenance and all component/type/scan limits remain contractual; metadata
inspectability does not imply every row mapping is supported. The minimum-size
checks recorded here are browser presentation checks; native behavior was
verified in representative windows. A full native size/theme matrix, release
signing and distribution are outside the recorded acceptance.

## Plugin guide adapter and reader checkpoints

This checkpoint preserves the source and acceptance notes from the shared plugin guide. Dated records describe their named revisions and cohorts.

Local read-only ORC and Avro OCF development plugins are approved scope under
[ADR-0184](decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md).
ORC and Avro inspection, bounded Preview and guarded Query are implemented. The [execution plan](FORMAT_REINTRODUCTION_PLAN.md) records acceptance
and later slices, using this same path.

The ORC adapter uses `prisena-orc` over the public protobuf declarations
of the inventoried `orc-rust =0.9.0` snapshot
([ADR-0186](decisions/0186-adopt-an-inventoried-checked-orc-reader.md)),
never its legacy unbounded reader/schema/decompressor constructors. It accepts local
unencrypted ORC v0.11/v0.12, captures the full admitted Schema and Stripe/Stream
directory and publishes Overview, Schema, Stripes, Stripe, Column and Stream
pages. Inventories use 100-row windows and deferred pages. Schema windows
hold 100 new types plus at most 31 ancestors, with each value bounded to the
Document text limit and the window's scope stated explicitly. Stream Bytes
is a live read of the Host-delivered file in
the shared 16 KiB window protocol; a retained Stream page performs no read.
The file's Revision is checked before and after Open and every Bytes read.

Opening a ROW_INDEX, BLOOM_FILTER or BLOOM_FILTER_UTF8 Stream completes its
fixed page with a live `orc.stream-detail` read. Separate entries, entry and
raw positions/bitmap pages use 100-row table windows. These pages show raw
ordinals, exact stored integers, known optional statistics fields, hash counts
and bit population counts. Positions include encoder state; they establish
no row mapping. Bloom bitmaps establish no membership, false-positive rate or
index usability. Missing and unknown-only statistics stay distinct; non-finite
numbers, large integers and unrepresentable signed fields are never silently
rounded or narrowed. Timestamp nanos require exact int32 values before Prost;
Date's sint32 fields use the full u32 ZigZag domain. Native displays preserve
stored timestamp units, without calendar/timezone interpretation.

Per index read, stored and decoded bytes are each capped at 8 MiB, protobuf
materialization and retained detail at 16 MiB each, entries at 4,096, positions
at 1,024 per entry/262,144 total, aggregate bitmap bytes at 4 MiB, statistics
strings at 16 KiB and boolean bucket values at 64. Codec windows/chunks remain
at most 8 MiB and actual source deliveries at most 64 KiB. Before any read,
the adapter validates the fixed 72 MiB sum of reader component allowances.
This is no RSS, aggregate memory or Query-pool reservation; LiveRead uses its
existing concurrency/authority gates and frozen result payload. Parsed details
are not cached in Sessions. Paging makes another bounded, revision-fenced read.
The [leaf guide](../crates/prisena-orc/README.md) states hard ceilings and the
deterministic index fixture generator.

ORC Open defaults to separate cumulative ceilings of 64 MiB for metadata
source delivery, decoded metadata, protobuf allocation admission and retained
evidence, with at most 16,384 Stripes, 4,096 schema types, 262,144 Streams,
depth 32 and 64 KiB strings/paths. The adapter further narrows retained bytes
to the frozen Session policy and current admission headroom. These are
component allowances, not an RSS or aggregate Open working-memory promise;
bounded input/output, materialization and retained evidence can coexist.
Compression chunks and ZSTD windows are capped at 8 MiB. NONE, ZLIB, SNAPPY,
LZ4 and ZSTD metadata are supported; LZO, encryption and v2 are rejected.
No row count is used as an allocation authorization. The deterministic
`test-data/orc-inspection-v1.orc` fixture is generated by
`cargo run -p prisena-orc --locked --features test-support --example generate_demo_orc -- <path>`;
the helper is test scaffolding, not a Generate capability.

The file's declared row count must be at most 9,007,199,254,740,991 so every
Stripe/Outline/Preview count remains an exact wire integer. Larger counts fail
capture with a contextual limit error, including otherwise valid zero-data
empty Struct files.

ORC rows use only the snapshot's checked synchronous reader. Open retains the
exact preflighted messages, measured tail framing and cached Arrow schema,
within the same combined Session retention account. A row-mapping refusal
leaves metadata inspectable with a contextual warning; it does not manufacture
null rows or invoke an unchecked fallback. Each Preview/Query scans the
Host-delivered descriptor afresh, in at most 64 KiB source-read quanta, with
Revision and Job fences. Preview retains incrementally: at most 100 rows,
1,024 columns, 4,096 characters per cell and the smaller of 2 MiB or the Job's
payload allowance. It stops requesting batches once retention is full.

The row policy separately bounds stored/decoded bytes to 32/64 MiB per Stream
and 128/128 MiB per Stripe, array/child values to 262,144, per-batch allocation
admission to 64 MiB, one string/binary value to 1 MiB, dictionary entries/bytes
to 65,536/16 MiB and aggregate persistent decoder/dictionary admission to
64 MiB. Scans use at most 1,024-row batches. Actual metadata narrows limits
where safe; Query reserves their conservative working bound before reader
construction and closes/drains producers before its final Revision fence.
The untightened bound is 884 MiB; tested tiny scalar/string/dictionary sources
reserve less than 64 MiB, while nested sources retain worst-case allowances.
These are component accounts, not RSS. The
[reader source guide](../third_party/orc-rust/README.prisena.md) gives the full
type/codec matrix and exact bounds: scalar, Unicode/binary, Decimal128,
Date32/nanosecond timestamps, Struct/List/Map and sparse Union; five codecs.
Ancient dates require explicit proleptic Gregorian evidence, wall-time
timestamps require a known writer timezone, and out-of-range/inexact values
fail explicitly. Index/Bloom extents remain separate from decoded evidence.

The shared OCF leaf also has an explicit `complete-records` path under
[ADR-0199](decisions/0199-admit-complete-ocf-records-through-a-neutral-guarded-path.md).
It validates the entire immutable body through the same checked reader, all
writer columns and actual EOF, under the named neutral acyclic/nullable family
and one current prior-admission control. `complete-native-deflate` separately
selects an exact audited backend/cohort; merely selecting Avro codecs grants no
Complete policy. Its source/artifact gates and finite profile are owned by
[the leaf guide](../crates/prisena-ocf/README.md). Success or owning failure must
outlive every retained raw Arrow alias; callbacks pay their own copies/domain
constructors/errors. A later official parser needs fresh admission. Current
Avro/native behavior stays on its existing path; Iceberg semantics/provider and
native table rows remain separate required work. Selected-source acceptance is
tracked in [the table plan](TABLE_FORMAT_PLUGIN_PLAN.md).

The Avro adapter retains the `prisena-avro` public surface, whose existing
framing/schema/checked-record implementation is shared through shell-free
`prisena-ocf` ([ADR-0196](decisions/0196-share-bounded-ocf-reader.md)). The neutral
module owns no source grant, Job/Session, format declaration or scheduling;
its default surface has JSON-only dependencies, with optional checked records
and the same five codec features. Avro selects every existing codec. Source
policy and per-caller Header/working admission remain explicit. It uses the
inventoried checked synchronous Arrow Avro 59.3.0 reader of
[ADR-0187](decisions/0187-adopt-an-inventoried-checked-avro-reader.md).
It accepts local OCF files only and publishes Overview, Header, Writer Schema,
Data Blocks and Data Block pages. Open captures the complete admitted Header,
writer-schema graph and Block framing/sync directory while seeking past stored
payload; its row counts are declared evidence, not decoded validity. Recursive
schemas stay inspectable but cannot supply rows. Unknown attributes and binary
Header values remain evidence. No remote source, Generator or frontend module
is added. The combined `format-development.json` selects both returning formats
beside Parquet; the default selection stays unchanged.

Open defaults cap delivered metadata/framing and retained storage at 64 MiB
each, Header at 4 MiB, metadata entries at 1,024, schema nodes at 4,096,
depth at 32, strings at 64 KiB, Blocks at 16,384, stored payload at 64 MiB
per Block, records at one million per Block and 100 million total. Session
retention and Document depth can narrow those limits. Arrow schema expansion
separately caps nodes at 4,096, depth at 32 and expanded metadata at 4 MiB,
with conservative 16× intermediate admission. Oversized or recursive row
mappings leave a metadata-only Session with a reason.

Complete row scans cap actual source bytes at 64 MiB and records at one million;
they fail rather than silently returning a prefix. Preview explicitly requests
a prefix and retains incrementally through the shared bounded Rows encoder.
Each Block caps stored/decoded bytes at 64 MiB, collection items at one million,
values at two million and individual values at 1 MiB. Accounted Arrow batch
storage is capped at 64 MiB across Blocks, with at most 1,024 rows per batch.
The null, Deflate, Snappy, Zstandard, Bzip2 and XZ codecs use checked output
and workspace limits. Header/sync fragmentation, first-error termination,
negative collection extents, Boolean/decimal/duration mappings and dense-Union
batch offsets are covered by the checked source tests. This selected contract
does not claim every Avro schema-resolution/logical-type semantic.

Query uses fresh delivered readers through SDK blocking producers, reserves
its conservative schema/codec/buffer/batch working allowance before reader
construction and drains every producer before the final Revision fence.
A small Query memory pool can refuse a nested source before I/O. Preview and
Block detail have bounded components under LiveRead admission, without a
Query-pool or aggregate RSS claim. Cancellation and source authority fence
source/CPU checkpoints and final publication. Retained pages perform no I/O.

`avro.schema` projects Header/type tables in 100-entry windows; exact writer
JSON uses canonical UTF-8 windows with distinct page IDs. `avro.blocks` pages
the captured directory and Outline, with Block ordinals as identities. A Block
page completes once through `avro.block-bytes` (`{block,detail:true}`), then
states **On disk** (actual count/length framing, stored payload and sync) and,
when compressed, **Decompressed** (measured decoded payload) independently.
Further windows use the shared 16 KiB byte protocol and minted requests;
no source offset, decoded length or record-byte mapping is invented. Decoding
failure leaves the stored evidence and a reason for unavailable decoded bytes.
Decoded views have no file-coordinate mapping and are not retained as a Session
cache. See the [leaf guide](../crates/prisena-avro/README.md) for exact limits
and deterministic fixtures.

## Combined ORC and Avro development selection

The native development launcher includes all declared plugins by default. To narrow
the selection to Parquet, ORC and Avro:

```sh
PRISENA_BUILD_CONFIG=build-configs/format-development.json bun run dev
```

Choose the format on Start. Their local development acceptance and current
limits are recorded in the [execution ledger](FORMAT_REINTRODUCTION_PLAN.md).

## Product scope authorization and local acceptance

On 2026-10-21 the owner authorized new local read-only ORC and Avro OCF
development plugins through the generic path
([ADR-0184](decisions/0184-reintroduce-orc-and-avro-through-generic-plugins.md)).
The [execution plan](FORMAT_REINTRODUCTION_PLAN.md) tracks their staged work.
ORC inspection, bounded Preview and guarded read-only Query are implemented
in its development selection. Row Index/Bloom Stream details and raw vectors
also use bounded generic pages. Avro OCF provides bounded Header, Writer
Schema and Data Block inspection, stored/decoded Bytes, Preview and Query.
The plan records completed local development acceptance, tested revisions and
remaining verification/release limits.
The default product remains Parquet.

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `format-development.json` | `parquet`, `orc` and `avro`, Query, Parquet Generate and `testControls`; combined local acceptance |

## Required reading before changing ORC or Avro

**ORC/Avro reintroduction:** ADR-0184 authorizes new local read-only
development plugins through the generic path. Read
`docs/FORMAT_REINTRODUCTION_PLAN.md` before working on them; its stages
distinguish planned scope from implemented and natively verified behavior.

## Required checked-reader source and harness gates

- **Checked readers:** ADR-0186 and ADR-0187 select inventoried snapshots of
`orc-rust` and `arrow-avro` through root Cargo patches. Preserve their complete
source inventories, exact patches and upstream manifests/licenses; run
`orc-source:check` / `avro-source:check` and each independent locked `checks/`
harness when changing their checked APIs or leaf handoffs. Only the admitted
synchronous paths have application authority; the source guides state limits.
