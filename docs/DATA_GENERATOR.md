# Offline test-data generator

> **Worker generation foundation implemented; product cutover pending.**
> [ADR-0146](decisions/0146-own-generation-publication-and-helpers-in-the-worker.md)
> moves each Generate Job, writer, helper process, staging tree, validation,
> publication claim and cleanup into the Default Format Worker. The host keeps
> picker-authorized output grants, Window presentation, one current published
> binding, Finder Reveal and ordinary Open. Issue #311 implements the common
> authority/Job/publication/result/binding path and a non-shipping lifecycle
> proof with all eight fake outputs and supervised fake ORC/Hudi helpers. Real
> format writers and resource closures, frontend transitions, native product
> acceptance and the application cutover remain pending. Existing behavior/test
> results below describe the host-composed baseline and remain dated evidence
> only.

Implemented baseline status: format-specific advanced controls are implemented under
[ADR-0089](decisions/0089-expose-format-native-generation-options.md). Advanced
physical-output, Browser Mock and complete core Open/Query checks pass with
the corrected Java resource cohort and ADR-0090's checked Avro repair.
Native Window interaction has partial coverage, including the focused native
ORC replacement pass recorded below. The 2026-09-04 interaction refinement selects one format and
shows its configuration directly; earlier multi-format UI and batch API
checks are recorded separately from acceptance of that refinement. This
remains part of the local macOS inspection prototype. The target preserves this
product behavior through ADR-0146's single Default Worker rather than the
archived per-format migration.
[ADR-0091](decisions/0091-add-an-offline-test-data-generator.md)
records the output authority and module decisions.
[ADR-0093](decisions/0093-use-a-bundled-native-orc-generator-writer.md)
replaces ORC generation with a separate bundled Apache C++ writer. Hudi retains
the Java writer; the native ORC replacement's verification is recorded below.
[ADR-0092](decisions/0092-show-a-generation-as-a-workbench-tab.md) turns the
sidebar into a four-step flow and shows each accepted generation as its own
Workbench Tab; that presentation is implemented behind the frontend gates and
awaits native Window acceptance.

## Use

Select **Data generator** in the far-left Activity Bar. The Primary Sidebar
shows the generation flow: four steps — Dataset, Tables, Format & settings,
Destination — one open at a time. Each step's header states what the step
currently says (for example `TPC-H · SF 0.01`, `8 of 8 tables`,
`Parquet · default settings`) and marks a step that needs attention; every
step stays reachable out of order because the defaults are all valid.
Choose one or more TPC-H tables and one output format, choose one of SF 0.001,
0.01, 0.1 or 1, then choose the current local Workspace directory or a separate
output folder. The launch row beneath the steps restates
`tables → format → outputs` and holds the one Generate.
The default scale is 0.01; all tables and Parquet are initially selected.

The output name creates one new child folder. Names are 1–80 ASCII letters,
digits, dots, underscores or hyphens, beginning with a letter or digit. A
collision fails without overwriting. A remote or absent Workspace requires the
independent local folder picker; that picker does not change the open Root.

One generation runs across the application at a time. The accepted attempt
opens a **generation Tab** in the active Pane, titled by the new folder's name
(ADR-0092). The Tab is an Account Grid page: its identity band names the
folder and destination and carries the Prepare → Generate → Finalize →
Published rail; its claims band states scale, tables, format and finished
outputs; a Progress account shows the current table/format, rows written and
finished-output count while the walk is on; the frozen writer configuration
is always shown. No percentage or ETA is calculated from an estimated
population. Cancel sits in the page's action bar and in the sidebar;
cancellation waits for writers and cleanup. Closing the Tab does not cancel
the generation. Closing the owning Window or normally quitting the application
cancels and drains the task.

Changing Activity keeps the draft and the job; existing Query/Open behavior
remains independent. While a job runs or after it completes, the sidebar
shows a pointer to its Tab (**Show generation**) with the phase, folder, and
finished-output count, plus Cancel or **New batch**. One job is one Tab:
showing a job that already has a Tab activates it.

