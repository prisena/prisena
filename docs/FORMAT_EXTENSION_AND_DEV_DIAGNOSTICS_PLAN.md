# Format extension and development diagnostics plan

The owner accepted this direction on 2026-11-19. The [decision map and its
child issues](https://github.com/prisena/prisena/issues/1052) define the work
packages, dependencies and acceptance criteria. This ledger records their
delivery and verification on `main`. It follows the [diagnosability and
plugin autonomy plan](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md).

## Review baseline

The review ran on macOS 27 at [01d6a9f8b](https://github.com/prisena/prisena/commit/01d6a9f8b3e3fdde82921953fe0ac9d3983a7e42).
It started with an empty Cargo `target/` and used the [authoring guide's
CSV example](PLUGIN_AUTHORING.md#follow-a-csv-open). The figures below are
historical measurements of that checkout. Native Workbench acceptance is a
separate step governed by [Local Acceptance](LOCAL_ACCEPTANCE.md).

| Check | Observation |
| --- | --- |
| Cold CSV Open, Schema and Preview through the CLI | Passed in 247 s. Cargo ran 379 crate compilations and `target/` reached 7.0 GB. |
| First CSV Host-path test | Took another 190 s. `target/` reached 13 GB. Cargo compiled the four table plugins, `deltalake-core` and `iceberg`. |
| DataFusion artifacts | Three builds across the Worker, CLI and test invocations. The CLI added Tokio `signal`. The test graph added `signal`, `process` and `parking_lot`, and enabled Parquet `encryption`. |
| Adapter rerun after touching the file | 5.5–7.6 s for the CLI or Host test. |
| Duplicate CSV header | `csvContractViolation` with subject `header`, an observed origin, cause text and three Worker Log records. |
| SQL syntax error or unknown column | Public diagnostic text from the typed producer. |
| Unknown table or write statement | `queryPlanningFailed` with subject `sql` and no explanation. |
| Invalid regular expression | `queryExecutionFailed` with subject `datafusion` and no explanation. |
| Invalid cast or division by zero | Fixed text. The Failure Origin pointed to the plugin guard's forwarding site. |
| CLI report | Operation results with no timings. |

Six shared locations have per-format lists or registration: the Worker
manifest, workspace leaf membership, build configs, frontend bundle checks,
Browser Mock recording and icon/token bindings. A new format also touched
eleven shared documents in the DuckDB change. The scoped gate rejects
manifest, declaration and generated-file changes. Adding a tenth plugin
requires 42 Worker selections under the full gate.

CSV, the smallest real plugin, has 1,046 lines of production adapter code,
1,082 lines in its leaf and 758 lines of Host tests. All nine plugins handwrite
Query guards and Session stores. Four use the SDK Open scope and one uses
the LiveRead scope. Host-level source-mutation rejection is missing for
Avro, ORC and DuckDB, and cancellation coverage is missing for Avro and ORC.

Around 55 of roughly 960 failure construction sites attached text. The
separate [cause ledger](../tools/failure-causes/baseline.tsv) contained 1,092
`legacy` discard sites, with 708 in table plugins. The four table plugins
span about 25,000–39,000 lines each including tests. The [C2a
audit](research/table-development-accounting-tiers-20261118.md) distinguishes
their per-allocation guarantees from process heap, footprint and thread use.

## Decisions

| Decision | Direction | Status |
| --- | --- | --- |
| D7 | Pilot a development-only Worker Memory Ceiling. Combine a Worker allocator hard limit, Host footprint watchdog and SDK soft checkpoints. Test Delta `delta.cdf.v1` before deciding whether to migrate other table profiles. | Accepted in [ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md) with [M0 measurements](research/worker-memory-m0-measurements-20261121.md). Retain all prepayment through M1 and M2. |
| D8 | Split the largest shared files. | Deferred in [#1016](https://github.com/prisena/prisena/issues/1016). |
| D9 | Admit bounded, labelled Unclassified Detail for eligible local development failures and panics. | Accepted in [ADR-0295](decisions/0295-admit-unclassified-local-development-diagnostics.md). O1 and O3 deliver it. |
| D10 | Carry first-party Development Notes on the diagnostic channel. Allow explicit stderr inheritance in the harness CLI. | Accepted in ADR-0295. O3 delivers it. |
| D11 | Add first-party public planning diagnostics for unknown tables and rejected statement types. | Accepted in ADR-0295 under the revisit clause of [ADR-0164](decisions/0164-preserve-bounded-operation-diagnostics.md). O1 delivers it. |
| D12 | Generate or derive per-format registration from declarations. Allow a format's leaf code in its own directory. | Tooling convention. E2a records the resulting workflow in Build and Plugins. |
| D13 | Generate the failure-code inventory and check product copy coverage. Use the existing string codes on the wire. | Tooling convention. O6 delivers it. |

## Delivery stages

Land one PR at a time in prerequisite order. Update the delivery row with
the scope and evidence from each PR. Split multi-plugin work by plugin.
Clear the merged branch and its disposable Cargo output before taking the
next branch from updated `main`.

| Stage | Issue and deliverable | Priority | Prerequisites | Status |
| --- | --- | --- | --- | --- |
| S0 | [#1053](https://github.com/prisena/prisena/issues/1053) Record ADR-0295, the plan and review baseline | P0 | — | Decision and baseline recorded here |
| E1 | [#1054](https://github.com/prisena/prisena/issues/1054) Isolate selected builds and unify engine features | P0 | — | [Verified on macOS arm64](#e1-build-isolation-verification) |
| E2a | [#1055](https://github.com/prisena/prisena/issues/1055) Generate or derive per-format registration | P1 | E1 | [Native Cargo registration](#e2a-native-cargo-registration) and [derived build selections](#e2a-derived-build-selections) verified |
| E4 | [#1056](https://github.com/prisena/prisena/issues/1056) Add common conformance by operation class | P1 | E1 | [Request data and preflight](#e4-conformance-request-data), [standalone-file revisions](#e4-standalone-file-revisions), [Open and file cancellation](#e4-open-and-standalone-liveread-cancellation), [directory cancellation and Session ownership](#e4-directory-cancellation-and-session-ownership), [held member revisions and row windows](#e4-held-member-revisions-and-row-windows), [seeded file fixtures and cold matrix timings](#e4-seeded-file-fixtures), and [named exceptions](#e4-named-conformance-exceptions) verified |
| E2b | [#1057](https://github.com/prisena/prisena/issues/1057) Move Browser Mock recording to plugins and provide a default recorder | P1 | E2a, E4 | [Generated registration and CSV recording](#e2b-csv-recording-registration), [Avro recording](#e2b-avro-recording), [ORC recording](#e2b-orc-recording), [Parquet recording](#e2b-parquet-recording), [DuckDB recording](#e2b-duckdb-recording), [Paimon recording](#e2b-paimon-recording), [Hudi recording](#e2b-hudi-recording), [Iceberg recording](#e2b-iceberg-recording), [Delta recording](#e2b-delta-recording) and the [Driver-based recorder](#e2b-driver-based-recording) verified |
| E3a | [#1058](https://github.com/prisena/prisena/issues/1058) Establish the SDK single-file defaults with CSV | P1 | E1 | [CSV and the single-file SDK path](#e3a-single-file-sdk-defaults) |
| E3b | [#1059](https://github.com/prisena/prisena/issues/1059) Adopt defaults in Avro and ORC, and applicable parts in Parquet and DuckDB | P1 | E3a | [Avro](FORMAT_REINTRODUCTION_PLAN.md#avro-sdk-defaults), [ORC](FORMAT_REINTRODUCTION_PLAN.md#orc-sdk-defaults), [Parquet](#e3b-parquet-sdk-defaults) and [DuckDB](DUCKDB_PLUGIN_PLAN.md#e3b-session-and-result-defaults) |
| E2c | [#1060](https://github.com/prisena/prisena/issues/1060) Add `bun run plugin:new` | P1 | E2a, E2b, E3a | [Scaffold and verification](#e2c-plugin-scaffold) |
| E2d | [#1061](https://github.com/prisena/prisena/issues/1061) Add the Extension Probe and gate for new plugins | P1 | E2c | [Extension Probe verified](#e2d-extension-probe) |
| O1 | [#1062](https://github.com/prisena/prisena/issues/1062) Preserve eligible cause text and classify common planning failures | P0 | S0 | [Public planning diagnostics](#o1-public-planning-diagnostics) and [local Unclassified Detail](#o1-local-unclassified-query-detail) verified |
| O2 | [#1063](https://github.com/prisena/prisena/issues/1063) Move Query Failure Origin to the engine mapping site | P0 | — | [Verified on macOS arm64](#o2-query-failure-origin-verification) |
| O3 | [#1064](https://github.com/prisena/prisena/issues/1064) Add panic messages, Development Notes and CLI stderr inheritance | P1 | S0, O1 | [CLI stderr inheritance](#o3-cli-worker-stderr) and [confined and native Workbench diagnostics](#o3-development-notes-and-panic-messages) verified |
| O4 | [#1065](https://github.com/prisena/prisena/issues/1065) Report CLI operation times and stages | P1 | — | [CLI step timing verified](#o4-cli-step-timing) |
| O5 | [#1066](https://github.com/prisena/prisena/issues/1066) Retire `legacy` discard sites in batches | P2 | O1 | [Regional ceilings and CSV](#o5-regional-ceilings-and-csv), [Avro](FORMAT_REINTRODUCTION_PLAN.md#avro-legacy-cause-reductions), [Parquet](#o5-parquet-cause-reductions), [DuckDB](DUCKDB_PLUGIN_PLAN.md#duckdb-legacy-cause-reductions), [SDK](#o5-sdk-cause-reductions), [shared Worker](#o5-shared-worker-cause-reductions), [Host](#o5-host-cause-reductions), [runtime](#o5-runtime-cause-reductions), [Delta](TABLE_FORMAT_PLUGIN_PLAN.md#delta-legacy-cause-reductions), [Hudi](HUDI_PLUGIN_PLAN.md#hudi-legacy-cause-reductions), [Iceberg](TABLE_FORMAT_PLUGIN_PLAN.md#iceberg-legacy-cause-reductions) and [Paimon and completion](PAIMON_PLUGIN_PLAN.md#paimon-legacy-cause-reductions) |
| O6 | [#1067](https://github.com/prisena/prisena/issues/1067) Generate a failure-code inventory and check product copy | P1 | — | [Generated inventory and drift gate](#o6-failure-code-inventory) and [default product copy](#o6-default-product-failure-copy) |
| M0 | [#1068](https://github.com/prisena/prisena/issues/1068) Measure process memory and write ADR-0296 | P2 | — | Measurements recorded. [ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md) accepted by the owner on 2026-11-22 for the Delta development trial. |
| M1 | [#1069](https://github.com/prisena/prisena/issues/1069) Add the hard limit, Host watchdog and `workerMemoryLimit` failure | P2 | M0 | [Verified epoch hard limit and footprint supervision](#m1-delta-development-worker-memory-ceiling) in the explicit Delta development selection |
| M2 | [#1070](https://github.com/prisena/prisena/issues/1070) Add the SDK soft checkpoint | P2 | M1 | [Verified cooperative refusal and Session recovery](#m2-cooperative-worker-memory-checkpoints) |
| M3 | [#1071](https://github.com/prisena/prisena/issues/1071) Pilot the ceiling on Delta `delta.cdf.v1` | P2 | M1, M2 | [Go for the named Delta CDF profile](TABLE_FORMAT_PLUGIN_PLAN.md#delta-cdf-worker-memory-pilot) |
| M4 | [#1072](https://github.com/prisena/prisena/issues/1072) Migrate eligible table profiles one plugin at a time | P3 | M3 go decision | [Completed at the first no-go](#m4-measured-outcomes). Delta Actions, Preview and Query passed. Paimon retained projections stopped the rollout. |
| K1 | [#1073](https://github.com/prisena/prisena/issues/1073) Move acceptance ledgers to format guides and generate the format list | P2 | E2a | [Catalog, evidence routes and documentation gate](#k1-format-guides-and-documentation-checks) |


## O6 failure-code inventory

The Rust scanner generates the code inventory and TypeScript default product
list. It follows recognized failure constructors, scoped forwarding functions,
known typed label producers and static Rust expressions. It reports unresolved
code and subject expressions separately. The application uses the existing
string failure fields.

The gate resolves 340 codes, 210 in the default product, and reports 110
unresolved constructions, including dynamic Subject values. A disposable Parquet producer with
`invalidArgumentz` caused both generated files to fail the drift check.
The same run reported its one-edit distance from `invalidArguments`.
Reverting the probe restored the passing check.
[Generated inventory](../schemas/failure-codes.json)

## O6 default product failure copy

All 210 generated default product codes have English copy. The shared
catalog covers 205 codes and the Parquet catalog covers five. A disposable
Parquet failure code added to the generated list without a message fails
the coverage and headline tests. Restoring the fixture restores both
checks. The Workbench displays the native Code, Subject and Origin in
Failure details, including a Host epoch refusal classified as Worker loss
for Run recovery. Format Workers shows the corresponding actionable copy
beside the original startup Code and Subject.
[Product copy coverage](../tests/failure-copy-coverage.test.ts)

The default Browser Mock rendered its recorded Open failure in isolated
Chrome in light and dark modes. At 400×270, the existing Hide Panel action
made the failure available and scrolling brought the original details into
view. A browser-only synthetic Open timeout exercised a new catalog
sentence and displayed its supplied Code, Subject and Origin. The existing
Browser Mock startup scenarios showed both a missing Worker artifact and a
Worker protocol failure beside their original Code and Subject.


## Measures

| Measure | Review baseline | Target |
| --- | --- | --- |
| Handwritten shared changes for one new format | Six kinds of registration/build changes plus shared docs | Zero. The Extension Probe checks generated outputs and permits the resolved lockfile update. |
| First Open from a scaffold | No scaffold | Three commands from a clean checkout. |
| CSV production adapter | 1,046 lines | At most 600 lines. Preserve Browser Mock payload bytes for CSV, Avro and ORC apart from timing fields. |
| Cold CSV guide command | 247 s and 7.0 GB | One engine build across the Worker, CLI and Host test. E1 records the new time, size and crate counts. |
| First CSV Host test | 190 s extra and four table plugins compiled | No table plugin compilation or engine rebuild. |
| New plugin's first gate | 42 selections at ten plugins | At most five selections. |
| Common mutation and cancellation checks | Gaps in Avro, ORC and DuckDB | Nine plugins covered by operation class. Give each exception a name and reason. |
| `legacy` causes | 1,092 | Roughly 700 table-format sites after the second batch, then zero. Use `classification`, `cancellation` and `funded-static` for permitted discards. |
| Query and panic evidence | Missing common planning/execution causes, forwarded Origin and location-only panic | First-party planning messages in every selection. Correctly attributed failures and labelled engine/panic text in eligible CLI and Workbench development runs. |
| Worker development output | No Notes or inherited stderr | Development Notes in CLI and Workbench, explicit stderr inheritance in the CLI, per-operation and stage timings in the CLI. |
| Failure-code copy | About 230 code literals overall, six codes with UI copy | 100% coverage of the inventory for the default product selection, with a drift check. |
| Table resource limits | Per-allocation prepayment | Measured limits in ADR-0296 and a recorded go or no-go on the Delta pilot. Keep strict accounting when the pilot fails its criteria. |
| Contract documentation | About 4,330 lines in Plugins and 5,110 in Architecture | At most 2,000 and 3,500 lines respectively. A new format requires zero changes to shared handwritten documentation. |

### M4 measured outcomes

The first no-go stops the ordered rollout under
[ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md#m3-go-or-no-go).
The named Delta development selection keeps its accepted 64 MiB Rust
request limit, 48 MiB checkpoint and 96 MiB footprint trigger at a
requested 2 ms sample interval.

| Format | Outcome | Measured adapter lines and ownership |
| --- | --- | --- |
| Delta | Go for [CDF](TABLE_FORMAT_PLUGIN_PLAN.md#delta-cdf-worker-memory-pilot), [Actions](TABLE_FORMAT_PLUGIN_PLAN.md#delta-retained-actions-memory-trial), [Preview](TABLE_FORMAT_PLUGIN_PLAN.md#delta-preview-memory-trial) and [Query](TABLE_FORMAT_PLUGIN_PLAN.md#delta-query-memory-trial) | M4 edited files go from 3,788 to 3,771 lines. The original encoded owners, source and retained Run payments keep their separate lifetimes. |
| Paimon | [No-go for retained projections](PAIMON_PLUGIN_PLAN.md#paimon-retained-projection-memory-audit) | 3,964 lines before and after in the two adapter files on this path. Four active projections hold zero payload-ledger reservations. The ordinary Paimon paths keep the existing bounds and ownership. |
| Hudi | Ordered trial canceled at the Paimon stop | Retained projections, Preview and Query keep their existing accounting and evidence. [Hudi plan](HUDI_PLUGIN_PLAN.md) |
| Iceberg | Ordered trial canceled at the Paimon stop | Retained projections, Preview and Query keep their existing accounting and evidence. [Table format plan](TABLE_FORMAT_PLUGIN_PLAN.md) |

The stop cancels the eight later operation families, [#1203](https://github.com/prisena/prisena/issues/1203)
through [#1210](https://github.com/prisena/prisena/issues/1210) after
the [#1202 audit](https://github.com/prisena/prisena/issues/1202).

## E1 build isolation verification

[PR #1075](https://github.com/prisena/prisena/pull/1075) compares the
implementation at `db29f248a` with `e52676d70`. The cold run used macOS
27.0.1 arm64, Rust 1.98.1 and Bun 1.4.2. Cargo used the locked dependency
cache and an initially empty `CARGO_TARGET_DIR` for the [authoring guide
command](PLUGIN_AUTHORING.md#follow-a-csv-open). The test reused that same
directory. Disk values below use `du -sk` converted to GiB.

| Command | Review baseline | E1 | Target after command | Cargo compile units |
| --- | --- | --- | --- | --- |
| CSV Open, Schema and Preview through the CLI | 247 s, 7.0 GB as reported, 379 compile units | 149.55 s | 4.95 GiB | 310 for the Worker and 16 for the CLI |
| First selected CSV Host-path test | 190 s extra, 13 GB as reported | 14.67 s | 5.65 GiB | 5 |

The Worker compiled 31 DataFusion units. The CLI and Host test reused all
of them. All three Cargo logs were free of Delta, Hudi, Iceberg, Paimon and
their table engines. The real CLI returned a successful three-step report.
The first Host-path check ran this existing case.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query,test-support csv_open_returns_a_validated_document_with_its_revision
```

The production graph comparison covered the 38 Worker selections. The
changes were Tokio `signal` and its `signal-hook-registry` and `errno`
edges or features. The lockfile removed two obsolete direct leaf edges
from `prisena-default-worker`. Cargo kept the locked package versions.
The documented CSV selection includes Parquet. Its Worker and CLI graphs
and the standalone CSV Host test resolve identical engine features.
Adding an unconditional Hudi dev dependency to a disposable checkout
made the Worker gate refuse the first unselected Hudi leaf before running
tests. Selecting Hudi tests without `test-support` stopped compilation with
the explicit missing-feature error. The CSV Host test also passed with `plugin-csv,query`
alone.

The paired CSV development artifacts passed eight shared confined Worker
tests, two CSV confined tests and two native harness CLI tests. The CLI
checks covered SIGINT cancellation, deadline, Worker loss and reap.

The full Worker gate passed all 38 test and Clippy selections. The test
passes totalled 3,619 across those selections. For each selection we
compared the sorted test names from `--list --format terse` and its
`--ignored` subset against the baseline binary. All names and ignored
registrations matched. The table gives total registrations and the subset
marked ignored in both revisions.

| Plugin | Plugin only | With Query | With Generate | With both |
| --- | --- | --- | --- | --- |
| Avro | 66 / 10 | 67 / 10 | 66 / 10 | 67 / 10 |
| CSV | 69 / 10 | 70 / 10 | 69 / 10 | 70 / 10 |
| Delta | 105 / 14 | 117 / 15 | 105 / 14 | 117 / 15 |
| DuckDB | 64 / 10 | 70 / 10 | 64 / 10 | 70 / 10 |
| Hudi | 92 / 13 | 94 / 13 | 92 / 13 | 94 / 13 |
| Iceberg | 108 / 14 | 142 / 15 | 108 / 14 | 142 / 15 |
| ORC | 60 / 10 | 60 / 10 | 60 / 10 | 60 / 10 |
| Paimon | 72 / 10 | 116 / 11 | 72 / 10 | 116 / 11 |
| Parquet | 71 / 9 | 146 / 18 | 71 / 9 | 146 / 18 |

The all-plugin Query and Generate test target held 472 registrations, 40
ignored. Adding Query test controls and Developer Detail gave 482 with 49
ignored. The workspace's default lifecycle test target held 67 with 8
ignored. The two compositions and the default target also matched by name.

The locked workspace run passed 3,542 tests and all-target Clippy with
warnings denied. Rust formatting, the Host graph, plugin registration,
wire and failure-cause gates passed. The frontend build and 2,533 Bun
tests passed on the same macOS host.

## E2a native Cargo registration

The generator derives Worker features, optional native dependencies, weak
Generate and test-support forwarding, and the test-only support guard. The
current manifests parse to the same Cargo data as `e539144c`. The tracked
lockfile matches that revision byte for byte. Repeated generation produced
zero changes. [PR #1104](https://github.com/prisena/prisena/pull/1104)

A disposable Open-only plugin and its `leaf/` crate were added to a copy of
`70647c143`. The generator registered them, and Cargo admitted the first
plugin-owned leaf as a workspace member. The resolved lockfile added the
two packages and the Worker's dependency edge. Every other changed shared
file came from the generator. The corresponding locked Worker build
described only `e2a-probe`, with Build Identity `42fbf5e6a9375ecf`. Its test
build selected without `test-support` produced the generated diagnostic.
The marker validation at `dda80078a` rendered those same inputs unchanged.

All 38 Worker test and Clippy selections passed. The full Worker gate
recorded 5,363 test passes including isolated crates. The frontend build,
22 frontend profiles, 2,540 Bun tests and the 18-output generator check
passed. The frontend profile count records the baseline for the next E2a
slice.

## E2a derived build selections

The frontend audit derives 33 profiles from the declared plugins, the
named configuration files and the default renderer variants. Comparing
plugin set, Query, Generate, configuration path mode and React profiling
at `d611bc51` accounted for all 22 previous checks. The established solo
selectors retain their Query modes, and file-backed names have their own
prefix. The generated all-formats development profile has the same JSON
data as its previous hand-written version.
[PR #1105](https://github.com/prisena/prisena/pull/1105)

On macOS arm64, `worker:build --plugins csv` produced a Worker whose
description listed only CSV. With `PRISENA_BUILD_CONFIG` pointing to an
absent file, the plugin CLI used `--plugins parquet,csv` to run Open,
Preview and Query. The checked result for `SELECT COUNT(*) AS n FROM data`
was 2. The named app selection still supplies sidecar builds. CSV's two
catalog strings appeared on the Start page in the Browser Mock and the
bundle audit confirmed that other selections omit its catalog module.

At `0db2e6c81`, the paired Build Identity was `42fbf5e6a9375ecf`. All
38 Worker test and Clippy selections, the frontend build, 33 bundle
profiles, 2,537 Bun tests and the 19-output generator check passed.

## E4 conformance request data

At `ac2562fb1`, every compiled callable operation has a request recipe in
its driver. The harness checks all compiled catalogs before opening a
fixture. Static payloads and the encoded Query inputs are checked against
their declared bounds. Session-derived requests are resolved from the
owning Session or Open document and checked before dispatch. Format-specific
checks still open the companion sources they need. The shared runner's
companion-source acquisition and additional properties follow in E4.
[PR #1106](https://github.com/prisena/prisena/pull/1106)

The combined nine-plugin conformance run passed five tests and left the
confined Hudi test for its paired Worker. Negative tests refused a missing
request and a Query whose SQL fit its text length but whose encoded input
exceeded the operation's byte limit. The CSV/Parquet and ORC/Avro selections
also passed their focused conformance runs.

All 38 Worker test and Clippy selections passed, with 5,439 test passes
including isolated crates. The matrix took 1,992.35 seconds on macOS arm64
after the focused reader selections and combined conformance had warmed
the target. The preceding E2a matrix took about 2,340 seconds after the
temporary Worker and CLI builds. Both runs used ten Cargo build jobs and
disabled incremental compilation and debug symbols.

Five paired confined checks also passed. Delta and Iceberg exercised
ordinary rows, SQL, held footers, revision refusal and reaping. Hudi
exercised the held footer and same-Session recovery. The Paimon and DuckDB
checks exercised their local failure boundaries. Each named development
Worker had Build Identity `42fbf5e6a9375ecf`. The Delta and Iceberg tests
verified the SHA-256 of their immutable Worker copies.

## E4 standalone-file revisions

At `20a2b6aa4`, the shared Host checks replayed the fifteen LiveRead and
Query cases across CSV, Parquet, Avro, ORC and DuckDB in Query-enabled
selections. Each case used its own Session and copy for each scenario. An
in-place change of the opened inode returned `sourceChanged`. After
rename-over, a successful read had to match the original evidence, including
the Arrow schema and rows where applicable. A refusal carried no result
rows. The runner substituted ORC's companion fixture where available and
used a byte sentinel for drivers without one.
[PR #1107](https://github.com/prisena/prisena/pull/1107)

ORC's Stream Detail used its actual index fixture through the same
companion-file selection in both test paths. The deliberate CSV replay
adapter returned the Preview it captured before the change. The shared
assertion caught that successful stale read. The focused CSV/Parquet
selection passed seven tests and the Avro/ORC/DuckDB selection passed six.

At `2728a9303`, both Delta fixture-export checks passed and all 38 Worker
test and strict Clippy selections passed, with 5,483 test passes across
71 test processes. The matrix took 1,034.33 seconds using the target warmed
by the earlier partial run. E4 remains in progress.

## E4 Open and standalone LiveRead cancellation

The shared Host harness pauses each compiled adapter's Open once it has
produced a private Session, cancels the running Job over the Job channel,
and waits for the actual adapter release of that Session before reopening
the source with one available slot. The canceled Open leaves no Host
Session or result. Each standalone-file LiveRead case pauses before its
native read, waits for the actual Job cancellation token, and returns the
native callback's outcome to the Worker. The canceled Job has no result
and the same Session still serves the original case. Both checks verify
token delivery on the test thread.

At `8eb89b9b`, the combined conformance run exercised nine Opens and ten
standalone LiveReads. Eight focused tests passed. All 38 Worker test and
strict Clippy selections passed, with 5,521 test passes across 71 test
processes. The matrix took 1,999.09 seconds using the target warmed by the
combined conformance run. The held-base-file footer smoke passed with the
Worker built from `build-configs/hudi-development.json` at the same source.
[PR #1109](https://github.com/prisena/prisena/pull/1109)

## E4 directory cancellation and Session ownership

The compiled LiveRead cases for Delta, Iceberg, Hudi and Paimon now use
the same cancellation test as standalone files. Delta and Iceberg provide
the ordinary table fixture for their row and footer cases, keeping each
fixture alive through Session release and checking its descriptor drain.
Hudi's footer assertion uses the Session opened from its primary fixture.

The shared harness tries each Session-bound request from a different
Window and after the owning Window has released the handle. Both refuse
with `ownerMismatch` before dispatch. For Open, a frozen policy with a
single Session slot checks `workerSessionLimit` on the second request and
a successful reopen after adapter release.

At `67c8fa85`, the combined nine-format selection passed ten focused
tests. It exercised 18 LiveReads, including eight directory cases, and
checked ownership for 57 Session-bound operations. The four paired
development Workers passed their confined probes. Delta and Iceberg ran
the ordinary rows, SQL, held footer, Revision and reaping checks. Hudi
ran the held-footer check. Paimon ran rows, required-data refusal and
same-process recovery. [PR #1110](https://github.com/prisena/prisena/pull/1110)

All 38 Worker test and strict Clippy selections passed, with 5,597 test
passes across 71 test processes. The matrix took 1,553.20 seconds on the
target warmed by the combined run and the four paired development builds.

## E4 held member revisions and row windows

The harness applies the source revision checks to each of the eight
directory LiveRead and four Query cases. A fresh disposable table and
Session are used for each check. The first expects `sourceChanged` after
the held inode changes. The second accepts only identical evidence or a
refusal without result rows after a different inode is renamed over the
member. The replacement is a valid Parquet file with the same schema
and fewer rows. Paimon resolves the held footer member from the first
active file's typed detail page.

The nine Rows cases use their typed request data and the independent
fixture population, including the ordinary Delta and Iceberg companions.
They check a limit of one, offset echoes, Arrow and header row counts,
and empty windows at and past the fixture's end. Each reported total
agrees with the fixture. DuckDB's case also requires an exact total when
the scan reaches the end.

At `88a65469`, twelve focused tests passed in the combined nine-format
selection. The paired development Workers for Delta, Iceberg, Hudi
and Paimon passed their existing confined rows, footer or recovery
probes. The tracked fixtures and Cargo lockfile were unchanged.
[PR #1111](https://github.com/prisena/prisena/pull/1111)

All 38 Worker test and strict Clippy selections passed, with 5,673 test
passes across 71 test processes. The matrix took 1,561.61 seconds on the
target warmed by the combined conformance run and the four paired
development builds.

## E4 seeded file fixtures

The Host harness applies 256 deterministic append, bit-flip, truncation
and range changes to each standalone fixture and companion. A mutant
that opens successfully runs every compiled retained projection,
LiveRead and Query on the attached Session. Requests that need retained
identifiers use their original successful case before replay. The runner
observes native Session release after settling the Jobs. A final good Open
must reuse the single Session slot. A watchdog reaps the isolated test
process on timeout, and a panic hook observes Rust panics in that process.

No plugin waives an applicable shared check. The operation declarations
identify the mutation boundaries. A `Directory` target is a table recipe
and uses held-member revisions. `Control` is recognition before Open.
`Generation` has an output destination and does not read the fixture.
Their existing conformance checks remain.

At `22fcbf31e`, both combined nine-plugin selections passed 256 seeds for
each of the six standalone fixtures. Every accepted Open exercised the
listed number of Session operations. [PR #1112](https://github.com/prisena/prisena/pull/1112)

| Fixture | Accepted Opens out of 256 | Session operations per accepted Open |
| --- | ---: | ---: |
| `avro-demo-v1.avro` | 40 | 5 |
| `csv-standard-v1.csv` | 84 | 3 |
| `duckdb-metadata-small.duckdb` | 234 | 3 |
| `orc-index-v1.orc` | 52 | 8 |
| `orc-inspection-v1.orc` | 8 | 8 |
| `prisena-demo.parquet` | 121 | 9 |

The full `bun run default-worker:check` passed all 38 selections before
E4 and with the complete mutation corpus. The macOS arm64 runs used
Rust 1.98.1, empty targets, ten Cargo build jobs, and disabled debug
symbols and incremental compilation. Wall time includes compilation,
linking, tests and Clippy. Each run had 71 test processes.

| Source | Tests passed | Test process seconds, summed | Wall seconds |
| --- | ---: | ---: | ---: |
| `3efddcadd` (before E4) | 5,363 | 128.20 | 2,217.45 |
| `22fcbf31e` (through seeded mutations) | 5,711 | 638.97 | 2,997.06 |

At the same candidate source, the paired Delta, Iceberg, Hudi, and Paimon
development Workers passed the existing confined rows or footer probes.
Delta and Iceberg checked the SHA-256 of their Worker copies. A local
watchdog probe paused the test child mid-seed and verified that the parent
reported the seed, reaped the child, and removed its fixtures.

## E4 named conformance exceptions

The seven shared check types accept an explicit plugin exception with a
reason. Preflight requires a valid fixture request for every callable
operation and rejects missing explanations and duplicate exception entries.
Open and LiveRead cancellation have separate test entry points. All nine
repository drivers run every applicable shared property.
[PR #1114](https://github.com/prisena/prisena/pull/1114)

At `691e8080d`, all 38 Worker test and strict Clippy selections passed on
macOS arm64, with 5,861 test passes across 71 test processes. The synthetic
cases covered check selection, blank and duplicate reasons, and request
preflight with an exception. The earlier cold timing comparison records the
same default seeded corpus.

The paired Delta, Iceberg, Hudi and Paimon confined probes passed again at
`691e8080d` with the Range Channel runtime from #1113. Delta and Iceberg
checked the hashes of their paired Worker copies.

The initial cold run at `39ef3f9f3` recorded one
`deltaSourceValidationFailed` in the existing Delta evolved-nullable-fields
test. The case passed 92 focused replays and three reduced combined runs.
The full rerun on `691e8080d` passed the case. The cause remains undetermined.

## E2b CSV recording registration

The generated Host test registry discovers an optional recording entry in
each plugin's Host tests. The ignored recorder dispatches these entries for
the compiled plugins. CSV's entry runs the existing recording on the CSV
fixture through the shared helper. [PR #1116](https://github.com/prisena/prisena/pull/1116)

The fresh `f127d20ad` baseline and `6bcf3131d` candidate both recorded with
the CSV development selection.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query,test-support record_browser_mock_payloads -- --ignored
```

Nine files matched byte for byte, including both Results frames, both
envelopes, the metrics-off evidence, the Open, the projection, the Rows
window and the index. The collected Query evidence kept its 15,726-byte
size. Its differences were confined to four durations and four timestamps
in the executed plan text, eight timing observations and six timing
summaries, including their rendered timing strings. The WebView's decoder
read the fresh frame and evidence.

At `6bcf3131d`, all 38 Worker test and strict Clippy selections passed,
with 5,861 test passes across 71 test processes. With the freshly captured
CSV responses in place, the Bun suite passed 2,537 tests. That includes
wire validation, document icons and the recorded-document checks. The
frontend build confirmed that its output carries no Browser Mock recording.

## E2b Avro recording

Avro’s Host tests own its recorder. It uses the same fixture and Query and
records window zero for the stored and decoded views of blocks zero and one.
[PR #1118](https://github.com/prisena/prisena/pull/1118)

The fresh `a9a2d0ab5` baseline and `a4e477755` candidate used
the same Avro selection.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-avro,query,test-support record_browser_mock_payloads -- --ignored
```

Twenty of 21 files matched byte for byte. The 20,142-byte collected Query
evidence changed only in elapsed compute, start timestamp and end timestamp
in the executed plan, three observations and three summaries. Both Results
frames, envelopes, the metrics-off evidence, the Open, projections, Rows
window and index matched. The WebView's decoder read the fresh Query.

At `a4e477755`, all 38 Worker test and strict Clippy selections passed
with 5,861 test passes across 71 processes. With the fresh Avro results in
place, the Bun suite passed all 2,537 tests. The frontend build passed the
recording exclusion check.

## E2b ORC recording

ORC's Host tests own its recorder for the index fixture. The bounded
crawl still follows the two extra Stream pages and their live byte windows
on Stripe zero. [PR #1119](https://github.com/prisena/prisena/pull/1119)

The fresh `3d0a44d13` baseline and `549afe31f` candidate each recorded 34
projections and one Rows window under the same ORC selection.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-orc,query,test-support record_browser_mock_payloads -- --ignored
```

Forty-one of 43 files matched byte for byte. The collected Query evidence
changed only in elapsed compute and start and end timestamps in the
executed plan, three observations and three summaries. The plan's
`originalBytes` and `capturedBytes` moved from 346 to 345. The collected
segment and its envelope's `evidenceSegment.bytes` moved from 9,146 to
9,141. The WebView's decoder read the fresh Query.

At `549afe31f`, all 39 Worker test and strict Clippy selections passed,
with 6,023 test passes across 72 processes. All 2,539 Bun tests passed
with the fresh ORC results in place. The frontend build passed the
recording exclusion check.

## E2b Parquet recording

Parquet's Host tests own the ordinary recorder, Quick Look requests,
Query outcomes and paired-Worker failed Open. The generated recorder
entry selects Parquet's failed-Open-only workflow ahead of other recorders.
[PR #1121](https://github.com/prisena/prisena/pull/1121)

The original recorder minted a new opaque Host Job ID for each partial
Query event. The recorder now writes the actual Worker Job ID from the
result envelope. The Workbench still fetches and acknowledges the result
using the issued Host handle. The comparison applied this identity fix
to the `616539626` control and recorded it before moving the dispatch.
Both the control and `11ecb3092` recorded 59 projections and 27 Rows
windows under the same selection.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,query,test-support record_browser_mock_payloads -- --ignored
```

Ninety-five of 100 files matched byte for byte, including all Results,
the metrics-off run, and the partial Query terminal event.

| Recording | Observed differences |
| --- | --- |
| Collected Query | Executed plan timings, elapsed observations and summaries. Plan text size moved from 52,255 to 52,263. The evidence and its envelope count moved from 360,638 to 360,666 |
| Partial Query | Executed plan timings, elapsed observations and summaries. Plan text size moved from 48,635 to 48,641. The evidence and its envelope count moved from 334,901 to 334,926 |
| Not-kept Query | Executed plan timing text and its truncation point. Its original byte count moved from 5,049,097 to 5,049,306 and is echoed in the truncation warning. Both captures kept 1,048,576 plan bytes. Their captured prefixes agree after normalizing timing text |

The paired Parquet development Worker exercised failed Open with CSV
compiled in the same test binary. Both recording flags selected only
`open-failed.json` on each dispatch. The two events agreed except for their
actual Host Job and Worker entry and epoch identities. Captured-Copy-only
returned the established refusal before writing an artifact.

At `11ecb3092`, all 39 Worker test and strict Clippy selections passed,
with 6,023 test passes across 72 processes. All 2,539 Bun tests passed, and
61 wire, icon and Query replay tests passed against the fresh recordings.
The frontend build passed the recording exclusion check.

## E2b DuckDB recording

DuckDB's macOS Host tests own its recorder and the assertions on the
catalog, Rows windows and quoted JOIN. It verifies four relation pages,
the View's lack of Rows and three eligible Preview windows.
[PR #1122](https://github.com/prisena/prisena/pull/1122)

The `760fb820b` control and `10c533f8a` candidate each recorded 18
projections and three Rows windows under the same DuckDB selection.

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-duckdb,query,test-support record_browser_mock_payloads -- --ignored
```

The first comparison showed a partition's observations in a different
order. A check that remapped observation positions confirmed that the
non-timing metric values and summary source associations agreed.
Re-recording on both sources yielded a pair with matching order.
Twenty-seven of 29 files matched byte for byte, including both Results
frames and the metrics-off evidence. The collected plan, timing
observations and timing summaries account for the remaining differences.
The executed plan's `originalBytes` and `capturedBytes` moved from 49,820
to 49,816. The collected segment and its envelope's
`evidenceSegment.bytes` moved from 370,950 to 370,926. The WebView's
decoder read the fresh Query.

At `10c533f8a`, all 39 Worker test and strict Clippy selections passed,
with 6,023 test passes across 72 processes. The fresh DuckDB replies passed
the full 2,541-test Bun suite. The frontend build passed the recording
exclusion check.

## E2b Paimon recording

Paimon's Host tests own the append recorder through the generated registry.
It prepares the same neutral copy, opens it as a TableRoot and uses the
bounded shared recorder. Scratch and output cleanup validate the directory
leaf name and plugin ID first. [PR #1124](https://github.com/prisena/prisena/pull/1124)

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-paimon,query,test-support record_browser_mock_payloads -- --ignored
```

Normal recordings at `088ab58ae` and `9ecae4955` each prepared a new
copy. The held-member Revision includes device, inode, length, modification
time and change time, so fresh copies produce different truthful Revision
values. The controlled comparison used the two disposable exports to Open
the same copy already staged at the neutral location. Only the fixture
preparation in those exports changed. The checks matched paths, member
bytes and file witnesses before and after each capture.

Each capture recorded 48 projections and three Rows windows. Fifty-eight
of 59 files matched byte for byte, including the shared Revision and both
Results frames. The 12,348-byte collected evidence differed only in the
executed plan's timing text, three observations and three summaries. The
plan text stayed at 564 bytes and the Query envelope matched.

At `9ecae4955`, all 39 Worker test and strict Clippy selections passed
with 6,023 test passes across 72 processes. After integrating #1123 and
#1125, the `c3ef8b8e9` source passed the ordinary recorder, the WebView
Query decoder, 16 focused Paimon conformance tests and strict Clippy.
All 2,543 Bun tests passed with the fresh Paimon replies, and the frontend
build passed the recording exclusion check.

## E2b Hudi recording

Hudi's Host tests own the COW recorder and its fixture preparation. The
recipe copies the tracked timeline, recreates the empty archive namespace
and restores both base-file versions after checking the recorded SHA-256
for each. The TableRoot Open and Query use the same requests.
[PR #1126](https://github.com/prisena/prisena/pull/1126)

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-hudi,query,test-support record_browser_mock_payloads -- --ignored
```

Normal recordings at `b88b42ccd` and `460203fd7` used independent copies,
whose filesystem witnesses produced separate Revision values. For the
controlled comparison, both disposable exports opened the same prepared
COW directory. Its file set, bytes and device, inode, size, mtime and ctime
matched before and after each capture. Both base-file hashes matched the
tracked provenance.

Each capture recorded seven projections and two Rows windows. Sixteen
of 17 files matched byte for byte on the same source, including the
Revision, both Results frames and the Query envelopes. The 16,695-byte
collected evidence differed only in elapsed compute and start and end
timestamps in the executed plan, three observations and three summaries.
The plan text stayed at 723 bytes.

At `460203fd7`, all 39 Worker test and strict Clippy selections passed,
with 6,023 test passes across 72 processes. The fresh ordinary Hudi
recording passed all 2,543 Bun tests and the WebView Query decoder.
After integrating #1127, `dd1dde374` passed the ordinary recorder, Query
decoder, 15 focused conformance tests and strict Clippy. The frontend
build passed the recording exclusion check on the integrated source.

## E2b Iceberg recording

Iceberg's Host tests own the selected-JSON recording. The recipe copies
both tracked members, explicitly opens `00001.metadata.json` and records
the same five default projection requests after the bounded Document crawl.
[PR #1128](https://github.com/prisena/prisena/pull/1128)

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-iceberg,test-support record_browser_mock_payloads -- --ignored
```

The ordinary `1d2ef362a` and `c5cb12835` captures disagreed only in the two
Revision fields of `open.json` after each preparation wrote its JSON members.
For the controlled comparison each disposable export selected the same
already-staged metadata member. Both members' bytes and filesystem
witnesses matched before and after each run. All 16 output files matched
byte for byte on that source, including the Open, index and 14 projections.

At `c5cb12835`, all 39 Worker test and strict Clippy selections passed,
with 6,023 test passes across 72 processes. All 2,543 Bun tests passed
with the ordinary fresh Iceberg recording. The frontend build passed the
recording exclusion check.

## E2b Delta recording

Delta's Host tests own the ordinary fixture recorder, grouped Query and
tombstone projection. The shared recorder now selects all nine existing
entries through the generated registry. [PR #1130](https://github.com/prisena/prisena/pull/1130)

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-delta,query,test-support record_browser_mock_payloads -- --ignored
```

The original `654db8ae5` recorder failed in a clean export that held the
three tracked logs. It passed after the three generated Parquet members
were supplied and checked against the generator. The `e290bebec` recorder
checks the log and any local generated members, then stages the full
table in the neutral directory. Its clean-export run passed. The export
contained the same three log hashes and zero local Parquet members before
and after recording.

For the controlled comparison, both disposable exports opened the same
already-staged table. Its names, bytes and filesystem witnesses matched
before and after both reads. Each recorded 45 projections and one Rows
window. Fifty-two of 54 files matched byte for byte. Executed plan timing
text, timing observations and timing summaries accounted for the
collected evidence differences. The plan's `originalBytes` and
`capturedBytes` moved from 44,032 to 44,036. The collected segment and its
envelope's `evidenceSegment.bytes` moved from 311,878 to 311,886.

At `e290bebec`, all 39 Worker test and strict Clippy selections passed
with 6,023 test passes across 72 processes. The fresh clean-export
recording passed the WebView Query decoder and 2,543 Bun tests.
After integrating #1129, `8bfd11417` passed the ordinary recorder, Query
decoder, 16 focused Delta/Parquet conformance tests and strict Clippy.
The frontend build passed the recording exclusion check.

## E2b Driver-based recording

The ignored recorder selects the generated custom entry or the Driver
default. Explicit platform declines skip that custom recording. Parquet's
failed Open invocation still runs alone. The Driver default stages the
primary fixture, uses its real Open and recorded Operations, and uses
the primary Query case's count SQL. The same Open owns every recorded
reply. [PR #1132](https://github.com/prisena/prisena/pull/1132)

At `411d16f3c`, CSV, Paimon, Iceberg and DuckDB recorded through
their custom entries in one selection. In a disposable export of that
source, the four `recording.rs` entries and their declarations in
`host_tests/mod.rs` were removed. After `bun run format-plugins:write`,
the ordinary recorder ran using the original Drivers:

```sh
cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,plugin-paimon,plugin-iceberg,plugin-duckdb,query,test-support \
  host_query_tests::record_browser_mock_payloads -- --ignored --exact
```

Four Browser Mock picker tests opened the fresh recordings. CSV replayed
Schema, Rows and a count of two. Paimon replayed Rows and a count of four.
DuckDB replayed its schema-qualified JOIN count of three, with the quoted
Unicode names. Iceberg replayed its primary metadata with the companion
Rows and Query scoped to conformance. A separate CSV selection with
`plugin-csv,test-support` recorded Open and Rows with a null Query entry.

At `411d16f3c`, all 39 Worker test and strict Clippy selections passed
with 6,023 test passes across 72 processes. The integrated source
`bf08849c4` also ran the Driver-only CSV recorder and Browser Mock
picker, 17 regular CSV/Paimon conformance tests and strict Clippy.
All 2,543 Bun tests passed, and the frontend build confirmed that
`dist/` contains no Browser Mock recording.

## E2c plugin scaffold

[PR #1140](https://github.com/prisena/prisena/pull/1140) adds
`bun run plugin:new` to write a plugin declaration, native crate, messages,
conformance Driver, sample and README. The checked-in templates use the SDK
Open scope, Session store and result helpers. File targets publish observed
descriptor facts. Directory targets recognize a fixed file marker and
report its observed facts beside the directory path. A Query-enabled
scaffold exposes one retained source byte-size fact.

The command uses the existing registration writer and resolves the
Cargo lockfile. It checks argument and destination conflicts before
installing a plugin and removes its files on registration or resolution
failure.

The isolated worktree at `633190082` created the `demo` file scaffold
in 1.02 seconds and opened it in 8.53 seconds with the warmed Cargo
target. The CLI returned a Worker Epoch, Session and Overview with the
fixture's exact size, Revision and modification time. The generated
adapter had 80 lines. Its status inventory contained the seven plugin
files, sample fixture, eight generated registration files and
`Cargo.lock`. The frontend built with just `demo` selected and excluded
recording assets.

The 196-line directory Query scaffold at `897b921fa` opened an observed
28-byte marker and returned count 1 from its byte-size predicate. The
CLI took 129.51 seconds on the cold target. Its 15 conformance checks
covered in-place mutation and replacing the held marker, and strict
adapter Clippy passed. The 168-line file Query scaffold at `633190082`
also returned count 1 and passed 15 conformance checks.

In the disposable worktree, an injected failure after Cargo first
resolved the generated package made the command return an error.
Recovery removed the generated plugin, sample and registration and
preserved the simulated independent package update. The seven new Bun
tests passed, as did the complete 2,551-test suite and the frontend build.

The current `bun run default-worker:check --plugin demo` gate used the full
matrix for the new registration. All 43 Worker selections and strict
Clippy passed, covering 6,298 tests across 78 test processes in 2,661.15
seconds. The generated fixtures and registration changes were cleared from
the verification checkout after the run.

## E2d Extension Probe

The probe creates a transient plugin from the existing scaffold in a
clean worktree with a private comparison ref and Cargo target. It
audits path ownership and reconstructs both versions of the shared
generated outputs. A handwritten change outside the plugin is reported
by path. The normal `verify-local.sh` sequence is also available with
`--slow`, which runs the probe at the end.

On macOS arm64 at `d28018933`, `bun run extension-probe:check` passed in
355.48 seconds on its disposable Cargo target. The gate ran locked builds,
tests and strict Clippy for `plugin-extension-probe` alone, with `query`,
with `generate`, with both, and in
`plugin-parquet,plugin-extension-probe,query,generate`. The confined CLI
returned a Worker Epoch, Session and Overview for the generated sample.
The 17 changed paths were seven plugin files, its sample, eight generated
registration files and `Cargo.lock`. The temporary repository, worktree,
target and test scratch were removed, and the caller's target and build
directories retained their exact contents.

An isolated edit to the selected frontend bundle checker was rejected by
path. The audit also rejected handwritten text outside the generated Cargo
block, a staged version of that edit hidden by a clean worktree copy,
executable and symlink replacements of generated output, and a sample
already present at the comparison base. Staging the actual generated output
passed. Edits in the SDK, runtime and contract selected the full Worker
matrix. The first cold run exposed a negative conformance test that assumed
the first selected plugin had a Driver case to remove. The rerun verified
the same rejection after the test selected a Driver that had a case.

All 2,560 Bun tests passed. The frontend build excluded Browser Mock
recordings, and the generated registration and engine-free Host gates passed.

## E3a single-file SDK defaults

[PR #1135](https://github.com/prisena/prisena/pull/1135) applies the ordinary
single-file binding to CSV Preview and Query, with a bounded
batch window with a final Revision fence, the DataFusion file provider
and local Query guard, validated Document results, a retained-byte estimate,
and generated Session release. Its leaf owns the validated inference scan
and returns only a rule and approved explanation for CSV contract failures.
Funded adapters use their own source and payment contracts.

Measured before the in-crate test module, the handwritten CSV adapter goes
from 1,046 physical lines to 597. Direct `JobExecutionContext` method calls
go from two to zero. The retained estimate still uses the previous CSV
allowances and multiplier.

Real recordings from `952dbf01c` and `a6823d3e1` compared all ten CSV
Browser Mock files. Eight were byte-identical, including Open, Schema, Rows
and both Query Runs. The executed plan, observations and summaries in the
normal Query evidence differed only in elapsed durations and timestamps.
That segment went from 15,733 to 15,726 bytes. Its envelope changed only
in the derived byte count.

| Failure | CSV Origin before | Origin after |
| --- | --- | --- |
| `missingSession` on Preview | CSV Preview callback | `operation_scope.rs`, `LiveReadScope::start_local` |
| `sourceUnavailable` on Preview or Query | CSV Session binding | `operation_scope.rs`, `with_local_file_session` |
| `sessionSourceMismatch` on Preview or Query | CSV Session binding | `operation_scope.rs`, `with_local_file_session` |
| `csvContractViolation` on Open | CSV's encoding and parser-error mapping sites | CSV's combined typed validation mapper |
| `previewFailed` on batch decode | CSV's decode and Revision mapping site | CSV's decode-failure closure passed to the SDK |

The codes and subjects are the existing ones. Session ownership refusals
come from `SessionStore`, source changes from `LocalSource`, cancellations
from the actual Job and engine refusals from the shared engine mapper.
CSV classifies the typed batch cause into a fixed Developer Detail in
development builds. The failure gate removes two obsolete discard
exceptions for batch decoding and BOM detection.

The scope now clamps an offset beyond a known total to an empty window at
the end. Query setup and its guard share the same checked descriptor. Each
physical file scan gets a fresh DataFusion source and independent metrics.
An SDK test runs two scans over the same table, observes them separately,
and verifies their projected rows and row counts.

On macOS arm64 at `a6823d3e1`, the CSV-only Host suites passed 77 tests
without Query and 79 with Query. Both SDK feature modes passed 197 unit
tests each, plus eight CSV leaf tests and ten adapter unit tests. Both
`confined_csv_` probes passed against a Worker built with
`build-configs/csv-development.json`, SHA-256
`ae232fe53a43d5c9c010ea87e310bd322b3ac6b09062867aab1bdf2998103967`.
The CLI round-trip returned the same Open, Schema and Preview and a Query
count of 2. A Preview at offset 500 returned an empty window at offset 2.
A self-join returned count 2. The duplicate Header, non-UTF-8 BOM, invalid
Open budget, unknown table and cast execution refusals kept their codes,
subjects and diagnostic text from the baseline.

The generated declaration, Host graph, frontend selection, wire, build
and failure-cause gates passed. The Bun suite passed 2,544 tests.
`bun run default-worker:check --plugin csv` selected the full matrix for
the shared SDK change. All 39 Worker selections and warnings-denied Clippy
checks passed. The matrix ran 6,032 tests across 72 test processes in
2,431 seconds with the stage's existing Cargo target.

## E3b Parquet SDK defaults

[PR #1138](https://github.com/prisena/prisena/pull/1138) uses the shared
payload and Page results and generated Session release in Parquet. The
SDK matches the actual Job grant to the owned Session's source
reference. Parquet's reader then checks the local descriptor Revision or
the Range Channel's length and Revision and applies its existing Job budget.
The revision-bound reader remains the Query guard and supplies its recorded
read failures. Its range admission and completion, byte accounting and
Row Group capture progress continue through the format's own controls.

Handwritten production code in `lib.rs`, `source.rs`, `support.rs` and
`document.rs` goes from 5,987 physical lines to 5,966. The reader uses the
same 17 direct `JobExecutionContext` calls including clones, or 14 without.
The missing and mismatched source-reference failures now originate in
`bind_session_source`. The failure-cause gate records the same projection
and Revision refusals under the rewritten expressions.

Compiled recordings at `7bc506d36` and `e93f86c93` matched 96 of 100
files byte for byte, including the Results and partial Query event.
The remaining differences were observed in the normal, partial and
not-kept Query evidence.

| Recording | Observed difference |
| --- | --- |
| Collected Query | Duration and timestamp fields changed. The executed plan grew from 52,252 to 52,263 bytes. The segment and its envelope count moved from 360,611 to 360,652 bytes. |
| Partial Query | Duration and timestamp fields changed. The executed plan moved from 48,635 to 48,634 bytes. The segment stayed at 334,901 bytes. |
| Not-kept Query | The timing text moved the original plan size from 5,048,674 to 5,048,937 bytes. Both kept 1,048,576 bytes and their normalized captured prefixes agreed. |

The paired failed-Open recordings agreed after replacing only the actual
Host Job and Worker entry and epoch identities and the mapper's line
number (`lib.rs:505:52` to `lib.rs:485:52`). The Avro, ORC and CSV
recordings also differed only in timings and derived counts.

The SDK passed 199 unit tests in each feature mode at `e93f86c93`, and the
Parquet adapter passed 22 with all features. Parquet-only Host runs passed
81 tests without Query and 148 with it. Two Range Channel loopback tests
matched descriptor-backed Open, Preview, Page and SQL outcomes and read
limits. Both paired Parquet probes passed against the development Worker
with SHA-256
`56d4ae4fad316dd8ceb148e3ef32c11616a4de4c8fd9dc053a0faca268740034`.
The native CLI opened the fixture, projected Row Groups, previewed three
rows and returned count 6,000. CSV returned two rows and count 2 and passed
both confined probes.

The generated plugin, Host graph, frontend selection, wire and
failure-cause gates passed. The frontend build excluded the recordings
and all 2,544 Bun tests passed.
`bun run default-worker:check --plugin parquet` used the full matrix
because the SDK changed. All 39 Worker selections and warnings-denied
Clippy checks passed at `e93f86c93`, with 6,034 tests across 72 processes.

## O2 Query Failure Origin verification

[PR #1076](https://github.com/prisena/prisena/pull/1076) moves generic
Query failure construction from the source guard to the engine. A paired
CSV development Worker and CLI ran the same three statements against
`test-data/csv-standard-v1.csv` at the `39d13741c` baseline and with the
fix in `86112dc5b`.

| SQL | Baseline origin | O2 origin |
| --- | --- | --- |
| `SELECT 1 / (id - id) FROM data` | `plugins/formats/csv/native/src/lib.rs:1018:32` | `crates/prisena-default-worker/src/query_engine.rs:996:34` |
| `SELECT CAST(name AS BIGINT) FROM data` | same CSV guard | `crates/prisena-default-worker/src/query_engine.rs:996:34` |
| `SELECT regexp_like(name, '(') FROM data` | same CSV guard | `crates/prisena-default-worker/src/query_engine.rs:979:24` |

The three reports kept `queryExecutionFailed (datafusion)` and the same
diagnostic, Developer Detail and omission fields. The confined Parquet
log test failed on the baseline origin in `parquet/native/src/source.rs`
and passed against the new engine origin. The CSV confined test verified
`sourceChanged` at the SDK Revision check. The held-input test changed a
Required source during an active Query Job and retained the SDK source
failure and origin. Engine failures on Paimon keep its `paimon-query`
subject. A confined cast of `text` to `BIGINT` on the append fixture
reported `queryExecutionFailed (paimon-query)` at the engine call site.

The cause scanner rejected a deliberately untracked label-forwarding
function in a disposable checkout and passed with `#[track_caller]` on a
direct call. Unit fixtures cover direct methods, default trait methods and
closures whose enclosing function carries the attribute. The existing
1,123 discarded-cause sites continue to match reviewed entries.

The final implementation at `ce72a9d53` passed the 38 Worker test and
Clippy selections, 3,543 locked workspace tests, all-target workspace
Clippy, Rust formatting, the Host and plugin gates and `wire:check`.
Eight shared and two CSV confined tests passed, along with all seven
plugin failure smokes on the paired all-format development Worker. The
table probes used its explicit path and SHA-256
`ed0c9edb19bdc9ce97980cc1daaef2f339b0732cdb4c145377902333537dd9bc`.
The contract inputs and generated schemas stayed identical to the base.
The paired Worker reported Build Identity `6245bb5a3358502f`.

## O1 public planning diagnostics

[PR #1100](https://github.com/prisena/prisena/pull/1100) delivers the public
portion of O1 under ADR-0295. The native planner classifies **unknown table**
from the actual Session registrations and named table references in the
submitted SQL. It uses the existing read-only plan verifier's verdict for
**read-only required**. The optional `planningCategory` reaches the Workbench
through the paired native contract and generated WebView validators.

| SQL | Category in both paired CLI selections | Public evidence |
| --- | --- | --- |
| `SELECT * FROM nonexistent` | `unknownTable` | The submitted name and the registered tables. Parquet lists `data`, `row_groups`, `column_chunks`, `pages`. CSV lists `data`. |
| `DELETE FROM data` | `readOnlyRequired` | `Prisena accepts only read-only queries.` |

The CLI ran both cases against the default product Parquet and development
CSV selections. The paired ignored test passed on both corresponding Worker
artifacts. Every case kept `queryPlanningFailed (sql)`. Unit regressions
cover a qualified missing table with a CTE, UTF-8 truncation with room for
the table list, `SHOW TABLES` with the virtual information schema disabled,
and a call to a table function that fails at planning.

The macOS Workbench ran both cases from the repository's Parquet demo on the
final development Worker. It displayed the unknown-table alert and the four
registered tables, and displayed the read-only alert without table guidance.
The read-only failure details showed the native code and subject. The paired
Build Identity was `c41217ac2a3e1e35`. The ad hoc signed smoke Worker had
SHA-256 `2d1e52a19104494702d6b3dbdb9c8b525a57768a214cde5328331aec670e8351`.
The frontend build and 2,536 Bun tests passed, including the existing
Browser Mock recording validators.

The final code at `6cb68637c` passed all 38 Worker test and Clippy
selections with 3,733 passing Worker test executions. The locked workspace
passed 3,547 tests and all-target Clippy. Rust formatting, Host graph,
plugin registration, wire generation and failure-cause checks passed.

## O1 local Unclassified Query detail

The paired CLI runs on macOS 27.0.1 arm64 at `263a20001` reported the following
reasons with `unclassified: true` for local CSV development Jobs.
[PR #1101](https://github.com/prisena/prisena/pull/1101)

| SQL | Stable failure | Developer reason |
| --- | --- | --- |
| `SELECT regexp_like(name, '(') FROM data` | `queryExecutionFailed (datafusion)` | Unclosed group in the submitted pattern |
| `SELECT CAST(name AS BIGINT) FROM data` | `queryExecutionFailed (datafusion)` | Cannot cast `Ada` to `Int64` |
| `SELECT nonexistent_function(name) FROM data` | `queryPlanningFailed (sql)` | Invalid function, with the engine's suggestion |

The default Parquet selection used the corresponding queries and omitted
the engine text. The CLI also exercised a development Worker with the
product Host policy and a product Worker with the development Host policy.
Both combinations omitted the text. The unknown-table and read-only
queries retained their public classifications in both paired selections.
The Worker-side snapshot tests exercised the feature, control-lane permission
and catalog independently. The Host regression withheld an injected labelled
reason for a Job without a verified grant. The prepaid-path allocator test
observed the original two failure-label allocations. A long borrowed engine
reason used one allocation for its bounded result.

The native Workbench opened the tracked Parquet demo with each paired App
and ran `SELECT CAST(note AS BIGINT) FROM data`. The development App showed
the cast reason in **Failure details** and the owning Worker Log under
**Unclassified developer detail**. The explicitly saved
`prisena-worker-log-v1` JSON retained the tag, Epoch and the matching Job
ID. The product App showed `queryExecutionFailed (datafusion)` in **Failure
details** and omitted the engine text. The paired Build Identity was
`42fbf5e6a9375ecf`. The ad hoc signed development and product smoke Workers
had SHA-256 `7062520aab3c66af40e50dda81bafd22006f8018e0760ce53f5ed34bb2d8039c`
and `4913aab4f287c5ced3bf36a0ec1f98596fe0857f0aab8b2914ad8fb86c3f2449`,
respectively.

The automated checks passed all 38 Worker test and Clippy selections,
3,553 locked workspace tests, workspace Clippy with warnings denied,
2,538 Bun tests including Browser Mock validation, the frontend build, the
selected frontend bundle checks, wire generation, the engine-free Host
gate and all 1,123 cause checks. Each paired Worker passed eleven shared
confined tests. The CSV development Worker also passed two CSV confined
tests.

## O3 CLI Worker stderr

The standalone harness and `bun run plugin` accept `--inherit-stderr`.
Native supervision duplicates the caller's writable, blocking fd 2 onto the
confined Worker. The CLI's JSON report uses stdout and the Worker Log uses
its own bounded transport. The app dependency graph gate checks both macOS
targets using Cargo's defaults, with and without the embedded frontend.
[PR #1102](https://github.com/prisena/prisena/pull/1102)

On macOS 27.0.1 arm64, the paired tests at `e824692de` observed the held
Worker's descriptors. File descriptors 0 and 1 pointed to `/dev/null`.
Descriptor 2 went to the caller's file with the flag and to `/dev/null` by
default. A read-only descriptor produced exit status 1 in text and JSON
modes. A separate full nonblocking pipe check also observed status 1 and
preserved its file-status flags. The paired Build Identity was
`42fbf5e6a9375ecf`.

A disposable copy of that source added `eprintln!` and `println!` markers
at entry to the real Parquet Open adapter. The paired CLI opened the demo
through Seatbelt and then ran `DELETE FROM data`. With the flag, the stderr
marker reached the caller's terminal and file in separate runs. The default
run emitted no stderr. Both cases produced valid JSON with the bounded log
and `queryPlanningFailed (sql)`. The raw markers were absent from the JSON.
The instrumented Worker had SHA-256
`a56dc46e6d2a33a85d4c2ced4e63e4d31c49ddd952b440b5f9eda44fb1ed0125`.

In a separate graph check on the disposable copy, activating the inheritance
feature through the app's default feature list failed all four application
graph checks as expected. The unmodified app graph passed. The paired CLI's
four native tests and the shared Worker's eleven confined tests passed.
All 38 Worker test and Clippy selections, 3,553 workspace tests, the
Host and CLI Clippy check with inheritance enabled, 2,538 Bun tests, the
frontend build, wire check and cause checker also passed.

## O3 Development Notes and panic messages

The Worker borrows string panic payloads and the SDK accepts borrowed
first-party Note text. Both share FD 204's nonwaiting sender and its atomic
512-byte frames. The Host checks verified source authority and the admitted
development selection independently. Early observations share the
512-record attempt limit and become visible after the owning Window
records the acknowledged Job. Log display and export repeat the Window
and Epoch checks. [PR #1142](https://github.com/prisena/prisena/pull/1142)

On macOS 27.0.1 arm64, the paired Parquet development Worker with Build
Identity `e84406e8bde238b8` passed 12 confined tests at `44e9d9b6b`.
The Job kept the real callback panic origin and payload text. Its
successful Note stayed associated with the Job after result settlement,
and an unrelated Window could not resolve the correlation. A 4,096-Note
burst reported one known lost frame at the Host's receive limit while
the Query and a following Query each returned a count of 6,000. The
separate spill probe requiring `PRISENA_RESOURCE_PRESSURE_FIXTURE` was
outside this scoped run.

The confined CLI reported **Unclassified Developer Detail** for a panic
and labelled Notes in JSON and timeline output. All 12 successful and
12 mixed success/failure CLI invocations retained the completed Query's
Note under its own Job. The test Worker compiled with Query test controls
and without `developer-detail` reported a panic origin without its message.
The default product Worker treated the same SQL comment as an ordinary
comment and returned the count. With the Workers built for the native
smoke, the same failing cast reported `queryExecutionFailed` in both
selections. The development CLI showed its unclassified reason, and the
product CLI omitted that detail from the failure and its Worker Log.
A loopback Worker with both
`remote-sources` and `developer-detail` withheld Notes and panic messages
for its local and remote Jobs with a development Host.

Five CLI native tests passed, including stderr inheritance, descriptor
refusal and reaping. The focused protocol, Host and product/development
Runtime tests passed (23, 171, 241 and 244 tests) with strict Clippy.
The 2,561 Bun tests, frontend build, wire and registration drift checks,
plugin imports, selected frontend bundle and engine-free Host graph
checks passed. The 1,125 discarded-cause sites matched their reviewed
exceptions. The full Worker matrix passed all 39 test and strict Clippy
selections with 6,034 tests across 72 processes. The locked workspace
suite passed 3,687 tests. Workspace and harness CLI all-target Clippy
passed with warnings denied.

The browser presentation check at `107bb007c` rendered the actual Worker
Log pane with generated wire validation and fixture records. In Light and
Dark it displayed the Note's Job, the panic's source location and
unclassified text, the truncation label and the coverage gap. The product
fixture in System appearance displayed the panic's Job and source location
and omitted developer text.
The mocked export verified the selected attempt and Epoch and displayed
the saved confirmation.

The native Open check at `5831a8131` used the paired development Workbench
and Worker in a disposable ad-hoc-signed app. Opening the four-byte `PAR1`
fixture displayed `parquetCaptureFailed (open)`, a Job, the original mapper
at `plugins/formats/parquet/native/src/lib.rs:485:52`, and Developer Detail.
After moving the failed Tab to an Editor Window, Failure Details and the
Worker Log showed the same Job and origin. The JSON saved through the
native dialog had schema `prisena-worker-log-v1` and the on-screen Epoch,
Job, failure code, origin and Developer Detail. Its SHA-256 was
`871a47a9043bce55b4a9d71f62cd0fa2d01f42ee62ee665cd1fbeaf7e64fc69c`.

The remaining native checks ran at `b6d0fc666` with paired ad-hoc-signed
development and default product apps on macOS 27.0.1 arm64, Worker Build
Identity `e84406e8bde238b8`. Copying Failure Details retained the failed
Open code, Job, origin and footer message. The missing table and write
statement each displayed `queryPlanningFailed (sql)` and the corresponding
public diagnostic. The failing cast displayed `queryExecutionFailed
(datafusion)` and labelled Unclassified Developer Detail in Failure
Details, the copied text and the matching Worker Log row.

The Development Note Query returned 6,000, and the latest log showed
`Controlled Query note` under its Job. The controlled panic's failing Run
opened the same Epoch and showed the panic row's own Job, original Rust
location and `Controlled Query panic (index 5, length 3)` under Unclassified
Developer Detail. The native export retained both rows and their displayed
Job IDs. The burst Query also returned 6,000 and the log displayed its
coverage gap.

The default product cast retained the code, Job and origin in the view
and export, with developer text omitted. A separate launch used the same
product Host and a fixture Worker that enabled Query test controls with
`developer-detail` disabled. Its native panic row and export kept the Job
and source location with the panic text omitted. Each native JSON export
used `prisena-worker-log-v1` and mode `0600`.

| Native query export | SHA-256 |
| --- | --- |
| Development Note and panic | `7a8abf2b018124b863f9560ecb820b666228e87085014356136bc601f854d59b` |
| Default product cast | `78daf86639fd8c36dc77424dbcd1bfbaedae7d773ebfbb8b1ccf527a1898b71a` |
| Product Host with panic fixture | `76099b59f6f4dfe8fbc4ecbeb4e7e3aa99e310b8412fd3955fba82bcff39b7e6` |

## O4 CLI step timing

The authoring guide's CSV command reported three timed steps on macOS arm64
at `e0f05c770`. Open, Schema and Preview took 93,800, 1,311 and 7,585 µs in
one run. They received 3,290, 1,825 and 1,510 private result bytes. Open
reported Worker source, read and document times of 98, 9 and 791 µs. The
formatter printed one line per step and indented the available Worker
phases. The Schema projection carried its wall time and result bytes.
[PR #1103](https://github.com/prisena/prisena/pull/1103)

The duplicate-header fixture reported `csvContractViolation (header)` and
83,036 µs of wall time, with source and read timings from the failed Job.
A format selection refusal also carried wall time. The paired Build Identity
was `42fbf5e6a9375ecf`. Eight CLI unit tests, five paired native tests,
including the existing v1 assertions, and strict CLI Clippy passed. The CLI
retains the report's 1 MiB JSON limit and observes the existing Job channel.

## O5 regional ceilings and CSV

`failure-causes:check` requires each region's ceiling to match its current
legacy count and rejects increases against the reviewed ledger at local
`origin/main`. New regions start at zero. On the `fc4cbd7c9` base, ORC's
legacy count was already zero. In the real gate, temporarily changing a
shared Worker exception to `legacy` failed at 29 against its ceiling of 28.
Raising the ceiling to 29 still failed against `origin/main`. Restoring the
reviewed files passed with 1,124 exceptions, including 1,061 legacy sites.

CSV Preview uses the SDK's local cause mapper for reader construction.
It retains `previewFailed (csv)` and the existing decode and Revision
paths. The pinned Arrow CSV builder returns `Ok` after constructing its
decoder, so the confined smoke could not directly reach the constructor's
error mapper. The actual CSV Open, Schema and Preview succeeded, and the
duplicate-header fixture retained `csvContractViolation (header)`.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| CSV | 1 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| Repository | 1,062 → 1,061 | 45 → 45 | 3 → 3 | 15 → 15 |

The CSV-only Worker gate ran the four scoped selections at `c358d0149`.
All 519 tests across eight executions and strict Clippy passed. The paired
CSV native CLI smoke, 11 failure-cause tests, checker Clippy and Rust
format passed.

## O5 Parquet cause reductions

Parquet reports bounded eligible local Job reasons at the Open and Query
schema, Open overview serialization, Generate validation and generated
readback mappings. The existing developer, catalog, source and allocation
conditions govern text production. Retained projections use fixed
classifications for missing structure and explicitly distinguish the
Quick Look filter and structure refusals. The ledger classifies the
existing Remote Read policy and atomic counter refusals at their owning
boundaries. Revision, Range Channel, capture and accounting stay in their
original paths.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Parquet | 17 → 0 | 10 → 20 | 0 → 0 | 0 → 0 |
| Repository | 1,057 → 1,040 | 46 → 56 | 4 → 4 | 15 → 15 |

The four Parquet-only Worker selections at `ec9f942a6` passed 699 tests
across 10 executions and strict Clippy. The confined CLI read Row Groups
and Preview and returned count 6,000. A short footer retained
`parquetCaptureFailed (open)`. The out-of-range Column Chunks request and
the empty-filter and missing-Row-Group Quick Look requests retained
`invalidProjection (parquet)` and showed their distinct fixed explanations.
The paired local Worker passed the failure/origin, Generate and Query
developer-detail cases. The loopback build with `developer-detail` and
`remote-sources` passed local/Range parity, developer text withholding,
cancellation and Revision drift. The fixture checks exercised the usual
provider and writer paths. The added schema and readback failure mappings
were reviewed at their construction sites. The cause gate passed at 1,115
exceptions and 1,040 legacy sites.

## O5 SDK cause reductions

The SDK classifies held-source I/O and local executor failures using fixed
explanations. A failed read still rechecks the held descriptor and returns
the Revision failure first. Private JSON and Rows framing identify the
failed representation or write stage. The result sink retains its original
failure. Flat and nested Rows reuse the allocation-free `FundingError`
messages for the original quote and working reservation. The ledger
records the remaining intentional classifications and paid refusals at
their existing boundaries. Source and Session checks and the P/W quotes
and reservations retain their original order.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| SDK | 56 → 0 | 2 → 12 | 0 → 0 | 0 → 32 |
| Repository | 1,001 → 945 | 64 → 74 | 4 → 4 | 45 → 77 |

The SDK's 201 unit tests at `14b52abb7` passed with the runtime's
`developer-detail` feature enabled. They include a held-descriptor truncation
during capture, private serialization refusal, and the flat and nested Rows
allocation and refusal tests. The fixed details add no allocation to the Rows
invoices. [Encoder payment derivation](../crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md#executed-component-gates-and-remaining-acceptance)

The 39 Worker selections at the same source passed 6,036 tests across 72
executions and strict Clippy. Strict SDK Clippy also passed with the runtime's
`developer-detail` feature. Test and development builds omitted debug symbols
in the stage's disposable Cargo target. The rerun allowing macOS source sandbox
extensions passed the 120 Paimon adapter tests, including the 11 tests that had
been refused the extension in the command sandbox.

The paired `all-formats-development` Worker at the same source had SHA-256
`8e1735480953c7043a3615d3b99a4255e639eb07cc3d05a2714cebc7711d6f83`.
It passed ten confined probes covering Avro, Delta, DuckDB, Hudi, Iceberg,
ORC, Paimon and Parquet, including Parquet Open, Preview, Query and failure
detail gating. The four table probes checked the artifact hash and their
existing source and account checks. The paired CSV CLI returned
`csvContractViolation (header)` for the duplicate-header fixture. The cause
gate passed with 1,100 reviewed exceptions and 945 legacy sites.

## O5 shared Worker cause reductions

Query admission and execution share the same settings validation and decoder.
The Worker retains fixed explanations for typed settings and construction
failures at those boundaries. The local LiveRead wrapper keeps the runtime
constructor's bounded explanation and Origin. Query Results trim and encode
with their original value owners, and their failure mappers use static
explanations. Run Evidence keeps its budget and claim order and classifies
writer refusals by type. The non-shipping lifecycle adapter uses the SDK's
result serialization and local cause mappings for its fixture Jobs.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Shared Worker | 28 → 0 | 4 → 16 | 0 → 0 | 0 → 2 |
| Repository | 945 → 917 | 74 → 86 | 4 → 4 | 77 → 79 |

At `079cfbc67`, the 77 lifecycle Worker tests and strict Clippy passed with
`developer-detail` enabled. The new settings test distinguishes declared value
refusal from engine setting refusal while checking the original code and
subject. All 2,561 Bun tests passed with access to Xcode's system services.
TypeScript, wire, declaration generation and the Host dependency graph checks
passed.

The complete Worker gate passed 39 selections, 6,036 tests across 72
executions and strict Clippy. The first run reported one
`deltaSourceValidationFailed` on the baseline Preview in the table Revision
test. The same test binary passed 25 exact repeats and five full selection
repeats. The complete rerun at the same source passed, and the first failure's
cause remains unconfirmed.

The confined `all-formats-development` Worker at `079cfbc67` had SHA-256
`5aebb65280a08265d91b2018fee28a91b2cc59d162ebc0167011ae6975aef56a`.
It passed 12 paired probes, including all four table failure probes, Parquet
Open, Preview and Query, public planning refusals, eligible local detail and
Worker Log origins. The paired CSV CLI kept `csvContractViolation (header)`.
The default product Worker at the same source had SHA-256
`f7c9b4b8e85c7fe7ffe3d5a8857ea8af9cc3d911dcecfc110cb0cb6d2d39c228` and
passed two Query probes for public planning diagnostics and developer detail
gating.

The locked workspace passed 3,693 tests across 90 executions and all-target
Clippy with warnings denied. The cause gate passed with 1,086 reviewed
exceptions and 917 legacy sites. The first batch is complete. The second
batch covers 108 Host and 116 runtime legacy sites. The four table plugins
carry the remaining 693.

## O5 Host cause reductions

Worker launch reports the failed setup stage, the OS error category and
the OS error number when available. Startup and description decoding use
fixed JSON classifications. They keep peer values outside the launch log.
The supervised launch log includes the nonce generator's original entropy
error. Descriptor ticket generation returns the typed entropy failure to
the existing pre-Submit classification. The ledger classifies the remaining
fixed Host transport, resource, descriptor and observation refusals at
their existing boundaries. Existing codes, subjects and connection
retirement rules apply.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Host | 108 → 0 | 17 → 113 | 0 → 0 | 0 → 0 |
| Repository | 917 → 809 | 86 → 182 | 4 → 4 | 79 → 79 |

The locked all-features Host suite passed 172 tests on the base and 173 at
`af236b784`. The new startup framing test checks syntax, schema and
incomplete JSON causes with `InvalidData` and fixed messages. Strict Host
Clippy and the engine-free Host dependency graph passed.

The full Worker gate passed all 39 selections, 6,036 tests across 72
executions and warnings-denied Clippy at the same source. The macOS suite
used a disposable Cargo target and test scratch directory.

At `af236b784`, the confined `all-formats-development` Worker passed 12
paired probes, and the CSV CLI kept `csvContractViolation (header)`. Its
SHA-256 was `7086f8f8553b414e0e8f02ccfa977c8f03079fad4b925a1ec1ae7668cef57920`.
The default product Worker passed three Query and epoch Retry probes and
two real Host availability and shutdown tests. Its SHA-256 was
`c8ba1bbb0c5637a665a45c5c9a6d4be084c5f04a9e5b4b544cdb1aa66118760b`.
The reviewers checked OS startup causes at the mapping sites. The cause
gate passed with 1,074 exceptions and 809 legacy sites.

## O5 runtime cause reductions

Generation reports fixed explanations for descriptor I/O and envelope
validation. A failed cleanup keeps its own mapped cause under the existing
cleanup code and subject. The original descriptor checks, cleanup order and
publication claim govern each failure. Blocking result preparation
distinguishes a panic from another failed task join while retaining the
Worker shutdown fence. The ledger records the remaining fixed protocol,
cancellation and paid resource refusals at their owning boundaries.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| Runtime | 116 → 0 | 12 → 74 | 3 → 5 | 0 → 14 |
| Repository | 809 → 693 | 182 → 244 | 4 → 6 | 79 → 93 |

At `74958d0d1`, the standalone runtime passed 246 unit tests and one doc
test with Developer Detail, and 243 unit tests and one doc test in the
product feature mode. The Generation regression checks actual missing
readback, the fixed cleanup cause's precedence over a distinct primary
failure, and preservation of the moved directory. The blocking task panic
case checks fixed detail and the Worker shutdown signal. Strict runtime
Clippy, 52 Bun Generator tests, wire and the Host dependency graph passed.

The full Worker gate at the same source passed 39 selections, 6,036 tests
across 72 executions and warnings-denied Clippy.

The confined `all-formats-development` Worker passed 13 probes, including
a real Parquet Generate with five rows in its authorized output directory.
Its SHA-256 was `1483d4b9446ed0dba876723eec7d9e5a5469d6b3a84ab07a10c694aa3298bdd8`.
The paired CSV CLI kept `csvContractViolation (header)`. The product Worker
passed four Generate, Query and epoch probes and two Host startup and
shutdown tests. Its SHA-256 was
`a6eaf04cbb355a1ce5e4b5dfbeba9ba4c37e56f308ceab18f13b621b047c9a7a`.

The locked workspace passed 3,696 tests across 90 executions and all-target
Clippy with warnings denied. The cause gate passed with 1,036 reviewed
exceptions. The second batch is complete, with all 693 legacy sites in the
four table plugins.

### K1 format guides and documentation checks

The [format catalog](FORMAT_CATALOG.md) is generated with the plugin
registration. It links the declared capabilities, Functions, named
configurations and owning guides. The scaffold audit checks the catalog
against both the original and extended declaration lists.

The [Architecture](ARCHITECTURE.md#format-specific-implementations-and-evidence)
and [plugin guides](PLUGINS.md) route their original headings to the moved
records and contracts. Format-specific prerequisites are in their owning
guides. The documentation gate checks current guide links and requires
at most 2,000 lines in Plugins and 3,500 in Architecture. It runs through
`bun run docs:check` and `verify-local.sh`.

The docs gate checked 1,872 relative links in 114 guides at `f3769710c`.
Plugins was 1,720 lines and Architecture was 3,078. In a disposable
checkout, invalid links and both over-budget guides stopped
`verify-local.sh` before the frontend build. A scaffold added one
plugin-specific guide and changed only the generated catalog among the
shared Markdown files.

The full Extension Probe at `eb626e89b` passed five locked Worker
selections and opened the scaffold through the confined CLI in 416.07
seconds. The resulting report held the Worker Epoch, Session and
Overview. The catalog was one of the 18 allowed changes. The test used
its own target and removed it on completion. Later documentation-gate
changes preserved the probe's source, generation and Worker inputs.

### M1 Delta development Worker memory ceiling

The paired builds at `c244665a559522830391babe000682c335bcca19` used
arm64 macOS 27.0.1 (26A434), Rust 1.98.1 and Build Identity
`79e40987b9398896`. The Host confirms the 64 MiB Rust request ceiling
before the first Job and samples the opted-in epoch at a requested 2 ms
interval with a 96 MiB footprint trigger. The shared atomic failure record
preserves a refused Rust request even when the ordinary failure-log
reader stalls. The allocator test finishes its refusal with zero calls to
the backing allocator while the peer performs no reads.

| Artifact | SHA-256 |
| --- | --- |
| Release `delta-memory-ceiling-development` Worker | `7acef08aa2aa1f0e211c810f64f0023e1c80a43abf759cd013ffa977822417c0` |
| Release `delta-development` Worker | `370e23be9866ef9833a4e0b4ca3ed44260a1205aeb65fb02b1d29dc9bfe10ad5` |
| Release `default` Worker | `64076bfc9e5fa08a4e4ffdc8ea01eb89901435d8a4c1b6f07f2e4fe124d34625` |
| Ad hoc signed test App Host, dev profile | `52c48cc094c77d01ad40adfa790fca7aa9d278735bffec5499a4cc32afdfc5b8` |
| App's ad hoc signed Worker from the Release pilot | `8c6df75b91aa73ebc79b4dd4db93ebf13355336adc5d83b1fe5fbf36c02daef5` |

Ten paired confined runs exercised native C pressure and both Rust refusal
paths. The highest observed footprint for each C burst was 0.52 to
16.59 MiB above the trigger, within the 64 MiB trial margin. The 20 Rust
refusals published an admitted request peak between 63,752,967 and
63,753,129 bytes. Each pressure stop retired its own epoch, marked Sessions
lost in two Workbenches, and let the Parquet Worker continue serving Query.
Retry preserved the old epoch's failure and ran an ordinary 601-row
Delta Query in the new epoch. The first directory listener was held
during the C pressure check to exercise independent watchdog supervision.

The signed native App reproduced the three pressure paths. A C stop in
one Window invalidated the other Window's Session while its delivered
601-row result remained visible. Failure details opened the exact old
epoch's Worker Log with `physical-footprint` and signal 9 or
`rust-requests` and signal 6 in the corresponding runs. Format Workers
showed both configured thresholds and their measurement domains. Retry and
reopen returned the 601-row result again. Separate presentation checks
covered Dark, the 400×270 minimum window and the Browser Mock panel.
[Native smoke steps](LOCAL_ACCEPTANCE.md#delta-development-worker-memory-ceiling)

The ordinary Delta and default Parquet selections passed 14 and 12
paired confined checks respectively, including actual Sort spill
and associated diagnostic records from each Worker. Both Release Delta
selections were admitted with the ceiling unset for the timing comparison
below. Each phase used 11 alternating paired observations after one
warm-up. An observation sums five independent workflows. Each workflow
opens a source, previews 100 rows and claims its Query result. Worker
CPU comes from Libproc, and elapsed time covers the Host operation.

| Operation | Median paired CPU change | Median paired elapsed change |
| --- | ---: | ---: |
| Parquet Open | +0.20% | −0.08% |
| Parquet Preview | −0.53% | +0.61% |
| Parquet Query | +0.64% | +1.63% |
| Delta Open | +0.45% | +1.36% |
| Delta Preview | −2.04% | −1.31% |
| Delta Query | −0.43% | +0.48% |

The prior three-way Delta self-join intermittently refused in both
unconfigured builds during qualification. The timing check uses the same
601-row fixture with a single table scan and generated series, and validates
the count of 12,020,601 and modular sum of 96,164,727 in every sample. The
paired medians are within the 4% CPU and 3% elapsed thresholds.
[Paired checks](../crates/prisena-default-worker/src/host_query_tests/spawned_worker/memory_ceiling.rs)

The frontend passed 2,577 tests and 35 rendered selection checks. Both
the product and pilot bundles exclude Browser Mock recordings. The Host
graph checks passed on both macOS targets, all 114 wire schemas match their
generated outputs, and the failure-cause ledger has zero legacy sites.
The 40-selection Worker gate passed 6,303 tests across 73 executions and
all-target Clippy with warnings denied.

### M2 cooperative Worker memory checkpoints

The paired checks at `ef455a99e086dddd5bbb2867e7744dd0f98c0616` used
Build Identity `3f3b87f09d2bb980` on arm64 macOS 27.0.1 (26A434).
The Release Workers were built from `c5507e8b81f89e7081213993584fb2bffffe6238`.
The later revision supplies the paired test fixture and authoring edits.

| Artifact | SHA-256 |
| --- | --- |
| Release `delta-memory-ceiling-development` Worker | `42ec67dee88cfb08d2149e0e760740229c71a4ad3ca6aaa99cb3f3329ef253bd` |
| Release `delta-development` Worker | `363d5bf9caa03cad530a84ae47fb631f9e82005e8a89ba2f13e792eab6fe6adc` |
| Ad hoc signed native App Host, dev profile | `ddc6c736b283f9de8935f95647ac28e8c535392feea8a84921e1f7051a51d0be` |
| App's ad hoc signed Release pilot Worker | `f1c72f97cb87a077387a42af4643dd5936e40893729bbe0be98567719af368de` |

Five confined runs each refused a gradually growing Query at its work
checkpoint. With another Query holding the threshold, the retained CDF
projection and Preview each returned `operationMemoryLimit (rust-requests)`
at their own checkpoints. The same Session then delivered the original
CDF bytes and the ordinary 601-row Query. The C footprint and sudden
Rust allocation probes continued to retire their epochs with
`workerMemoryLimit`. The unconfigured pilot and 13 existing ordinary
Delta confined checks passed.

The signed App showed the cooperative failure in Failure details and
logged it under the same ready epoch, with a 48.7 MiB reported Rust peak.
The next Query returned 601 from the same open Session. The unconfigured
performance comparison reused M1's paired workloads and measured a maximum
median increase of 0.63% CPU and 1.16% elapsed time.
[Native smoke steps](LOCAL_ACCEPTANCE.md#delta-development-worker-memory-ceiling)

Runtime and allocator tests, 201 SDK tests and 2,577 Bun tests passed.
The 40-selection Worker gate passed 6,303 tests across 73 executions
and warnings-denied all-target Clippy. The Host graph, wire, generated
registration and failure-code and cause checks also passed.

## Verification and risks

- Compare the test inventory across E1 for each selection. Require an explicit
  compile error when a selected plugin's Host tests need test support.
  Exercise the graph check with an unconditional table dev dependency and
  record the cold run in a disposable `CARGO_TARGET_DIR`.
- Run format, applicable unit tests and Clippy for Rust changes. Run the
  locked workspace tests and all-target Clippy at stage integration as
  applicable. Shared plugin composition changes use `bun run
  default-worker:check`, `bun run format-host:check`, `bun run
  format-plugins:check` and affected source/cohort checks. Run `bun run
  failure-causes:check` when changing failure producers and ledgers.
- Run `bun run build`, `bun test tests` and `bun run wire:check` on bridge and
  frontend changes. Verify matching Host and Worker artifacts in the
  `spawned_worker` tests for lifecycle or protocol changes. Record native App
  acceptance for bridge and cross-stack behavior and Browser Mock evidence
  for presentation.
- Preserve original payments and allocation checks in O1 and O5. Keep
  Development Notes on a finite nonwaiting channel and inherited CLI stderr
  blocking. An application launch uses closed standard streams. The Worker
  uses first-party producers and keeps Delta constructor diagnostics free of
  tracing subscribers.
- A Worker hard stop invalidates all its Window-owned Sessions. The Rust
  allocator covers Rust requests. [M0 measures native footprint and
  watchdog overshoot](research/worker-memory-m0-measurements-20261121.md). Scope the production
  allocator to the Worker binary and retain the existing test allocators.
- Each accounting change needs source-bound confined and native verification
  in the affected format's plan. Require the Delta go decision before M4.
- Generated registration and shared recorder changes can affect the paused
  branch's eventual reconciliation. Keep each diff focused. Run the Extension
  Probe in an isolated checkout with a disposable target directory it owns.

## Scope boundaries

Keep the [local filesystem scope of `main`](decisions/0293-maintain-local-filesystem-on-main.md)
and [single-binary plugin composition](decisions/0155-simplify-to-one-format-generic-plugin-path.md).
Each plugin's confined Worker process keeps its source and Revision fences,
ordered Job channel, claim and acknowledgement, and account and Drop order.
The Host stays engine-free and admits a paired Build Identity. Performance
capture stays data-free. Parquet remains the only product format and keeps
its existing accounting guarantees.

Out of scope are runtime or third-party plugin loading, declarative binary
format descriptions, changes to the Inspection Document, Query or Generate
contracts beyond the diagnostic additions, expanded Tauri or SQL authority,
remote sources, telemetry or uploads, and the deferred shared file split.