All selected outputs publish together only after success. The Tab's
**Published outputs** account lists every exact generated target with its
rows, size and path and offers **Open** per target; **Reveal in Finder** is in
the page's action bar. Open uses the existing tracked native Open and creates
a normal independent File Tab. The current Root may refresh discovery;
existing Sessions remain bound to their own Revisions. A failed or canceled
batch stays in its Tab with an Outcome account and the failure in the page
boundary; nothing is published. The Tab holds its own copy of the bounded
snapshot, so a later batch never rewrites an older Tab; because the native
runtime retains one job per Window, an older Tab's Open controls are disabled
once a later batch starts and the page says so. A directory containing TPC-H
tables does not become a multi-table Query Context or a benchmark runner.

## Format-specific controls

Selecting a format immediately shows its configuration below the selector.
Only that format's controls are visible, without an Advanced reveal step.
Switching formats preserves each format's draft settings, and the selected
format can restore its own defaults. Each generation uses only the selected
format. The accepted attempt freezes its settings and shows them with
progress/results.

| Format | Available parameters |
| --- | --- |
| Parquet | Row Group rows; target Page KiB and rows; none/snappy/zstd/gzip; dictionary; none/chunk/page statistics; Offset Index; no/key/all-column Bloom Filter and FPP |
| ORC | none/zlib/snappy/zstd; target Stripe MiB; buffer KiB; Row Index stride (0 disables); no/key/all-column Bloom Filter and FPP |
| Avro OCF | Block KiB; null/deflate/snappy/zstandard |
| CSV | LF/CRLF; necessary/always quoting; UTF-8, comma and header remain fixed |
| Paimon | Target file MiB; native Parquet buffer MiB; -1 unaware or fixed bucket count; codec; none/counts/full Manifest column statistics |
| Iceberg / Delta | Data-file row limit and their own nested Parquet parameters |
| Hudi | SIMPLE/BLOOM write index; codec; Parquet Row Group MiB; Page KiB; maximum file MiB |

Parquet Page statistics include Column Index and require Offset Index. ORC
Bloom Filters require a nonzero Row Index stride. Hudi's Bloom is record-key
footer metadata used by its write index, not a Parquet column Bloom Filter or a
universal SQL index. Paimon's pinned writer does not emit embedded indexes;
ignored index properties are not offered as working controls. Its Manifest
column statistics are distinct from Parquet footer statistics.

Invalid numeric text stays editable and blocks generation. Native admission
also checks ranges, dependent settings and conservative structural bounds:
at most 8,192 projected Row Groups, 16,384 projected pages per column and 1,024
Parquet-backed table files per selected target. Increase sizes or reduce scale
when a layout exceeds that envelope. Page/Stripe/byte sizes are targets;
normal Open budgets still apply. Paimon configured per-bucket buffers together
are capped at 256 MiB.

## Default profiles

Each selected logical table produces one file or complete table target beneath
`<output>/<format>/`. Table targets may contain multiple physical data files.

| Format | Default profile |
| --- | --- |
| Parquet | SNAPPY, 65,536-row groups, 1,024 KiB/20,000-row page targets, dictionary and Page statistics/Offset Index enabled, Bloom disabled |
| ORC | ZLIB, 64 MiB Stripe target, 256 KiB buffer, Row Index stride 10,000, Bloom disabled |
| Avro OCF | 16 KiB blocks, null codec, native logical date/decimal representations |
| CSV | `csv-standard-v1`: UTF-8 header, standard quoting, CRLF, ISO dates and exact decimal text; Prisena exposes Utf8 columns |
| Paimon | Nonpartitioned append, bucket -1, ZSTD Parquet, 32 MiB file target, 16 MiB native Parquet buffer, full Manifest column statistics |
| Iceberg | v2 unpartitioned, 65,536 data rows per file, independent default Parquet settings, field IDs and one Snapshot; Open identifies exact metadata JSON |
| Delta Lake | Nonpartitioned, 65,536 data rows per file, independent default Parquet settings, initial metadata and completed append version |
| Hudi | COW v6/layout 1, nonpartitioned, SIMPLE index, uncompressed Parquet, 8 MiB Row Group/1,024 KiB Page/64 MiB file targets, no metadata table, one completed commit |

The generator preserves `tpchgen` 2.0.2's logical rows across all supported formats.
Dates remain calendar dates and decimals use exact scaled values rather than
floating-point conversion. The SF 0.001 inspection sample has 800 `partsupp`
rows with 700 distinct business-key pairs in the upstream generator; repeated
rows are preserved rather than normalized away. Selecting only some tables
can omit tables referenced by foreign keys. These are TPC-H-derived inspection
datasets, not a benchmark-conformance claim.

Logical input is deterministic for the pinned generator/profile and choices.
Table IDs, commit timestamps, physical files and compression bytes need not be
identical across generations. Scale factor is not an encoded disk-size promise.
The native generator's shared text pool is about 300 MiB, in addition to bounded
row/writer buffers; Hudi's Java child uses a 512 MiB heap limit. The ORC child
uses at most 8,192 input rows or about 8 MiB of text plus one bounded row per
batch, alongside the native library's configured Stripe/codec buffers. These are component costs,
not a hard total-process memory bound.

## Runtime and build

The application bundle includes an Apache ORC 2.3.1 C++ writer executable and
the separate Java runtime/helper required by Hudi. ORC-only generation requires
no Java runtime. Both use the shared bounded Rust child-process owner.
First use requires no network, installed Java, Maven, Spark, Docker or Python.
The exact resource layout, dependency checksums, notices and build preparation
are in [the Hudi runtime module](../tools/generator-runtime/README.md) and
[the native ORC module](../tools/orc-generator/README.md).

Native dev/build hooks prepare and verify resources before the existing icon
and frontend steps. A developer's first preparation needs Python 3.12+, CMake
3.25+, the native Xcode compiler and network
access for missing verified build inputs. Subsequent resource verification is
offline:

```sh
python3 scripts/prepare-orc-generator.py --verify
python3 scripts/prepare-generator-runtime.py --verify
```

Rust-only checks create empty resource directories when the generator runtimes
have not been prepared; they do not download or require Java or CMake. The native
`beforeBundleCommand` requires complete runtime verification, including when
`tauri bundle` is invoked separately, so that empty build directory cannot be
packaged as a working generator runtime.

An application bundle never falls back to a developer's source tree or helpers
on PATH. Only an unbundled debug executable can use the fixed build-resource paths.
The private helper receives a clean environment, owned temporary/home directory
and unusable PATH. It operates only on generated local data through fixed
writer entry points, not a shell, catalog or Connection.

The generation Tab is Tab state, not durable job history: its snapshot dies
with the Tab, and there is still no saved job list.

Advanced settings use private protocol 2 with a required `--protocol=2` marker
and exact schema/key/options header. The built helper and native binary must be
updated together; an old helper rejects the new invocation instead of ignoring
requested options.

## Verification and limits

The 2026-09-05 native ORC replacement (ADR-0093) passes 1,319 frontend tests
(7,246 assertions), the frontend production build, 711 locked Rust workspace
tests, rustfmt and all-target Clippy with warnings denied. The frontend run
uses a 30-second test timeout for Xcode's native icon compilation; the native
compiler and loopback fixture tests require execution outside the tool sandbox.
All five prepared-resource core cases pass: 64 default and 24 advanced targets,
plus eight ORC targets compared with eight Rust Parquet baselines without a
Java runtime configured, for 104 generated targets verified through Open and Query.
Real ORC SF1 cancellation drains after 16,384 writer-acknowledged rows; the
Hudi case drains after 8,192. Neither leaves published or partial output.

The independent Java readback harness launches the C++ ORC helper and the Hudi
Java helper with network activity denied. Its baseline preserves 16,387 exact
rows per format, and its 25 advanced physical/typed cases read 393,067 rows;
14 rejected protocol/header cases create no output. The ORC cases cover all
four codecs, Row Index disable/stride, selected Bloom columns/FPP, Stripe
targets and both 4/256 KiB plus non-power-of-two 5 KiB compression buffers.
The adapter sets the C++ memory block to the configured compression block so
every admitted KiB value satisfies the native library's divisibility rule.
Eight native resource-boundary tests and the existing 18 Java resource tests
pass, and both prepared resource inventories verify.

The rebuilt macOS debug bundle passes verification of its actual copied ORC
and Hudi resource inventories. Its native Window then generated all eight ORC
tables at SF 0.001 through an independent native directory picker, with ZLIB,
1 MiB Stripes, a 5 KiB compression buffer, 1,000-row indexes and all-column
Bloom. The completed generation Tab retained those settings and published
305 KiB. Opening `orders.orc` through the ORC file picker displayed 1,500 rows,
one Stripe, a 5 KiB compression block, ten Row Index streams and nine Bloom
streams. Native Query returned `COUNT(*) = 1500`, exact
`SUM(o_totalprice) = 151008904.55` and `MIN(o_orderdate) = 1992-01-01` in a new
immutable Run Tab. This is a focused ORC replacement smoke; the wider generation
Tab/manual matrix and distribution gates remain separate.

The 2026-09-04 flow-and-Tab presentation (ADR-0092) passes the frontend
type-check and production build and its focused tests: reducer and binding
coverage for opening, following, moving, splitting and closing a generation
Tab; static rendering of the four-step sidebar, the current-generation
pointer, and the Tab page in generating, completed, replaced, and failed
states; and the Workbench shell with a generation Tab active. Browser Mock
scenarios remain presentation evidence only, and no native Window acceptance
of the Tab lifecycle with a real generation is claimed yet.

Integration with the Quick Look `main` revision `1503547` on 2026-09-04 passes
1,305 frontend tests (7,147 assertions), 710 locked Rust workspace tests,
the frontend production build, rustfmt and all-target Clippy with warnings
denied. The three prepared-resource cases separately pass all 88 generated
targets / 176 Open/Query checks and real Hudi cancellation. A workspace check
with the prepared Java runtime temporarily absent also passes, while bundle
verification rejects the resulting empty directory; the full resources are
restored and verified afterward. These are automated integration checks and
do not change the native UI acceptance limits recorded below.

The 2026-09-04 single-format interaction passes 25 focused frontend tests with
206 assertions, TypeScript/production frontend build, native compilation and
macOS test-bundle packaging. The new bundle's actual copied runtime inventory
and hashes also verify. The browser backend was unavailable even after a
preview was queued, so this refinement has no new visual or native UI
acceptance claim yet. Its tests cover single-format request construction,
selected-only configuration rendering and existing draft/validation behavior.

Advanced configuration verification, 2026-09-03 to 2026-09-04, before the
single-format interaction refinement:

- The full frontend suite passes 1,024 tests with 5,867 assertions. The later
  frozen-configuration precision correction separately passes its rendering
  regression: accepted Bloom probabilities retain their significant digits.
  The 1440×920 / 1080×700 light/dark Browser Mock matrix passes selected-format
  controls, invalid drafts, dependent settings, per-format reset/retention,
  independent Iceberg/Delta settings and immutable completed configuration.
- Eight native physical-output tests inspect actual Row Groups, Pages,
  Column/Offset indexes, Bloom filters, codecs, Avro blocks, CSV bytes,
  Paimon buckets/buffers/Manifest statistics and exact table-file row splits.
  The complete generator suite passes 30 tests, including the native
  48-output round trip and lifecycle/admission checks.
- Default profiles generate all 64 table/format pairs; advanced profiles
  generate PARTSUPP, ORDERS and LINEITEM in all eight formats. All 88 outputs
  pass 176 normal core Open/Query checks below a Unicode/spaced parent,
  preserving exact counts, duplicate-key occurrences, samples, dates and
  decimal aggregates. This exercises the internal batch API; the current
  Activity submits one format per generation. Real Hudi SF1 cancellation
  passes after 8,192 writer-acknowledged rows with no remaining partial or
  published output.
- The corrected bundled Java cohort passes 24 physical/typed cases and 14
  pre-output rejection cases with network activity denied, fully reading
  391,064 rows. ORC Stripe/buffer/index/Bloom settings and Hudi
  Row Group/Page/file/index settings change the corresponding physical
  structures. All admitted Java codecs preserve records. Eighteen resource
  preparation contracts and pre-/post-shade class-provenance checks pass.
- This round exposed and repaired mixed ORC classes in the shaded Java helper,
  frozen FPP display rounding, and the checked Avro reader's sync-fragment and
  terminal-error handling defects. ADR-0090's exact source reconstruction and
  application-facing fragmentation/corruption/budget/terminal-error
  regressions pass under the root dependency lock.
- The final locked Rust workspace run passes 620 tests with zero failures.
  Six external/resource tests are ignored in the ordinary run; the three
  Generator cases were separately executed successfully as described above.
  Workspace all-target Clippy with warnings denied and rustfmt pass.
  The rebuilt debug application passes copy-aware verification of its actual
  runtime inventory and hashes. Its bundled helper is byte-identical to the
  tested Java cohort.

On 2026-09-04, before the single-format interaction refinement, the rebuilt
application under normal macOS LaunchServices completed a
native-picker-authorized current-Workspace generation of all 64
outputs (7.45 MiB). Its accepted configuration retained the requested Parquet
128-row Groups / 32-row Pages / key Bloom, ORC 1 MiB Stripes / 1,000-row index
stride / key Bloom, Avro 1 KiB Zstandard Blocks, and Hudi BLOOM / Snappy.
Generated Parquet ORDERS opened with 1,500 rows, 12 Row Groups and visible
Column Index, Offset Index and Bloom evidence. A normal COUNT Query produced
an independent Run with 1,500 rows. ORC ORDERS opened with 1,500 rows, 10 Row
Index streams and one Bloom stream.

Computer Use then explicitly reported that macOS was locked and required
manual unlock. ORC Query, Avro/Hudi native Open/Query, independent-directory
generation, collision handling, and native cancellation/close/quit remain
unaccepted in this UI round; their direct kernel evidence is separate.
The initially network-restricted application process could not be found by
native automation as a registered app and was stopped before UI interaction.
The normal LaunchServices UI run therefore makes no whole-application OS
network-isolation claim. The bundled Java writer's denied-network tests remain
valid independent evidence.

Fixed-profile baseline recorded on 2026-09-03, before the advanced controls:

- 1,016 frontend tests, production build, and the 1440×920 / 1080×700 light/dark
  Browser Mock matrix pass, including 64 results, eight-format opening, state
  retention, cancellation/failure, focus and maximize/restore.
- 605 locked Rust workspace tests pass with no failures; five external-resource
  tests remain ignored in the ordinary run. The generator's two ignored tests
  were separately executed: all 64 real outputs passed 128 normal Open/Query
  checks below a Unicode/spaced parent, and real Hudi SF1 cancellation passed
  after 8,192 writer-acknowledged rows with no published/partial output.
- Workspace all-target Clippy with warnings denied and rustfmt pass. The Hudi
  URI regression and the vendored snapshot's complete verification pass.
- 15 runtime-preparation contract tests pass. Both Java writers pass exact
  16,387-row typed round trips with cleared environment, owned temp/home,
  unusable PATH and network activity denied. Repeated Tauri-style resource
  copies and content/inventory verification pass.
- The debug `.app` builds and its actual bundled runtime passes copy-aware
  inventory/hash verification and helper startup. The app was launched with
  outbound IP denied and registered with macOS. Computer Use then reported the
  Mac locked. After unlocking, Welcome and the native folder picker were reached;
  the owner then stopped verification. No completed native generation/Window
  interaction acceptance is claimed for either version.

The meaningful generation gate is:

```sh
cargo test -p prisena-generator --locked
cargo test -p prisena-core --test generator_roundtrip --locked -- --ignored --nocapture
```

The resource-dependent integration tests use the internal batch API to
generate all 64 default table/format pairs plus 24 advanced targets, publish
below a parent containing spaces and Unicode, and use Prisena's real
Open/Query path to compare counts, keys, dates, decimals and selected rows.
The Hudi case exercises real Java cancellation. Two native ORC cases separately
verify eight ORC tables against Rust Parquet baselines with no Java runtime
configured, and real ORC cancellation/drain with no published or partial output.
These API checks do not establish acceptance of the single-format Activity.
They are ignored in ordinary clean-checkout tests because they require the
prepared native ORC and bundled Java resources. Browser Mock scenarios are presentation evidence only;
`?generatorScenario=failed` supplies an illustrative failure.

There is no saved job history, resumable generation, remote output, arbitrary
schema/seed/scale, new partition schemes, table updates/history scenarios or
mutation of existing opened tables.
Force termination may leave a hidden unpublished staging directory; normal
failure/cancellation attempts owned cleanup and reports cleanup failure.
Upstream writers use filesystem paths, so this is not a descriptor-confined
writer sandbox. Existing signing/notarization and remote-release limitations
remain unchanged.
