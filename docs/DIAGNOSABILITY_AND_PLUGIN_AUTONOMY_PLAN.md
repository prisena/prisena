# Diagnosability and plugin autonomy plan

Status: **implementation authorized 2026-11-17**. D0 records the decisions
and this delivery baseline. The stage table distinguishes decisions from
implemented behavior and verification.

The plan answers the owner's review of 2026-11-17: an operation is too
convoluted, its failure cannot be diagnosed from the frontend, and plugins
are hard to develop independently. The original audit of `main` was
`0c012f9c1`. Audit line numbers and size estimates refer to that source.

[ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md) selects
local failure diagnostics and preserves
[ADR-0164](decisions/0164-preserve-bounded-operation-diagnostics.md)'s public
diagnostic contract. [Issue #990](https://github.com/prisena/prisena/issues/990)
holds the implementation tasks and their dependencies.

Delivery uses small pull requests merged in prerequisite order. A task
such as B1 can follow D0 before A reaches the Workbench. Each PR records the
checks for its changes, updates its stage status, and can reclaim this
checkout's Cargo build outputs after verification.

To replay Worker test commands below on current `main`, include `test-support`
in the test selection. The [build guide](BUILD.md#worker-checks-for-one-plugin)
owns the current flag and fixture dependency policy.

## What the audit found

| Finding | Evidence |
| --- | --- |
| A failure is a code and a subject; its cause is discarded before the failure is built | `AdapterFailure` (`crates/prisena-format-worker-runtime/src/job.rs:350`) holds `code`, `subject` (ASCII, at most 96 bytes, else `"invalid"`) and an optional whitelisted `diagnostic`. Non-test Rust has about 1,200 `map_err(\|_\| …)` sites (Hudi 202, Iceberg 199, Delta 144, Paimon 118, Host 100, runtime 89). Parquet builds 56 failures and attaches no text: a broken file is `parquetCaptureFailed (open)` (`plugins/formats/parquet/native/src/lib.rs:433`). The Query service drops DataFusion's execution text beside a `#[cfg(test)] eprintln!` that prints it (`crates/prisena-default-worker/src/query_engine.rs:1276`) |
| Nothing records the cause anywhere | No crate depends on a logging framework. A Worker's standard streams are `/dev/null` and its environment is empty (`crates/prisena-format-plugin-host/src/supervision.rs:645`). An adapter panic's payload is dropped (`job/adapter_execution.rs:47`); there is no panic hook. A dead Worker's exit status is discarded (`supervision.rs:422`) and reported as `workerProtocolFailure`. A start failure's full message goes only to the Host's stderr (`availability.rs:1029`) |
| The frontend reduces what remains to one sentence | `The Worker Job failed: ${code} (${subject})` (`src/api/formatOperation.ts:201`); 4 of more than 200 codes have prose. Open and Document failures become a string before the reducer (`src/workbench/useWorkspaceSources.ts:171`, `useInspectionSessionIO.ts:331`), losing `jobId` and `diagnostic`. Only Query has a details disclosure |
| A plugin lacks its own Host-path operation test entry | `AdapterJob` has public fields. A literal does not provide a real `JobExecutionContext`, original source grants or the selected Worker assembly. The Worker accepts `--describe` and `--plugin` with Host-supplied descriptors. Host-path tests of every plugin live in `crates/prisena-default-worker/src/host_query_tests*` (about 57k lines in the original audit) |
| Plugin changes leave the plugin directory | Of the 87 commits since 2026-09-29 that touch `plugins/formats/`, 10 touch no shared layer; 78% also touch `prisena-default-worker` (`operation_conformance.rs` 27 times, `host_query_tests.rs` 24), 33% the SDK, 14% the Worker runtime, 12% the contract |
| The adapter carries the operation protocol by hand | Parquet's `open_session` orders request decoding, budgets, cancellation, progress, five timing stages, diagnostic scopes, read authorization, Revision checks, retention accounting and publication itself (`lib.rs:341`–`499`). Table plugins also prepay each allocation (`plugins/formats/delta/native/src/document_projection.rs:15`–`152`): CSV, Avro and ORC adapters are 1.5k–3.2k lines, Paimon, Hudi, Delta and Iceberg 14k–26k |
| The guides bury the model | `docs/PLUGINS.md` is 4,552 lines; of the 630 lines of "What a plugin is" about 25 state the concept and the rest is per-format acceptance status |

The performance capture of ADR-0170 and ADR-0171 answers how long a stage
took. By rule it carries no path, SQL or error text, so it cannot answer why
an operation failed.

## What does not change

- One confined Format Worker process per Format Plugin, the Host's
  engine-free graph, the Build Identity, the Job Event order and the result
  claim and acknowledgement.
- The Operation Diagnostic: public, classified, bounded, shown in every
  build. This plan adds beside it; it widens no whitelist.
- Performance captures stay data-free. Nothing is uploaded; there is no
  telemetry.
- Parquet remains the only product format, and remote sources stay out of
  `main` ([ADR-0293](decisions/0293-maintain-local-filesystem-on-main.md)).

## Decisions

| # | Decision | Status |
| --- | --- | --- |
| D1 | Preserve the public Operation Diagnostic. Add an observed Failure Origin, separately gated Developer Detail, and a Host-owned Worker Log. Carry approved records over a best-effort diagnostic channel. The product gets safe metadata and the existing public whitelist. | Selected in D0, [ADR-0294](decisions/0294-own-local-worker-failure-diagnostics.md) |
| D2 | Keep logs in bounded memory and provide an explicit native export. Automatic rotating files require a development opt-in. Bound log retention by attempt and the data visible to each Window. | Selected in D0, ADR-0294 |
| D3 | Require known local or source-free provenance for Developer Detail. Withhold detail for remote and unknown sources from every local sink. | Selected in D0, ADR-0294 |
| D4 | One unpublished harness receives the real validated catalog and runtime adapter, or starts the built artifact through supervision. The assembly and shared Query service stay in the Worker. This prevents duplicated protocol wiring and avoids a dependency on `prisena-default-worker` in the harness. | Selected in D0 for B1 |
| D5 | Place format-owned Host-path tests in `plugins/formats/<id>/native/host_tests/`. The generated registration keeps composition tests as feature-gated Worker unit tests. The spawned harness also gives a plugin a way to exercise its built Worker from an independent test. | Selected in D0 for B3 |
| D6 | Retain `host_query_tests/snapshot_candidate/` in place as shared Worker tests. Preserve the actual Host context, source and account probes and the cross-format allocation tracer. | Retained for [#1007](https://github.com/prisena/prisena/issues/1007). [B3g](#b3g-snapshot-test-ownership) |
| D7 | Determine whether a development profile may use coarser resource accounting. C2a identifies the guarantees the pilot would change. | Direction accepted in the [follow-up plan](FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md#decisions). [ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md) is proposed with measured limits. The M3 pilot awaits M1 and M2 |
| D8 | Split the largest shared files once the paused branch has a reconciliation plan. | Deferred in [#1016](https://github.com/prisena/prisena/issues/1016) |

## Target state

### Three additions to a failure

- **Failure Origin**: the `file:line:column` of the Rust source that built
  the failure, taken with `#[track_caller]`. It is repository-relative static
  text and costs no allocation to capture. It crosses the wire in every
  build when an observed location is available.
- **Developer Detail**: at most 2 KiB of UTF-8 selected by a known local
  producer, labelled separately from Operation Diagnostic. The native Host
  accepts it only when its application selection enables `developerDetail`
  and the accepted operation has eligible source authority.
- **Worker Log**: the Host's bounded record of safe lifecycle observations and
  validated failures per Worker attempt or epoch. A development configuration
  can additionally capture producer-approved detail.

```text
AdapterFailure ──▶ Worker runtime ──▶ JobFailure / projection status ──▶ Host
                                                                     │    │
Approved Worker observations ──▶ independent diagnostic channel ─────┘    │
                                                                          ▼
                                        Workbench failure details ◀── validated failure
                                                                          │
                                        Log window / native export ◀── Worker Log
```

### One plugin, developed alone

- `bun run plugin -- open <path>` starts the built Worker through the Host's
  own supervision, runs an Open and the requested reads or SQL, and prints
  the Document, the rows or the failure with its origin, detail and Worker
  Log lines.
- A plugin's Host-path tests and conformance cases live in its own
  directory. A new test edits no shared file.
- A plugin change is checked by its own selections, and a rebuilt Worker is
  picked up without restarting the application when the operation catalog is
  unchanged.

### A lighter adapter

- The SDK owns the order of an operation's protocol steps; an adapter states
  what it reads and what it publishes.
- Development plugins may account for memory per operation instead of per
  allocation, if D7 is accepted.

## Stages

| Stage | Scope | Contract change | Depends on | Status |
| --- | --- | --- | --- | --- |
| A1 / D0 | Decision record, glossary, security text, delivery baseline | documents | — | decisions recorded |
| A2 | Worker Log transport, ring, exit status | paired private launch | D0 | implemented and verified on macOS |
| A3a | Failure Origin, approved causes, panic and terminal failure records for Parquet, CSV and shared Query | runtime only | A2 | implemented and verified on macOS |
| A3b | Extend approved causes to ORC, Avro and DuckDB | runtime only | A3a, A6 | implemented and verified through confined Workers |
| A3c | Extend approved causes to the table formats | runtime only | A3a, A6 | Delta, Iceberg, Paimon and Hudi verified through confined Workers |
| A4 | Origin and Developer Detail on the wire; Worker exit diagnostic; scoped log reads and export | yes: protobuf, Build Identity, generated wire types | A3a | implemented and verified on macOS |
| A5 | Workbench: structured failures, shared details, Worker Log view, prose | generated frontend bindings for Job log links and exact-epoch lookup | A4 | implemented; scoped [native and Browser Mock verification](#a5-the-workbench) |
| A6 | Check for new discarded causes and document diagnosis | none | A3a | implemented and verified |
| B1 | `prisena-plugin-harness`, extracted from the Worker crate's tests | none | D0 | implemented and verified in all 38 Worker selections |
| B2 | `prisena-plugin` command line and `bun run plugin` | none | B1, A4 | implemented and verified through confined Workers |
| B3 | Plugin-owned Host-path tests and conformance cases | none | B1, D6 before Delta | all nine plugins migrated and verified on macOS |
| B4a | Per-plugin gate | none | B3 pilot | implemented and verified on macOS |
| B4b | Development Worker restart with the same admitted catalog | Host lifecycle | A5, B2 | Complete. Confined and paired App Retry verified |
| C1 | SDK operation scopes, adopted by CSV and Parquet | SDK interface | A6, B3 through Parquet, B4a | Complete. Four Open adopters and scoped fence checks |
| C2a | Study the trade-offs of resource accounting tiers | documents | — | audit and pilot criteria recorded |
| C2b | One Delta retained projection pilot | to be decided | C2a, D7 | Superseded by M3 in the [follow-up plan](FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md#delivery-stages). M0 proposes the pilot criteria in [ADR-0296](decisions/0296-pilot-a-development-worker-memory-ceiling.md) |
| C3 | Author guide and contract links | documents | A6, B4b, C1 | Complete. Guide and clean-checkout examples verified |
| C4 | Split `job.rs`, `prisena-core/src/host.rs` and `operation.rs` | none | D8 | deferred |

The first end-to-end milestone is A2 through A5. A6 guards subsequent
producer changes. B1 and the B3 pilot depend on the D0 decisions and their
own prerequisites. The diagnostic CLI depends on A4.

## Stage A: explainable failures

### A1: decision record and vocabulary

[#991](https://github.com/prisena/prisena/issues/991) records D1–D5 in this plan
and ADR-0294. The ADR-0164 preface, glossary, Security and decision index
point to the selected semantics and the outstanding implementation.

### A2: Worker Log transport

[#992](https://github.com/prisena/prisena/issues/992) implements the optional
private nonblocking FD 204 pipe and the Host's typed lifecycle ring. In this
version the pipe carries the one confinement marker. The Host retains the
actual wait status separately from any cleanup signal it sent.

Verification on macOS 27.0.1 with the product Parquet selection: 153 Host
and 215 runtime unit tests passed. All eight paired `spawned_worker` checks
passed, including the confinement marker, signal 9, new epoch after Retry
and original epoch log retention. The spill check used a disposable Parquet
fixture with 2,097,152 rows and a 128-character payload. This evidence is for
the native Host/Worker path.

- Add the private optional diagnostic transport and a Host-owned ring.
  Start it beside the existing inherited descriptors, move spawn sources
  above the fixed child range and validate the private endpoint before
  entering the unchanged Seatbelt profile. Standard streams stay isolated.
- The Host records start failures, verified start and actual reaped exit
  status or signal with the launch attempt. Distinguish unexpected exits
  from Host cleanup and a lost lane with no exit status yet. Keep the
  observed status after reaping.
- The Worker sends a fixed readiness observation after confinement over
  the independent log transport. Test saturation, disconnect, invalid or
  oversized records, retired attempts and repeated restart. Neither reader
  lifetime nor sink pressure changes business deadlines or result settlement.
- Apply the ring and retention bounds in ADR-0294. A4 provides explicit
  native export. Automatic development file rotation remains optional.
- An ignored `spawned_worker` check exercises readiness and actual process
  exit over the paired native binary.

Measured on macOS 27.0.1 with the profile text of
`crates/prisena-format-worker-runtime/src/sandbox.rs`: a process that entered
the profile still wrote to an inherited stderr pipe and to an inherited
regular file, while creating a file and reading `/etc/hosts` were refused.
That probe ran outside the application; the spawned test repeats it with the
real Worker.

### A3: Failure Origin and cause in the Worker

[#993](https://github.com/prisena/prisena/issues/993) gives `AdapterFailure`
the caller's validated first-party location. The `developer-detail` Worker
feature retains selected causes. A producer can use approved static text
or copy at most 2 KiB of already constructed UTF-8, cut at a character
boundary. The first producers cover selected Parquet Open and CSV contract
failures, the shared Query executor's typed Arrow failures and SDK request
decoding. Observed source, cancellation and resource refusals keep their
existing priority. More producer families follow in A3b/c.

The owning `AdapterFailure` stays within its original 80-byte inline
layout on 64-bit targets. Its single diagnostic slot prefers public
diagnostic evidence, and the funded SDK source-error profile rejects
unpaid heap-backed detail. Iceberg's original 160-byte bound on an owning
Open handoff failure is still checked by the compiler.

The native Worker publishes bounded metadata for terminal failures and adapter
panics to a 32-record queue. A dedicated sender writes at most 512 bytes per
record to FD 204. The Host associates the pipe with the actual attempt. A Job
record includes its Worker-local Job reference and operation. A projection
observation includes its Session and operation. The panic hook observes the
location and current callback scope without serializing the panic payload.
Failure formatting and transport leave the original payload's Drop order
intact.

At this stage Developer Detail stays in the Worker. A4 adds the Host's
policy and the business wire fields. That is also where correlation can be
bound to an authorized Window for log reads.

The product Parquet Worker passed all nine paired native checks. The new
case exercises a short Parquet footer, a retained schema request with an
invalid limit and an actual SQL cast failure. It verifies one record for
each failure, the attempt's Worker Epoch and distinct Worker-local Job
references. Runtime tests separately exercise the isolated panic hook,
native callback correlation and the original payment and Drop order.
The selected 12 Rust suites passed 1,216 unit tests. The existing
Snapshot cold/warm probe passes with the default thread stack. The local
unit run excludes four Captured Copy cases whose
`PermissionDenied` also occurs at the A2 baseline `b2cafe69b`. Captured
Copy belongs to the paused branch's verification.

The main matrix now checks the local catalog's Captured Copy refusal and
a subsequent local Open. The four captured-source cases and the dedicated
recording command are owned by the remote branch under
[ADR-0293](decisions/0293-maintain-local-filesystem-on-main.md).

### A3b: ORC failure evidence

The ORC adapter attributes failed Open to the mapping of the admitted
metadata read. It keeps the established public metadata diagnostic.
Metadata read and seek errors select fixed Developer Detail text.
An out-of-scope Stripe or Stream request keeps `unknownStream (orc)`
and identifies the retained metadata boundary. The
[ORC verification procedure](FORMAT_REINTRODUCTION_PLAN.md#orc-failure-diagnostics)
exercises these producers through the compiled development Worker.

### A3b: Avro failure evidence

Avro records the native mapping for Open and read failures. Fixed
explanations describe source read, seek and Header verification failures.
A failed seek past a stored Block uses a fixed public diagnostic under
its existing code. The [Avro verification procedure](FORMAT_REINTRODUCTION_PLAN.md#avro-failure-diagnostics)
correlates a truncated Header and an out-of-scope Block with the
confined Worker's Epoch and their owning Jobs.

### A3b: DuckDB failure evidence

DuckDB records the native Open mapping and carries the leaf's original
truncation marker into the public Operation Diagnostic. Preview explains
a requested table beyond the retained catalog with fixed Developer Detail.
The [DuckDB verification](DUCKDB_PLUGIN_PLAN.md#a3b-failure-diagnostics)
correlates corrupt Open and out-of-scope Preview with the real Host Jobs
and Worker Epoch.

### A3c Delta failure evidence

Delta selects static Developer Detail for a non-object operation request,
an absent retained log version, a different held-footer Revision and an
unadmitted logical row source. Typed held-member short reads and metadata
length mismatches also select fixed text. Failure Origin identifies
the mapping site. The existing Operation Diagnostic takes precedence,
and the source and Query guards forward the original owning failure when
one is present. Provider errors of unclassified provenance keep their
existing classification. [#998](https://github.com/prisena/prisena/issues/998)

The paired local fixture exercises these failures on the actual compiled
Delta development Worker.

| Surface | Observed failure |
| --- | --- |
| Open | A non-object request keeps `privateSchemaMismatch (delta-open)`. |
| Retained Raw | An absent captured version keeps `invalidWindow (delta-raw-log)`. |
| Held footer | A different Revision keeps `sourceChanged (delta-physical-revision)`. The current Revision still reads its footer. |
| Preview | The metadata-only Session keeps `deltaRowsUnsupported` and its original prose subject, with the origin in `preview.rs`. |
| Query | The same Session keeps `deltaRowsUnsupported` and the same subject, with the origin in `checked_query_binding.rs`. |

The short-read and metadata length descriptions follow the typed producer
paths. The paired run exercises the cases in the table.

The Open, Raw and footer observations also correlate to the actual Worker
Epoch in the log. The Worker Log admits token subjects, and the row-source
refusals retain their prose subjects in the Job reply. Testing both Host
detail policies on the same artifact verifies that Developer Detail
follows the selection. The query-account reading returns to zero,
descriptors retire with the File references, and the process reaps cleanly.

On macOS 27.0.1 arm64 at source `b7a73f9d0`, the three confined tests
passed with Worker SHA-256
`8c3d8d265d01248c6ea6f7720a7ae6f94b2fd71de866158d4876089722a4f270`.

```sh
PRISENA_BUILD_CONFIG=build-configs/delta-development.json bun run worker:build
delta_worker="$PWD/target/debug/prisena-default-worker"
PRISENA_SMOKE_WORKER="$delta_worker" \
  PRISENA_SMOKE_WORKER_SHA256="$(shasum -a 256 "$delta_worker" | cut -d ' ' -f 1)" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-delta,query,generate,query-test-controls,developer-detail -- \
  --ignored --test-threads=1 \
  delta_reports_local_failure_boundaries_and_preserves_worker_ownership \
  delta_checkpoint_spawned_worker_captures_sidecars_retains_bytes_and_releases_owner \
  spawned_delta_ordinary_rows_sql_profile_footer_revision_and_reap
```

The A6 gate matches 1,124 reviewed exceptions. The retained Raw UTF-8
conversion keeps its existing policy. The adjacent missing-version branch
updates that conversion's expression fingerprint. The Host graph, current
wire schemas, generated registration, 2,530 Bun tests and frontend build
passed.

Both Delta native feature modes passed 112 tests each. All 38 Worker test
selections and strict Clippy passed. The 3,607 passing observations match
the B3i baseline by ID, outcome, ignored reason and expected panic marker.
The new paired case is opt-in and passed with the two original Delta probes.

### A3c Iceberg failure evidence

Iceberg selects static Developer Detail for a non-object request, an
invalid Raw offset in explicit JSON, an invalid Complete projection
window or occurrence, and a held footer Revision mismatch. The held-read
paths also select static text for the SDK's typed short-read refusal.
Preview and Query retain the public row-admission diagnostic with an
origin at the shared Session check. The original source and paid
failures keep their priority.
[#998](https://github.com/prisena/prisena/issues/998)

The paired Worker checks an explicit JSON Session and an ordinary
Complete Session.

| Surface | Observed failure |
| --- | --- |
| Open | A non-object request keeps `privateSchemaMismatch (iceberg-open)`. A valid request opens the selected JSON. |
| Retained Raw, selected JSON | An offset outside the capture keeps `invalidWindow (iceberg-raw)` with an origin in `document.rs`. |
| Retained Raw, Complete | The same request on a Complete Session keeps `invalidWindow (iceberg-metadata)` with an origin in `metadata_adapter.rs`. |
| Held footer | A different Revision keeps `sourceChanged (iceberg-footer-revision)`. The same Session accepts its real footer request. |
| Preview | An explicit metadata-only Session keeps `icebergRowsUnavailable (iceberg-metadata)` and the public explanation from `ordinary_rows.rs`. |
| Query | The same metadata-only Session keeps its row-admission classification and public explanation at the same origin. |

The SDK short-read description follows its typed producer. The confined
smoke exercises the table's cases. Job records match the owned Jobs
and both Raw observations match their actual Worker Session IDs in the
same Epoch. The two Host detail selections retain the same public
diagnostic. Query account readings return to zero and the source
descriptors and process retire.

At source `f1ba84f9f` on macOS 27.0.1 arm64, four confined tests passed with
Worker SHA-256
`4ab50f0c80ec72bd5cd83bba1d52ff397c622f3bf5c23e563fea8cf5242a7c82`.

```sh
PRISENA_BUILD_CONFIG=build-configs/iceberg-development.json bun run worker:build
iceberg_worker="$PWD/target/debug/prisena-default-worker"
PRISENA_SMOKE_WORKER="$iceberg_worker" \
  PRISENA_SMOKE_WORKER_SHA256="$(shasum -a 256 "$iceberg_worker" | cut -d ' ' -f 1)" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-iceberg,query,generate,query-test-controls,developer-detail -- \
  --ignored --test-threads=1 \
  iceberg_reports_local_failure_boundaries_and_preserves_public_diagnostics \
  iceberg_spawned_worker_binds_only_explicit_metadata_and_recovers_after_refusal \
  iceberg_spawned_worker_preserves_literal_del_and_c1_bytes_across_raw_windows \
  spawned_iceberg_ordinary_rows_sql_profile_footer_revision_and_reap
```

The Host graph, current wire schemas, generated registration, 1,124
reviewed A6 exceptions, 2,530 Bun tests and frontend build passed.
The retained UTF-8 and request-decoding exceptions keep their prior
fingerprints. The unclassified Complete projection branch keeps its
budget outcome. The binder's unclassified source-profile failures keep
`icebergCheckedQueryRefused`.

Both Iceberg native feature modes passed 159 tests each. All 38 Worker
test selections and strict Clippy passed. The 3,607 passing observations
match the Delta diagnostics baseline by ID, outcome, ignored reason and
expected panic marker. The one added opt-in case passed in the confined
run.

### A3c Paimon failure evidence

Paimon uses static Developer Detail for classified local requests,
retained member selection, held footer Revision, and row admission.
Preview carries the existing static availability reason at its callback
boundary. The typed SDK short-read refusal gains a fixed explanation.
The footer still forwards the SDK's original adapter failure. Preview
and Query still use the first SDK read failure to select the existing
closed category. [#998](https://github.com/prisena/prisena/issues/998)

| Surface | Observed failure |
| --- | --- |
| Open | The append fixture refuses a non-object request with `privateSchemaMismatch (paimon-open)` and opens successfully on retry. |
| Retained Raw | A missing member ordinal in the append Session keeps `invalidWindow (paimon-raw-member)` at the retained member lookup. |
| Held footer | A mismatched Revision keeps `sourceChanged (paimon-physical-revision)`. The same Session reads the footer with its current Revision. |
| Preview | An unknown append file entry keeps `paimonPreviewFileUnavailable`. A metadata-only Session keeps `unsupported` with the original availability explanation. |
| Query | A primary-key fixture with the unadmitted partial-update profile keeps `paimonRowsUnavailable`. Open still publishes the captured metadata. |

The confined test matches five owned Job log records and the retained Raw
record's Worker Session and Epoch. Both Host detail policies preserve the
same code, subject and origin. The active Query account, source descriptors
and Worker process retire. The short-read wording follows the SDK's typed
producer. Unclassified I/O and engine failures keep their existing
classifications. The A6 scan reports 1,123 exceptions after removal of
the one Preview availability mapping that now carries its static reason.

At source `9bd7f7905` on macOS 27.0.1 arm64, three confined tests passed
with Worker SHA-256
`3b4386095a2fbc9eeaf43de04db17270ed3569e277b83f3ba972ac3fd68e7a74`.

```sh
PRISENA_BUILD_CONFIG=build-configs/paimon-development.json bun run worker:build
paimon_worker="$PWD/target/debug/prisena-default-worker"
PRISENA_SMOKE_WORKER="$paimon_worker" \
  PRISENA_SMOKE_WORKER_SHA256="$(shasum -a 256 "$paimon_worker" | cut -d ' ' -f 1)" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-paimon,query,generate,query-test-controls,developer-detail -- \
  --ignored --test-threads=1 \
  paimon_reports_local_failure_boundaries_with_the_original_accounts \
  paimon_spawned_confined_metadata_navigation_retention_refusal_and_recovery \
  paimon_spawned_confined_query_rows_required_data_refusal_and_same_process_recovery
```

The two native test selections passed 120 and 121 tests. All 38 Worker
selections and strict Clippy passed. The 3,607 passing observations match
the Iceberg diagnostics baseline by ID, outcome, ignored reason and
expected panic marker. The added opt-in case ran in the confined check.
The Host graph, 98 current wire schemas, generated registration, 2,530
Bun tests and frontend build passed.

### A3c Hudi failure evidence

Hudi selects static Developer Detail for a non-object Open request, a
held footer Revision mismatch, a missing COW file slice and a
metadata-only row Session. The held-read paths also describe the SDK's
typed short-read refusal. The original adapter failure keeps priority
in both the footer and the row binder. [#998](https://github.com/prisena/prisena/issues/998)

| Surface | Observed behavior |
| --- | --- |
| Open | A non-object request keeps `privateSchemaMismatch (hudi-open)`. A valid request opens a finite v6 COW fixture. |
| Raw | The Open Document carries the Properties bytes inline. The test reconstructs those exact bytes after releasing the metadata Session. |
| Held footer | A mismatched Revision keeps `sourceChanged (hudi-physical-revision)`. The same Session reads the footer with its current Revision. |
| Preview | An absent slice in the captured COW recipe keeps `hudiPreviewRefused (slice-ordinal)`. A metadata-only Session keeps `hudiCowRecipeUnavailable (captured-metadata-only)`. |
| Query | The metadata-only Session keeps `hudiCowRecipeUnavailable (captured-metadata-only)` at the shared binder. |

The five failed Jobs match their owned log observations under both Host
detail selections. The confined tests observe Query account zero, held
source descriptor retirement and a clean Worker shutdown. The SDK
short-read description follows its typed producer. Unclassified engine
and I/O failures keep their existing classifications. A6 still matches
1,123 exceptions. The `native-policy` budget mapping keeps its
classification and its enclosing expression has an updated fingerprint.

At source `ce6e10b56` on macOS 27.0.1 arm64, three confined tests passed
with Worker SHA-256
`c472fedd99697e0ef15807f0df11eb396ad609084b1da0055d3b8719fd690066`.

```sh
PRISENA_BUILD_CONFIG=build-configs/hudi-development.json bun run worker:build
hudi_worker="$PWD/target/debug/prisena-default-worker"
PRISENA_SMOKE_WORKER="$hudi_worker" \
  PRISENA_SMOKE_WORKER_SHA256="$(shasum -a 256 "$hudi_worker" | cut -d ' ' -f 1)" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-hudi,query,generate,query-test-controls,developer-detail -- \
  --ignored --test-threads=1 \
  hudi_reports_local_failure_boundaries_with_the_original_owners \
  hudi_spawned_confined_worker_reads_the_held_base_file_footer_and_recovers \
  hudi_spawned_worker_captures_active_metadata_refuses_unsafe_members_and_recovers
```

Both Hudi native test selections passed 236 tests each. All 38 Worker
selections and strict Clippy passed. The 3,607 passing observations
match the Paimon diagnostics baseline by ID, outcome, ignored reason
and expected panic marker. The added opt-in case ran in the confined
check. The Host graph, current wire schemas, generated registration,
2,530 Bun tests and frontend build passed.

### A4: the contract

[#994](https://github.com/prisena/prisena/issues/994) ships the private
failure fields, the generated WebView contracts and the native log
commands. The product Host strips Developer Detail before caching a
Job snapshot or returning a retained projection failure. The Worker uses
the accepted local source or source-free generation authority to decide
whether to send it. This also applies to the four combinations of product
and development Host and Worker. Log reads and manual export use the
invoking Window's native Job or Session ownership and its exact epoch.

Verification on macOS 27.0.1: 1,178 Rust unit tests, 2,514 Bun tests,
10 paired product Worker checks and the paired development policy check
passed. The maximum marked failure passed both retained projection reply
paths. The development WKWebView smoke opened the canonical Parquet fixture,
returned 6,000 rows through the default Query, and showed a genuine failed
cast Run with partial metrics and the stable failure code. The Workbench
details and log view are part of A5.

One pull request carries every contract change of this plan, so the paired
rebuild and the regenerated files are paid once.

- `format_worker.proto`: `JobFailure` gains `origin` and `developer_detail`
  (`message`, `truncated`); regenerate with the pinned protoc and update the
  descriptor hash as [BUILD.md](BUILD.md#build-identity) states.
- `failure.rs`: `OperationFailureV1` gains `origin` (printable ASCII, at
  most 160 bytes) and `developer_detail`. A snapshot over 64 KiB loses its
  Developer Detail first and marks that omission independently. The
  existing `detailOmitted` continues to describe the Operation Diagnostic.
  Test the widest encoded marked projection status through the real lane.
- The runtime states the origin always, and the Developer Detail only when
  compiled with `developer-detail` and only for a local or source-free
  operation (D3). The Host independently verifies the application's
  selection and accepted operation provenance before exposing detail.
- `scripts/build-selection.ts` accepts an optional `developerDetail`
  (default false) that every `*-development.json` sets;
  `tests/build-selection.test.ts` asserts the product default never does.
  The Worker feature joins the allowed list and the development selection of
  `scripts/check-default-worker.sh`.
- `StartupAdmissionDiagnosticCode` gains `WorkerExited`, with the subject
  `status-<n>` or `signal-<n>`, published beside the existing diagnostic.
- `host_api.rs` and `job_events.rs` forward both fields. Two commands,
  `read_worker_log` (one bounded window after a sequence number) and
  `export_worker_log` (a save panel, as the performance capture uses), with
  their types in `prisena-schemas`. Neither adds a Tauri permission.
- `bun run wire:write`; the Browser Mock recordings stay valid because the
  fields are optional.

### A5: the Workbench

- `WorkbenchFailure` replaces `QueryFailure` and the failure strings. The
  shared normalizer carries the message, code, subject, Job, Worker binding,
  origin, diagnostic, Developer Detail and omission.
- The Opening Tab, Document page, rows, Preview, outline and Generation
  failure states and their actions carry it (`workspaceState.ts:200`,
  `documentState.ts`, `workspaceActions.ts`).
- A shared `FailureDetails`, extracted from `QueryFailureAlert.tsx`, is used
  by `OpenAttemptProgress.tsx`, `DocumentRenderer.tsx`, `PreviewToolView.tsx`
  and `GenerationTabPage.tsx`: code and subject, Job, origin, diagnostic,
  Developer Detail under its own label, a Copy action and a link to the
  Worker Log.
- `WorkerAvailabilitySummary.tsx` lists a Worker's recent log lines in
  bounded windows and offers the export.
- Prose for the shared codes a reader can meet, in `src/i18n/en.ts`; a
  plugin's own codes in its `i18n/en.ts` under `failure.<pluginId>.<code>`,
  which keeps catalogs disjoint. An unknown code shows as it does today.
- A recorded failed Open joins the Browser Mock. System, light, dark and
  minimum-window checks apply; the Editor Window projection is checked to
  carry the failure object.

The recording is `test-data/mock/documents/parquet/open-failed.json`. Build
a paired Parquet development Worker, then run the recorder from the root:

```sh
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run worker:build
PRISENA_RECORD_FAILED_OPEN_ONLY=1 cargo test --locked -p prisena-default-worker \
  --lib --no-default-features --features plugin-parquet,query \
  host_query_tests::record_browser_mock_payloads -- --ignored --exact
```

In `bun run dev:browser`, open `http://localhost:1420/?mockOpen=failed` and
use the local file picker action. The recorded failure displayed at 400 ×
270 in System, Light and Dark, with a keyboard-operable disclosure.

On macOS, a paired Parquet development build showed `parquetCaptureFailed`
for the four-byte fixture. The same Job and origin survived moving the
failed Tab to an Editor Window. Copy included the origin and Developer
Detail. The log opened on the original Epoch and showed the failed Job
record. **Export log…** opened the native save panel. The desktop locked
before the save selection completed. A native regression passed through
the export encoder and file writer, read back the JSON and checked the
attempt and Epoch and the absence of another Window's Job. See the
[native smoke procedure](LOCAL_ACCEPTANCE.md#workbench-failure-details-and-worker-log).

The 400×270 paired B4b test App completed the native Save workflow on
2026-11-18. A two-line CSV with duplicate Header names produced
`csvContractViolation (header)` in the Workbench. Failure details opened
the related Job's log at attempt 2 and epoch 2. **Export log…** saved
`prisena-worker-log-v1` JSON with the same Job, code, subject and epoch.
The file SHA-256 was
`9aafb8996f430bf1021fed68160750c4da71d555767592a744065350a52e61a1`.

### A6: keeping it

[#996](https://github.com/prisena/prisena/issues/996) adds
`bun run failure-causes:check` to `verify-local.sh`. It keys each recognized
site to one exception. Replacing a site with an unrelated site yields both
a stale entry and a new finding. The first scan records 1,124 sites,
including the existing producer audit queue. That count is for the
documented syntax and source scope. The original audit counts stay
historical estimates.

[Diagnose a failing operation](PLUGINS.md#diagnose-a-failing-operation)
explains how to correlate a Job or retained projection with its Worker
and find the producer. The paired development run built
`target/debug/prisena-default-worker` and verified 3 of 3 chosen symptoms
with correlated origins (short Parquet footer, invalid retained projection
limit and failed SQL cast). A5 also traced the short-footer case through
the native Workbench. This sample measures how often these exercised
failures can be traced to a mapping site.

For plugin-owned tests, the test registration baseline uses the first
Avro and Paimon Host-path suites ([#691](https://github.com/prisena/prisena/pull/691),
[#749](https://github.com/prisena/prisena/pull/749)). Each added a shared
Worker test file and changed `host_query_tests.rs` and
`host_query_tests/operation_conformance.rs` (3 shared test files). The
build feature and generated catalog belong to plugin registration. B3
will measure the same test-only count for the next plugin-owned cohort.

## Stage B: one plugin, developed alone

### B1: the harness crate

[#999](https://github.com/prisena/prisena/issues/999) moves the Host and
transport wiring of `HostedPlugin` and `spawned_worker.rs` into
`crates/prisena-plugin-harness`, an unpublished development crate:

- in process: a Worker runtime adapter and its catalog served over connected
  streams and registered with a `prisena-core` Workbench;
- spawned: a built Worker binary described and started through
  `FormatCapabilitySupervisor`;
- for both: Open of a file or a table root, retained projections, rows,
  Preview, Query and Generate, each returning its decoded result or its
  terminal failure.

The Worker crate's development wrapper passes the real catalog and runtime
adapter after assembly. The Parquet native crate's independent test uses
the confined mode. It exercises decoder refusal, successful attachment and
explicit File Session release. See [Host-path tests in a plugin](PLUGINS.md#host-path-tests-in-a-plugin).
The Worker matrix covers the same four feature modes of each of nine
plugin selections and the two combined selections. The existing Worker
test registrations and fixture routes keep their test identities and
feature gates.

The first B1 draft passed the harness shutdown tests, independent confined
Open and ten paired Parquet development Worker tests. Its scoped matrix
recorded 3,601 passing observations across all 38 test and strict Clippy
selections after excluding the four Captured Copy cases described under
[A3a](#a3-failure-origin-and-cause-in-the-worker).
[#1027](https://github.com/prisena/prisena/pull/1027) updated main's tests to
exercise the actual local catalog. The integrated source `b8d402831`
passed the unfiltered `bun run default-worker:check` on macOS 27.0.1
on 2026-11-17. All 38 Worker test and strict Clippy selections ran,
with 3,607 passing Worker test observations. Per-selection test IDs and
outcomes match the earlier scoped cohorts, with the local Parquet
admission regression and the three A3b smoke registrations in their
respective selections. The four Captured Copy cases retain their remote
source scope in the record for #1027.

The same source passed two harness and 218 Worker-runtime unit tests,
strict harness/runtime Clippy, the Host and registration checks, and
the A6 gate. A paired Parquet development Worker passed the independent
plugin-owned Open and all ten confined Worker checks. Those checks include
result acknowledgement, cancellation, Query, retained projections,
Worker loss and cleanup.

### B2: the command line

[#1000](https://github.com/prisena/prisena/issues/1000) adds the
[`prisena-plugin` CLI](PLUGINS.md#run-a-plugin-from-the-terminal).
`bun run plugin` builds the selected Worker and harness tool with the
locked graph. The CLI recognizes local input through the Host and accepts
both standalone files and table directories. An explicit plugin still
uses the admitted local source shape and descriptor route. One invocation
runs Open and ordered Page, Rows or SQL steps on one Session. The report
includes bounded result samples, the real Worker binding and scoped
failure evidence. Deadlines and Ctrl-C use Host cancellation and
supervisor cleanup. The bundle contains the Worker sidecar.

On macOS 27.0.1 the Parquet development command opened the fixture, read
one projected Row Group page, returned three Preview rows and queried a
count of 6,000. The Delta ordinary directory returned its 40 active rows
through SQL. Iceberg explicitly opened the selected JSON metadata within
its directory and projected Schema. The two native CLI tests exercised
invalid paths and plugin selection, public and development failure
evidence, a refused write, timeout, Ctrl-C and Worker exit. They verified
the affected Query Job and checked the actual reap and scratch removal
after each interrupted attempt. The Bun launcher also returned 130 with
its Query Job after Ctrl-C.

At source `53a072d10`, all 38 unfiltered Worker test and strict Clippy
selections passed with 3,607 passing Worker test observations. The paired
Parquet development artifact passed the ten Host/Worker checks and the
independent plugin-owned Open with its decoder refusal and Session release.
The Host's 155 unit tests, CLI/harness unit and strict checks, 2,517 Bun
tests, frontend build, A6, registration and Host graph checks also passed.

### B3: plugin-owned tests

- `scripts/format-plugins.ts` renders one generated include in the Worker
  crate's test tree: for each plugin with
  `plugins/formats/<id>/native/host_tests/mod.rs`, a module behind
  `plugin-<id>` and its conformance driver. `format-plugins:check` fails on
  drift.
- The format-named files of `host_query_tests/`, the inline `csv_documents`
  and `parquet_documents` modules and each `Driver` of
  `operation_conformance.rs` move to their plugin, with history kept. They
  may use the harness and one documented support module. Tests that reach
  Worker internals stay.
- Order: CSV, Avro, ORC, Parquet, DuckDB, Paimon, Hudi, Delta, Iceberg, one
  pull request each or in small groups. Match the pre/post test IDs,
  fixtures, feature/target gates and ignored status. D6 keeps the Snapshot
  tests in the Worker through the Delta migration.

#### B3a: CSV pilot

[#1001](https://github.com/prisena/prisena/issues/1001) adds the
[plugin-owned Worker test registration](PLUGINS.md#host-path-tests-in-a-plugin).
The generated test module consumes the declared plugins'
`native/host_tests/mod.rs` entries. It uses the same Cargo feature as the
compiled adapter and supplies each registered conformance driver to the
existing catalog comparison.

The six Document tests moved from `host_query_tests::csv_documents` to
`plugin_host_tests::plugin_csv::document`. Their normalized IDs are the
function names below. Each is a regular Worker unit test.

| Normalized ID | Worker gate | Fixture and assertion |
| --- | --- | --- |
| `csv_open_returns_a_validated_document_with_its_revision` | `plugin-csv` | `csv-standard-v1.csv`, validated overview and pages, counts and source Revision |
| `csv_schema_page_projects_the_inferred_columns` | `plugin-csv` | Standard CSV, retained Schema column types and nullability |
| `csv_preview_returns_a_rows_frame_of_typed_values` | `plugin-csv` | Standard CSV, Arrow values, null cell and EOF window |
| `csv_query_counts_rows_through_the_host_api` | `plugin-csv,query` | Standard CSV, count and filtered Arrow values |
| `csv_open_refuses_a_table_member` | `plugin-csv` | Standard CSV with a table-member request, typed source refusal |
| `csv_reads_refuse_a_changed_file` | `plugin-csv` | Temporary CSV appended after Open, Preview refuses the Revision change. Query does the same with `query` |

The old `operation_conformance` CSV driver maps to
`plugin_host_tests::plugin_csv::conformance::driver`. It retains the
standard CSV Open, `csv.schema.v1` column assertions,
`csv.preview.v1` Arrow value assertions and the `query`-gated
`csv.query.v1` count. The assembled catalog comparison still checks for
missing cases. The two generated local callback probes keep their IDs
under `generated_local_callback_tests` and exercise the Worker's private
assembly.

On macOS 27.0.1, source `a1029501c` passed the full
`bun run default-worker:check` matrix, including tests and strict Clippy.
All 38 Worker test selections matched the B2 baseline by normalized ID,
result and ignored status, with 3,607 passing observations across selections.
The four CSV Worker selections cover Query and Generate independently and
together. The confined CSV CLI opened the standard fixture, projected its
Schema, returned two Preview rows and reported a SQL count of two.
The plugin generator check and its 20 tests, all 2,518 Bun tests, the
frontend build, the engine-free Host graph and the A6 gate also passed.

#### B3b: Avro and ORC

[#1002](https://github.com/prisena/prisena/issues/1002) moves each format's
tests in a separate pull request.

##### Avro

The generated entry compiles `plugins/formats/avro/native/host_tests/` with
`plugin-avro`. The Document test prefix changes from
`host_query_tests::avro_documents` to `plugin_host_tests::plugin_avro::document`.
The normalized IDs retain the function names below.

| Normalized ID | Worker gate | Fixture and assertion |
| --- | --- | --- |
| `rich_row_assertions_accept_permuted_enum_dictionary_keys` | `plugin-avro` | Generated rich OCF, three rows in two Blocks. Query or Preview supplies the batch. Remapped dictionary keys still resolve to the correct symbols. |
| `rich_row_assertions_reject_wrong_enum_symbol_after_key_remapping` | `plugin-avro` | Same batch with a wrong symbol. Expects a panic containing `category symbol for row ID`. |
| `rich_row_assertions_reject_null_enum_symbol_after_key_remapping` | `plugin-avro` | Same batch with a null symbol. Expects a panic containing `category dictionary value is null`. |
| `avro_host_preview_keeps_dense_union_across_decoder_batches` | `plugin-avro` | Generated 1,025-row rich OCF. Checks nested columns, dense union values in Preview across Blocks and the empty window at EOF. |
| `avro_host_query_keeps_dense_union_across_decoder_batches` | `plugin-avro,query` | Same OCF. Ordered Query claims IDs 1,023 through 1,025 and checks Arrow types and fixture values across 15 columns. |
| `avro_host_live_reads_refuse_change_but_retained_schema_survives` | `plugin-avro` | Generated rich OCF overwritten after Open. Retained Schema and Blocks agree with their earlier projections. Preview and both Bytes views refuse the Revision change, as does Query when enabled. |
| `avro_host_recursive_writer_keeps_open_and_retained_schema` | `plugin-avro` | Generated OCF with a recursive Writer Schema. Open reports the recursion, the retained Schema validates and Preview returns `avroReadFailed`. |

The conformance driver moves to `plugin_host_tests::plugin_avro::conformance`.
It opens `avro-demo-v1.avro` with `avro.open.v1` and exercises the same cases
against the compiled catalog.

| Operation | Class and additional gate | Assertion |
| --- | --- | --- |
| `avro.schema.v1` | Retained projection | Schema, Header and Writer JSON pages validate and contain blocks. |
| `avro.blocks.v1` | Retained projection | Two inventory rows, both Block details and the first Outline item. |
| `avro.block-bytes.v1` | Live read | The stored window matches the tracked source. The decoded window matches a generated null-codec payload. The stored view alone shows its file offset. |
| `avro.preview.v1` | Live read | Offset, limit, total and the rich Arrow row assertions for IDs 2 and 3. |
| `avro.query.v1` | Engine execution, `query` | Count, scalar and nested sums, join sum and the rich Arrow row assertions for the three ordered rows. |

The ignored `avro_reports_truncated_header_and_out_of_scope_block_reads`
test keeps its `host_query_tests::spawned_worker::avro_failure_smoke` module.
It uses the private spawned supervisor and Window Job lookup to correlate both
failures with their Worker Epoch. The cross-plugin recorder retains the Avro
recording case. The move updates three handwritten shared test files and the
generated entry. Additional cases that use the existing support functions live
in the plugin.

On macOS 27.0.1, source `48e07867f` passed the Avro native and SDK tests,
strict Clippy, and all 38 Worker selections. The shared test changes caused
`bun run default-worker:check --plugin avro` to select the full matrix.
With the Avro Document prefix normalized, test IDs, outcomes, ignored reasons
and expected panics matched B4a, with 3,607 passing observations. The Avro
selections ran six moved tests without Query and seven with Query. A reused
artifact from a temporary checkout caused one initial file lookup failure.
Rebuilding the SDK and Avro test artifacts fixed the lookup and the original
failing test passed both alone and in the matrix.

The confined Avro diagnostic test, Arrow Avro source inventory, generated
registration, all 2,529 Bun tests, frontend build, Host graph and A6 gate
also passed.

##### ORC

The generated `plugin-orc` entry supplies
`plugin_host_tests::plugin_orc::conformance::driver` to the shared
`every_compiled_operation_has_a_successful_semantic_fixture` test in
`host_query_tests::operation_conformance`. The missing-case probe
`coverage_rejects_a_catalog_operation_without_a_fixture` checks the same
driver against the compiled ORC catalog in ORC-only selections. Its expected
panic remains the fixture-coverage assertion.

The driver opens `orc-inspection-v1.orc` using `orc.open.v1`. Each case
retains its operation key, execution class and Worker feature conditions.

| Operation | Class and additional gate | Fixture and assertion |
| --- | --- | --- |
| `orc.schema.v1` | Retained projection | Basic fixture. The validated Schema has tree rows. |
| `orc.stripes.v1` | Retained projection | Basic fixture. Two inventory rows, first Outline item and a nonempty Stripe page. |
| `orc.columns.v1` | Retained projection | Basic fixture. The Stripe 0 Column 1 page has one table row. |
| `orc.streams.v1` | Retained projection | Basic fixture. Stripe 0 Stream 0 offers one three-byte view at file offset 3. |
| `orc.stream-bytes.v1` | Live read | Basic fixture. Window 0 validates and contains the three bytes `fe0204`. |
| `orc.stream-detail.v1` | Live read | Opens `orc-index-v1.orc` in its own Session. Checks two decoded entries, position values, word and UTF-8 Bloom bitmaps, and completed detail. |
| `orc.preview.v1` | Live read | Basic fixture. Offset 1 and limit 2 return IDs 2 and 3 across the Stripe boundary, with total 4. |
| `orc.query.v1` | Engine execution, `query` | Basic fixture. Count 4, ID sum 10 and self-join sum 20. |

The ignored `orc_reports_corrupt_open_and_out_of_scope_stream_reads` test
uses the private Supervisor and Window Job lookup in
`host_query_tests::spawned_worker::orc_failure_smoke`. The multi-plugin
recorder owns the ORC recording case. The ORC move edits the shared driver
lookup and regenerates the test entry using the existing support interface.

On macOS 27.0.1, source `2dcef58ca` passed the ORC native and SDK tests,
strict Clippy and all 38 selections of `bun run default-worker:check`.
All four ORC Worker selections passed the successful conformance case and
the expected-panic missing-case probe. Comparing the full matrix to the
Avro migration baseline matched every test ID, outcome, ignored reason and
expected panic, with 3,607 passing observations. The confined ORC diagnostics
test, ORC source inventory, generated registration, all 2,529 Bun tests,
frontend build, Host graph and A6 gate passed.

#### B3c: Parquet

[#1003](https://github.com/prisena/prisena/issues/1003) registers
`plugins/formats/parquet/native/host_tests/mod.rs` with `plugin-parquet`.
The normalized IDs use the function names below. Each module moves from
`host_query_tests` to `plugin_host_tests::plugin_parquet`: `parquet_documents`
becomes `document`, `parquet_page_bytes` becomes `page_bytes`, and the root
metadata Query test joins `metadata_query` under the existing `query` gate.

| Normalized ID | Module | Additional gate | Fixture and assertion |
| --- | --- | --- | --- |
| `parquet_document_walk_reaches_page_detail_and_row_group_rows_through_the_host_api` | `document` | — | `prisena-demo.parquet`. Validated landing, Row Group, Column Chunk and Page links lead to live Page detail and three rows in a 500-row Group. |
| `parquet_schema_catalog_and_field_pages_project_through_the_host_api` | `document` | — | Demo fixture. Schema has 19 tree rows, nested field evidence and links to its Row Group and Column Chunk. Checks the field's final page window and a refused Schema window. |
| `parquet_rows_windows_annotate_row_and_page_ownership` | `document` | — | Demo fixture. A file window crosses Row Groups and a Column Chunk adds Page and row-position annotations. When the Dictionary Page returns an empty schema and zero rows, the test checks the typed reason. |
| `parquet_outline_lists_row_groups_column_chunks_and_pages_lazily` | `document` | — | Demo fixture. Deferred Outline reads walk the 12 Row Groups to Chunk and Page entries and load Schema children separately. |
| `parquet_quick_look_accounts_project_from_the_retained_session` | `document` | — | Demo fixture. A Quick Look block opens the target account with complete coverage and rows. |
| `parquet_projections_refuse_conflicting_requests` | `document` | — | Demo fixture. A request combining a physical Page selection with Outline and an unknown Row Group request both fail. |
| `every_window_of_a_page_reads_the_files_own_bytes` | `page_bytes` | — | Generated 12,000-row SNAPPY file. Joins stored windows against the original file and checks the decoded view's length and first window. Invalid grid, view and Page requests fail. |
| `a_failed_or_canceled_read_leaves_the_session_readable` | `page_bytes` | — | Same generated file. Insufficient decode budget returns `readByteLimit`. Stored window reads continue after the failure and cancel attempts. A late cancel preserves its completed result. |
| `a_file_changed_after_open_is_not_read` | `page_bytes` | — | Appends to the generated file after Open. The next stored-byte window returns `sourceChanged`. |
| `parquet_metadata_queries_count_from_the_retained_rows_and_keep_the_revision` | `metadata_query` | `query` | Disposable copy of the demo fixture. Counts 888 Pages using `PlaceholderRowExec`, projects Page and compressed-byte columns, then refuses the changed Revision. |

The conformance driver opens `prisena-demo.parquet` with `parquet.open.v1`.
The compiled-catalog runner uses the same fixture, routes and decoder
assertions through the generated `plugin-parquet` entry. The shared runner
checks `parquet.recognize` as the catalog's Control operation outside the
Job fixture map.

| Operation | Class and additional gate | Assertion |
| --- | --- | --- |
| `parquet.schema.v1` | Retained projection | The Schema tree contains 19 rows including the borough field. |
| `parquet.row-groups.v1` | Retained projection | First three Groups of 12, a continuation and the first Outline item. |
| `parquet.column-chunks.v1` | Retained projection | Three of the first Group's 15 Chunks and its first Outline item. |
| `parquet.pages.v1` | Retained projection | The vendor ID Chunk and the first Page's deferred detail and Outline references. |
| `parquet.quick-look.v1` | Retained projection | Target account with 12 rows, 15 columns, cells and a layout. |
| `parquet.preview.v1` | Live read | Offset 1, limit 2, total 6,000 and vendor IDs 2 and 3. |
| `parquet.page-bytes.v1` | Live read | First stored window matches the file starting at the Chunk's dictionary or data Page offset from the footer. |
| `parquet.page-introspect.v1` | Live read | Completed Page detail contains a Bytes block. |
| `parquet.query.v1` | Engine execution, `query` | Counts data and metadata tables, checks the Row Group row sum and joins Pages to Column Chunks. |
| `parquet.generate.v1` | Generation, `generate` | Claims the result for a disposable destination and reads the five rows and schema of the published `region.parquet`. |

The Worker suite owns transport, Query controls and read-only planning,
resource and preparation fences, process supervision, and the Captured Copy
authority probe. The shared probes inspect runtime preparation and result
ownership, the supervisor's Worker Epoch and Window Job evidence, or the
connection's preparation boundary before descriptor delivery. The
multi-plugin recorder owns the Parquet recording case. The format-owned
`spawned_host::open_through_confined_worker` test runs in the Parquet native
crate against a built Worker.

On macOS 27.0.1, source `663a3d939` passed all 38
`bun run default-worker:check` selections, strict Clippy, 22 Parquet native
tests in each feature mode and 189 SDK tests. The four Parquet Worker
selections ran nine moved tests without Query and ten with Query. Normalized
test IDs, outcomes, ignored reasons and expected-panic markers matched the
B3b baseline, with 3,607 passing Worker observations.

The confined plugin Open passed its decoder refusal, Session claim and
release checks. The paired Worker group passed all ten tests after supplying
`PRISENA_RESOURCE_PRESSURE_FIXTURE` to the Sort spill probe. The initial run
without that input stopped in the spill probe's fixture lookup. Generated
registration, 2,529 Bun tests, frontend build, the Host graph and the A6 gate
also passed.

#### B3d: DuckDB

[#1004](https://github.com/prisena/prisena/issues/1004) registers the
`plugin-duckdb` test entry. The entry compiles its fixture and test modules
on macOS and returns no driver on other targets. The normalized identifiers
retain the function names below. Five Open tests move from
`host_query_tests::duckdb_documents` to
`plugin_host_tests::plugin_duckdb::document`. The selected-table Preview moves
from `host_query_tests::duckdb_documents::row_jobs` to
`plugin_host_tests::plugin_duckdb::preview` under its existing `query` gate.

| Normalized ID | Additional gate | Fixture and assertion |
| --- | --- | --- |
| `declared_some_open_rejects_a_plain_fd_then_real_workbench_lease_publishes_original_metadata` | — | Disposable copy of `duckdb-metadata-small.duckdb`. A plain FD with a read lock fails typed delivery. Real Open publishes the delivered Revision, quoted catalog names and a valid table route. Releasing the Session permits a writer while the copied metadata stays readable. |
| `each_exact_wal_sibling_and_a_real_writer_refuse_before_adapter_then_recover` | — | Same fixture. Each named recovery sibling and an active writer refuse before the adapter. A clean Open recovers and releases the source. |
| `issued_real_source_alias_keeps_the_ofd_after_session_owner_release_until_its_last_drop` | — | Same fixture. Actual issued descriptor aliases keep the original lease after Session release until the last alias drops. |
| `actual_open_publication_budget_refusal_drops_only_the_new_native_source_and_recovers` | — | Two fixture copies and one allowed process Session. The refused second Open releases its lease, preserves the first catalog and recovers after the first Session releases. |
| `canceled_real_job_reaches_the_actual_open_source_fence_and_publishes_no_session` | — | Pauses an actual Open at the adapter fence. Cancellation leaves no result or Session and permits a writer. |
| `actual_selected_preview_observes_offsets_empty_eof_and_rejects_invalid_windows` | `query` | Resolves the actual table ordinal, returns ID 2 at offset 1, checks EOF and the frame bound, refuses bad windows and a view, then verifies FD and writer retirement. Its ordinary Host setup uses the same compiled factory and assembly as the former observers for this Open and Preview path. |

The generated conformance driver opens `duckdb-metadata-small.duckdb` with
`duckdb.open.v1`. The shared runner checks Recognition as the Control
operation, then checks the Job fixture map against the compiled catalog.

| Operation | Class and additional gate | Assertion |
| --- | --- | --- |
| `duckdb.catalog.v1` | Retained projection | Two schema names, four qualified relations with complete quoted identifiers, one view and unavailable row counts. |
| `duckdb.preview.v1` | Live read | A retained ordinal selects the parent table. Offset 1 and limit 2 return IDs 2 and 3 with an unknown total. |
| `duckdb.query.v1` | Engine execution, `query` | A three-relation join with quoted schema and table names returns a count of three and names the bound relations. |

Five private probes keep their source file in the Worker. Their prefix
becomes `host_query_tests::duckdb_rows_tests` with the original
`plugin-duckdb`, macOS and `query` gates. They wrap Worker assembly and the
runtime to observe the Query account and injected lifetime events.

| Normalized ID | Private evidence |
| --- | --- |
| `actual_query_job_witness_rejects_missing_foreign_task_window_and_session_then_recovers` | Injected Job witness, TaskContext, Window and Session faults, real binding and account observations. |
| `actual_native_queries_join_quoted_schemas_defaults_nulls_and_detach_run_bytes` | Native join semantics, actual binding retirement and detached Run bytes after source release. |
| `actual_shared_query_refuses_writes_and_keeps_frozen_result_cell_row_and_frame_bounds` | Shared read-only planning, frozen result limits and the observed Query ledger. |
| `actual_final_source_guard_cancellation_and_mutation_refuse_publication_then_recover` | Pauses the actual final source guard, observes terminal refusal and recovers. |
| `escaped_real_native_buffer_keeps_original_payment_until_actual_runtime_faults_epoch` | Escapes a real native Arrow buffer and observes the original account and Epoch fault. |

The document tests, conformance runner and private row probes share one
process-local native-capacity mutex. The ignored `duckdb_failure_smoke`
stays in the supervisor tests for its Epoch and Window Job evidence. The
multi-plugin recorder still owns the DuckDB recording case.

On macOS 27.0.1, source `3ae99967d` passed 34 DuckDB adapter tests, the SDK
tests, all 38 `bun run default-worker:check` selections and strict Clippy.
The four DuckDB selections passed 54 tests without Query and 60 with Query.
Normalized Worker test IDs, outcomes, ignored reasons and expected-panic
markers matched the B3c baseline, with 3,607 passing observations.

The confined DuckDB diagnostics test passed with the development build.
The native source inventory and locked graph verified `libduckdb-sys 1.20000.0`,
DataFusion 55.1.0 and Arrow 59.3.0. A standalone Rust generator regression
exercised both branches of the optional driver contract using a synthetic
target flag. Generated registration, all 2,530 Bun tests, frontend build,
Host graph and A6 gate passed.

#### B3e: Paimon

[#1005](https://github.com/prisena/prisena/issues/1005) adds the generated
`plugin-paimon` test entry. The normalized IDs use the function names below.
The old prefix `host_query_tests::paimon_documents` becomes
`plugin_host_tests::plugin_paimon` for the migrated tests. Root cases join
`document`. The file Preview, footer and ordinary Query cases keep their
module names. `query_tests::metadata_table_tests` becomes
`metadata_table_tests`. Query and metadata-table cases keep the `query` gate.

| Normalized ID | Module | Fixture and assertion |
| --- | --- | --- |
| `paimon_real_jobs_capture_metadata_and_advertise_finite_append_queries` | `document` | Standard append, PK MOR and DV. Checks selected Snapshots, active files, Query columns and metadata pages. |
| `paimon_fixed_snapshot_ignores_stale_hints_and_unreferenced_new_schemas` | `document` | Standard append with a stale latest hint and unreferenced Schema 9. The Revision and selected Snapshot 2 and Schema 0 agree across Opens. |
| `paimon_retained_pages_need_no_source_and_malformed_selected_latest_never_falls_back` | `document` | Retained Files survives deleted manifests. A malformed selected Snapshot fails a later Open without a result. |
| `paimon_required_member_change_after_covered_preparation_refuses_publication` | `document` | The adapter fence observer rewrites selected Snapshot 2 after preparation. Open fails `sourceChanged` and publishes no result. |
| `paimon_empty_without_snapshot_is_a_separate_recipe_and_selected_symlinks_refuse` | `document` | No-Snapshot append has absent Snapshot and zero files. A symlinked selected Schema fails Open. |
| `paimon_append_rows_name_their_files_and_each_files_page_reads_its_own` | `file_preview_tests` | Partitioned append. Whole-table rows name their four files. Each file window matches the selected rows and annotation. An unknown entry refuses and the same Session recovers. |
| `paimon_primary_key_rows_stay_whole_table` | `file_preview_tests` | Standard PK MOR. The merged Preview has no file annotations; a file page offers no rows and a file request refuses. |
| `paimon_file_preview_follows_its_source` | `file_preview_tests` | Append. A changed held data file refuses the file window; fresh Open reads it again. |
| `paimon_held_footers_read_only_metadata_of_every_held_file_and_lead_back_to_it` | `footer_host_tests` | Standard append, MOR and DV. Reads each held footer's metadata without data bytes and checks navigation and actual Task/account retirement. The FD observation runs on macOS. |
| `paimon_held_footer_refusals_fail_alone_and_the_same_session_recovers` | `footer_host_tests` | Append. Bad selectors, a foreign Revision, schema mismatches and a released Session refuse. Valid reads recover after each active-Session failure. |
| `paimon_held_footer_refuses_a_changed_file_or_required_member_and_a_new_open_recovers` | `footer_host_tests` | Append. Changed held data and metadata Required members refuse; fresh Open reads a valid footer. |
| `paimon_held_footer_cancel_has_no_result_and_the_same_session_recovers` | `footer_host_tests` | Append. A paused actual footer Job cancels without output and releases its funded observations before another read. |
| `paimon_query_actual_jobs_preserve_append_duplicates_and_fresh_sql_semantics` | `query_tests` | Standard append. Ordinary Queries retain duplicates and verify count, filter, projection, joins and fresh results. |
| `paimon_query_actual_jobs_cover_real_empty_extrema_id_order_and_manifest_partition_values` | `query_tests` | Official append-read oracle with empty, empty-commit, append and partitioned tables. Reordered declared IDs and a disposable physical partition mutation exercise manifest values. |
| `paimon_query_normal_factory_merges_mor_and_applies_dv_before_sql` | `query_tests` | Standard PK MOR and DV with their oracle. Normal factory SQL observes merged rows for projection, filtering, limit and count. |
| `paimon_query_unsupported_pk_profiles_refuse_rows_without_losing_inspection` | `query_tests` | MOR and DV set `partial-update`; Query refuses rows and retained Files still projects. |
| `paimon_query_required_data_change_and_replacement_refuse_but_pages_and_worker_recover` | `query_tests` | Append data mutation and replacement refuse Query. Retained Files agree, and fresh Open on the same Worker counts four rows. |
| `paimon_query_selected_data_symlink_aborts_open_instead_of_falling_back_to_metadata` | `query_tests` | A symlinked selected Parquet member fails Open with no result. Fresh append Open and Query recover. |
| `paimon_metadata_tables_state_the_retained_recipe_beside_data_and_retire_their_payments` | `metadata_table_tests` | Append and MOR. The four metadata tables match retained declarations and Query evidence, including the UTC timestamp type and ledger retirement. |
| `paimon_metadata_tables_follow_data_source_changes_and_refused_rows` | `metadata_table_tests` | Metadata Query refuses changed Required data and recovers after a fresh Open. A refused PK row scope publishes no metadata Query tables. |

The driver opens `paimon-standard-v1/append` through `paimon.open.v1` and
supplies the existing cases below. The shared catalog test checks Recognition
separately as the Control operation.

| Operation | Class and additional gate | Assertion |
| --- | --- | --- |
| `paimon.page.v1` | Retained projection | Schema field link, both active files and Snapshot, manifests, index and Raw pages. |
| `paimon.physical.v1` | Live read | Follows one held-file footer link and observes two rows, one Row Group, metadata bytes and zero data bytes. |
| `paimon.preview.v1` | Live read | Offset 0, limit 100, four rows and the original duplicate append row. |
| `paimon.query.v1` | Engine execution, `query` | Counts four rows of `data` and reads `snapshots`, `schemas`, `manifests` and `files`. |

The 37 retained tests keep their Worker IDs and original feature, target and
ignore gates. They include the isolated resource/runtime cases below.

| Worker cases | Count and gate | Evidence they own |
| --- | --- | --- |
| Confined metadata navigation | 1, ignored | Real Supervisor, descriptor admission and the process surviving recovery. |
| Query module root | 6, `query`, including one ignored | Runtime probes observe the actual Task, cancellation, final Required fence and native result encoding. The same module owns the shared read-only guard and confined Query lifecycle checks. |
| FD probes | 2, `query`, macOS | Actual kernel descriptor peaks, source-gate cancellation, unwind and recovery. |
| PK Query and its boundary modules | 24, `query` | Instrumented merge with original P/W and actual Task, literal rows, DV and logical/empty boundaries, terminal failures and alias retirement. |
| Instrumented Preview | 4, `query` | Actual Preview profile, source Job observations, cancellation and Required fences. |

The ordinary Query tests inspect the existing assembled Query ledger. The
Open fence observer uses Paimon's existing test-support hook, and the
held-footer observer reads its original account and Task at the SDK
adapter callback. The private probes use direct Worker assembly, runtime
injection or Supervisor access. The read-only guard test uses the ordinary
harness and checks shared Worker Query policy. Both suites share fixture
and receipt helpers. The multi-plugin Browser Mock recorder owns the
recording path.

On macOS 27.0.1, source `950aa215b` passed 120 Paimon adapter tests without
default features, 121 with all features, 189 SDK tests and all 38
`bun run default-worker:check` selections with strict Clippy. The four
Paimon selections passed 62 Worker tests without Query and 105 with Query.
The full matrix matched B3d by normalized ID, outcome, ignored reason and
expected-panic marker, with 3,607 passing observations.

Both original confined Paimon tests passed on a freshly built development
Worker. Those tests cover metadata and held-footer navigation, native
Preview and Query, Required-source refusal and recovery in the same
process. Generated registration, 2,530 Bun tests, frontend build, Host graph
and A6 gate passed. The native App acceptance cohorts retain their verified
source and artifact bindings.

#### B3f: Hudi

[#1006](https://github.com/prisena/prisena/issues/1006) adds the generated
`plugin-hudi` test entry. It keeps the function names below as normalized
IDs. The moved `host_query_tests::hudi_documents` cases join
`plugin_host_tests::plugin_hudi::document`, `cow_recipe` and
`mor_raw_compatibility`. The latter still uses its source in
`native/checks/mor_raw_compatibility`. The four format-specific modules
previously below `host_query_tests::operation_conformance` use the same
module names without the `hudi_` prefix below `plugin_hudi`.

| Normalized ID | Module | Fixture and assertion |
| --- | --- | --- |
| `hudi_host_inline_windows_reconstruct_non_utf8_source_and_all_bounded_property_occurrences` | `document` | Disposable Properties fixture. Inline windows reconstruct the source bytes and bounded occurrences. |
| `hudi_host_refuses_missing_symlink_fifo_and_directory_properties_then_recovers_on_the_same_host` | `document` | Missing, symlink, FIFO and directory Properties refuse. A restored file opens on the same Host. |
| `hudi_host_keeps_path_bearing_values_declarative_and_refuses_unadmitted_source_forms_and_payloads` | `document` | Path-bearing Properties stay declarations. Unadmitted source forms and private requests refuse. |
| `hudi_host_preserves_properties_failure_classes_and_source_budget_refusal_with_recovery` | `document` | Malformed and bounded Properties preserve their failure classes. Recovery uses restored Properties. |
| `hudi_host_discard_releases_the_unclaimed_native_session_and_exact_source_descriptor` | `document` | Discarding the actual unclaimed Open releases its Session and source FD. Fresh Open reads the original bytes. |
| `hudi_host_window_shutdown_releases_fetched_unclaimed_result_and_native_source_while_inline_values_survive` | `document` | Window shutdown releases fetched Job and source ownership. Detached inline bytes stay readable. |
| `hudi_host_active_v6_v8_v9_keep_nonempty_names_and_exact_inline_payloads_without_rows` | `document` | Actual v6, v8 and v9 active metadata captures preserve names and raw payloads, including after source changes, while row requests refuse. |
| `hudi_host_layout_two_absence_is_evidence_and_wrong_kind_unsafe_limits_refuse_with_recovery` | `document` | Layout two preserves absent namespace evidence, rejects wrong-kind and unsafe/beyond-bound members, then recovers. |
| `hudi_host_active_open_cancellation_before_capture_preserves_context_and_recovers` | `document` | SDK adapter observer pauses before capture. The original Job cancels and the same Host recovers. |
| `hudi_host_active_listing_pages_and_empty_payloads_stay_inline_and_cross_reference_exactly` | `document` | Layout two listing links and windowed empty payloads remain inline and cross-reference their captured entries. |
| `actual_factory_missing_or_wrong_kind_archive_keeps_raw_without_a_poisoned_attempt` | `cow_recipe` | Disposable v6 COW recipe with missing or wrong archive shape. Raw inspection succeeds without a row recipe. |
| `actual_factory_binds_selected_fd_releases_it_and_reports_real_recipe` | `cow_recipe` | Holds and releases the actual selected base descriptor and reports the frozen recipe. |
| `actual_factory_unsupported_action_and_missing_current_stay_labelled_raw_not_empty_recipe` | `cow_recipe` | Unsupported action and absent current member have explicit raw-only evidence. |
| `actual_factory_real_archive_directory_io_failure_is_hard_and_recovers` | `cow_recipe` | Inaccessible archive fails, then the restored archive permits Open. |
| `actual_factory_missing_selected_after_discovery_is_hard_not_semantic_fallback` | `cow_recipe` | Selected base disappears at its capture fence and Open fails without a recipe. |
| `actual_factory_finish_fences_discovery_and_final_verify_fences_required_archive_and_data` | `cow_recipe` | Changes at discovery completion or final Required verification refuse publication. |
| `actual_factory_post_finish_later_commit_keeps_t_and_open_latest_builds_new_recipe` | `cow_recipe` | Later commit preserves the first frozen recipe and appears after Open Latest. |
| `hudi_cow_official_archive_held_recipes` | `cow_recipe` | Official ZIP fixture recipes. Keeps the ignored gate requiring `PRISENA_HUDI_UPSTREAM_ROOT`. |
| `actual_factory_cancellation_uses_original_context_before_selected_and_after_finish_with_recovery` | `cow_recipe` | Cancels the original Job before selected-member capture and after finish, then opens again. |
| `actual_factory_complete_data_walk_refuses_unsafe_entry_count_and_depth_with_recovery` | `cow_recipe` | Unsafe and over-bound directory entries refuse an actual capture and allow a clean retry. |
| `actual_factory_unqualified_extra_discovery_still_binds_original_witnesses_into_revision` | `cow_recipe` | Extra discovery changes preserve raw evidence and change the original witness-bound Revision. |
| `actual_ordinary_open_v8_v9_layout2_mor_preserves_raw_active_metadata_without_candidate` | `mor_raw_compatibility` | Ordinary v8/v9 layout two MOR Open preserves raw active bytes, skips candidate discovery and refuses row operations. |
| `actual_ordinary_open_mor_missing_or_unsupported_version_layout_keeps_properties_only` | `mor_raw_compatibility` | Missing and unsupported version/layout declarations preserve Properties-only metadata and refuse candidate rows. |
| `hudi_held_footer_pages_read_only_metadata_of_the_held_base_file_and_lead_back_to_it` | `footer_host_tests` | Composed v6 COW. The real footer Job reads metadata, preserves file links and retires its original Task/account. |
| `hudi_held_footer_refusals_fail_alone_and_the_same_session_recovers` | `footer_host_tests` | Bad selectors and Revision refuse; the same Session reads after each failure. |
| `hudi_held_footer_refuses_a_changed_base_file_or_required_member_and_a_new_open_recovers` | `footer_host_tests` | Changed held file and rewritten Required commit fail, then fresh Open reads. |
| `hudi_held_footer_cancel_has_no_result_and_the_same_session_recovers` | `footer_host_tests` | Paused footer callback cancels without a result and retires its observations before retry. |
| `hudi_some_callbacks_retire_accounts_tasks_and_pools_on_success_empty_and_checked_error` | `local_callback_tests` | Composed v6 COW. Success, empty window, checked malformed physical data and recovery use real Some callbacks and retire original accounts, Tasks and pools. |
| `hudi_slice_preview_reads_its_base_file_states_its_slice_and_opens_its_footer` | `slice_preview_tests` | One COW slice reads only its selected base, annotates rows and opens its bound footer. |
| `hudi_slice_preview_follows_its_source` | `slice_preview_tests` | A changed held base file refuses the slice window. Fresh Open reads it again. |
| `hudi_metadata_tables_state_the_retained_capture_and_open_states_the_data_columns` | `metadata_table_tests` | With `query`, metadata SQL matches retained COW views, and Open's hints agree with the Query data columns. |
| `hudi_metadata_tables_follow_their_data_source` | `metadata_table_tests` | With `query`, Required data changes refuse metadata SQL and valid Open recovers. |

The conformance driver uses the same hash-checked composed
`v6_nonpartitioned` source for `hudi.open.v1`. The shared runner checks
Recognition as the Control operation.

| Operation | Class and additional gate | Assertion |
| --- | --- | --- |
| `hudi.physical.v1` | Live read | Follows the selected file's footer link, checks its rows and observes metadata bytes and zero data bytes. |
| `hudi.preview.v1` | Live read | Offset 1 and limit 2 return two rows with distinct nonempty record keys and unknown total. |
| `hudi.query.v1` | Engine execution, `query` | Counts four actual rows and reads `timeline`, `properties` and `files`. |

The six retained tests keep their original Worker IDs. The Properties Open
test inspects the private compiled factory's live-read profiles. The
confined metadata and footer tests use the shared Supervisor and process
oracles. The three original-ZIP COW/MOR spawned tests retain their archive
and applicable Query/test-control gates. The multi-plugin recorder still
owns the Browser Mock recording path.

On macOS 27.0.1, source `c512b341e` passed 236 Hudi adapter tests in each
feature mode, 189 SDK tests and all 38 `bun run default-worker:check`
selections with strict Clippy. The Hudi-only selections passed 79 Worker
tests without Query and 81 with Query. Comparing normalized test IDs,
outcomes, ignored reasons and expected panics with B3e matched all 3,607
passing observations.

Both repository-fixture confined checks passed on the same source with
this pair:

```sh
PRISENA_BUILD_CONFIG=build-configs/hudi-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-hudi,query,query-test-controls,developer-detail hudi_spawned_ -- --ignored
```

The pair covers active metadata capture, held footers, slice Preview,
metadata Query and same-process recovery. The original ZIP gates retain
their existing prerequisites and source-bound records. Generated
registration, 2,530 Bun tests, frontend build, Host graph and A6 gate
passed.

#### B3g: Snapshot test ownership

[#1007](https://github.com/prisena/prisena/issues/1007) records the decision
to keep the existing Snapshot test tree in the Worker. Its 89 tests include
pure quote and guard checks and probes of the actual Host context, original
source and account observations. The Delta-specific subtree uses that same
private harness. Two Iceberg held-footer probes use the tree's tracer in
the five-format Query selection. The [inventory](../crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/README.md)
assigns each test to its original ID and explains its gate and evidence.

Retaining the tree preserves the executable clone, source fence, account
and last-Drop checks. The older artifact measurements and native
compatibility results keep their original source labels. The Snapshot
quotes remain test mechanisms under proposed ADR-0206. Delta's plugin
test migration follows this ownership boundary.

On macOS 27.0.1 arm64 at source `706dbeeca`, both
[Snapshot commands](BUILD.md#optional-local-context-snapshot-component)
passed with 30 shared and 89 Delta-enabled tests, with zero failures or
ignored tests. The listed IDs match the preceding B3f full matrix in
both selections. Listing the same filter under `plugin-parquet` or
`plugin-delta,query` produced zero tests.

The cross-format caller gate passed two tests in this configuration.

```sh
cargo +1.98.1 test -p prisena-default-worker --lib --locked --offline -j 6 \
  --no-default-features \
  --features plugin-parquet,plugin-orc,plugin-avro,plugin-delta,plugin-iceberg,query -- \
  all_five_actual_model_constructors_fit_their_own_original_paid_request_families \
  constructor_observation_panic_disarms_allocator_and_preserves_actual_job_failure \
  --test-threads=1
```

Strict `cargo +1.98.1 clippy -p prisena-default-worker --all-targets --locked
--offline -j 6 --no-default-features --features <selection> -- -D warnings`
passed for both Snapshot selections and the five-format selection above.
Rust format, generated plugin registration, local links and diff checks
passed. The Rust edits affect only test comments.

#### B3h Delta

Delta's generated plugin test entry takes ownership of 53 Host tests and
the semantic fixtures for every Delta operation. The test inventory maps
each old ID to its new home, gate and assertion. The six ordinary Rows
and metadata Query tests still re-execute the exact test in a fresh child
and require its body to pass.
[#1008](https://github.com/prisena/prisena/issues/1008) ·
[Delta test inventory](../plugins/formats/delta/native/host_tests/README.md)

The shared Worker retains three private probes. Covered Open cancellation
uses the compiled factory with an original Session admission ledger.
Checkpoint and ordinary Rows smoke tests use the process Supervisor. The
multi-plugin recorder and the D6 Snapshot tree continue to use the same
fixture writers and Host helpers.

On macOS 27.0.1 arm64 at source `d801c2cfa`, the four Delta-only Worker
selections passed 91 tests without Query and 102 with Query, with or without
Generate. Both native Delta feature modes passed 112 tests. The SDK passed
189 tests. The original 89 Snapshot tests passed in the combined Parquet
and Delta development selection.

The full Worker matrix passed all 38 test selections and strict Clippy.
Every normalized ID, outcome, ignored reason and expected panic matched
the B3f baseline, with 3,607 passing observations. Both combined selections
exercised the shared fixtures and the full operation conformance catalog.

Both confined tests passed with the same development Worker. Its SHA-256
was `d505d83335fd08369988ab7d5988fca98c206a39810ddd9b36371d4193c8038d`.

```sh
PRISENA_BUILD_CONFIG=build-configs/delta-development.json bun run worker:build
delta_worker="$PWD/target/debug/prisena-default-worker"
PRISENA_SMOKE_WORKER="$delta_worker" \
  PRISENA_SMOKE_WORKER_SHA256="$(shasum -a 256 "$delta_worker" | cut -d ' ' -f 1)" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-delta,query,generate,query-test-controls,developer-detail -- \
  --ignored --test-threads=1 \
  delta_checkpoint_spawned_worker_captures_sidecars_retains_bytes_and_releases_owner \
  spawned_delta_ordinary_rows_sql_profile_footer_revision_and_reap
```

The opt-in Bun large-version case and ordinary fixture export also passed.
Both exported member hashes matched the manifest, which listed 601 rows
and a sum of 180300. Generated registration, 2,530 Bun tests, frontend
build, Host graph and A6 gate passed.

#### B3i Iceberg

Iceberg's generated test entry takes ownership of 54 Host tests and every
Iceberg operation fixture. The Worker runner now resolves every conformance
driver through generated registration. The test inventory maps all 84
original IDs to their fixtures and gates. The cold V1 and Null/raw Deflate
parents derive the exact child test selector from the module path and
require the child to pass.
[#1009](https://github.com/prisena/prisena/issues/1009) ·
[Iceberg test inventory](../plugins/formats/iceberg/native/host_tests/README.md)

The Worker retains 25 ReadyRead tests that use the private fixture catalog
and original runtime, two shared Snapshot allocator probes and three
confined Supervisor tests. The ordinary tests and the retained probes
share the same writer fixtures and footer observer lock. The Browser Mock
recorder uses the same explicit metadata selection.

At source `83999c743`, the Iceberg-only Worker selections passed 94 tests
without Query and 127 with Query, with or without Generate. Both native
Iceberg feature modes passed 159 tests and kept two original ignored
cases each. The SDK passed 189 tests.

The full Worker matrix passed all 38 selections and strict Clippy. Each
normalized ID, outcome, ignored reason and expected panic matched the B3h
baseline, with 3,607 passing observations. Both combined selections
passed the full conformance catalog and both shared allocator probes.

All three original confined tests passed on macOS 27.0.1 arm64 at source
`83999c743` with the selected development Worker. The artifact's SHA-256
was `5df4a157737a2e877bd6673b5e93dc9cd3e116067ed3861958d65547314a8c96`.

```sh
PRISENA_BUILD_CONFIG=build-configs/iceberg-development.json bun run worker:build
iceberg_worker="$PWD/target/debug/prisena-default-worker"
PRISENA_SMOKE_WORKER="$iceberg_worker" \
  PRISENA_SMOKE_WORKER_SHA256="$(shasum -a 256 "$iceberg_worker" | cut -d ' ' -f 1)" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,plugin-iceberg,query,generate,query-test-controls,developer-detail -- \
  --ignored --test-threads=1 \
  iceberg_spawned_worker_binds_only_explicit_metadata_and_recovers_after_refusal \
  iceberg_spawned_worker_preserves_literal_del_and_c1_bytes_across_raw_windows \
  spawned_iceberg_ordinary_rows_sql_profile_footer_revision_and_reap
```

The opt-in ordinary writer export passed with all five member checksums
matching its manifest. Generated registration, 2,530 Bun tests, frontend
build, Host graph and A6 gate passed.

### B4: the development loop

#### B4a: checks for one plugin

[#1010](https://github.com/prisena/prisena/issues/1010) adds the
[single-plugin Worker gate](BUILD.md#worker-checks-for-one-plugin). Its
normal dependency graphs preserve the generator and format leaf closures.
The scoped production graph also checks the selected native crate's
presence and rejects adapters for other declared plugins. The gate runs
the SDK, the selected native crate's feature modes and the plugin's four
Query/Generate combinations with tests and strict Clippy. Full integration
retains all plugin selections and both combined configurations, including
Developer Detail and Query test controls in the development configuration.

Verification ran on macOS 27.0.1 at source `51c8f6fc`. The scoped commands ran
in a temporary checkout with that source as the local `origin/main` base and
one comment-only change in the selected plugin's Host test or native source.
The commands shared the existing Cargo target cache.

| Command | Worker selections | Elapsed |
| --- | --- | --- |
| `bun run default-worker:check --plugin csv` | `plugin-csv` with the four Query/Generate combinations | 124.48 s |
| `bun run default-worker:check --plugin iceberg` | `plugin-iceberg` with the four Query/Generate combinations | 112.10 s |
| `bun run default-worker:check` | 38, including both all-plugin combinations | 856.81 s |

Tests, strict Clippy and all applicable dependency checks passed for all three
commands. The scoped Worker test identities and outcomes matched the full B3a
baseline for both plugins, including the migrated CSV tests. All 38 full
selections likewise matched the baseline with 3,607 passing observations.
The 11 gate regression cases, all 2,529 Bun tests, the frontend build,
generated plugin registration, the engine-free Host graph and the A6 gate passed.

#### B4b: development Worker restart

At source `facef1a4d` on macOS 27.0.1 arm64, the existing Retry path
accepted an adapter-only CSV rebuild with the original catalog and Build
Identity `3e060a0d15016f8e`. The two Worker descriptions matched byte for
byte. The rebuild changed the text of the single-column CSV warning.

| Worker used in the confined test | SHA-256 | Result |
| --- | --- | --- |
| CSV/Parquet development baseline | `e4ed51b3a2c3dd9a15e262b1f8f9485a9d7995b2f61af740060d3db5fe7c7baf` | Admitted with CSV Query and Parquet |
| Adapter-only rebuild | `f7d88018340143600b1e572d13459b3c706a2b9c572e93d95372c6e68c049eb5` | A fresh CSV Open returned the rebuilt warning |
| Same build with Query omitted | `e22ef61a7b4d9e3806aca0c0e9da61079a0948d75a54394dc33913ba068fdb52` | Retry failed with `workerIdentityMismatch` and required application restart |
| Same catalog with contract build identity `05ab3c23bc8ba4bf` | `a1df0c54df874c6b32a0d91c9fda63703e96ef5a31e2b0a2d10f2331a9fc8fde` | Retry failed with `workerIdentityMismatch` and required paired rebuild |

Two confined tests start actual Workers. They hold a running Query in a
second CSV Window, replace the executable at its existing path, end the
original CSV process and call Retry. Both CSV Sessions become lost, the
running Query loses access to its old Worker, and the other Window can
close while Retry starts. The previous attempt remains readable by its
own epoch. The existing Parquet process, Session and schema operation
keep serving. The two rejected replacements publish no new epoch.
[Confined Retry tests](../crates/prisena-default-worker/src/host_query_tests/spawned_worker/worker_retry.rs)

At source `ad735e74e` the same-build startup Hello also compares a
private payload fingerprint. The current confined test passed on macOS
27.0.1 arm64 with the following binaries. The baseline and warning-only
rebuild have identical descriptions and Build Identity `6245bb5a3358502f`.
Each private schema change altered only the serving plugin's fingerprint
in the description. The other mismatch cases changed the catalog or Build
Identity respectively.

| File | Exact variant | Worker SHA-256 |
| --- | --- | --- |
| `worker-baseline` | `build-configs/csv-development.json` | `94996babd1fb3555dff3bff283cc647c359526578e3746a60d4573f128377d94` |
| `worker-rebuilt` | Prefix the single-column warning in `plugins/formats/csv/native/src/lib.rs` with `Retry probe rebuilt. ` | `5ad1b2de4de59d33ff526ec984d83a6801b02c104ca889d67cc530fbc44d8bf0` |
| `worker-catalog-change` | Copy the selection to a temporary file and set `query` and `testControls` to false | `1619477af7458d69bb7c7c255f29e39d64257f263f8b23c3806e3ef8577ecbab` |
| `worker-wire-schema-change` | Add `#[serde(rename = "probeSubject")]` to `QuickLookRequest.subject` in `plugins/formats/parquet/wire/src/quick_look.rs` | `ba67267f3c084af8fc14fc23d1f6646a55cbe445ced6f1bc86a8c80547bf3c12` |
| `worker-native-schema-change` | Rename the wire key of `CsvOpenRequest.table_member` to `probeTableMember` with Serde and set `native.privatePayloadRevision` to 2 in the CSV declaration | `a2f3b6a38be074b4143fd4c3e93d1995bad96d03cea3ba50862c1c5e1d6468bf` |
| `worker-build-id-change` | Append the comment `// Retry probe: vary the contract Build Identity only.` to the contract crate's `build.rs`, yielding Build Identity `9d0a87639271bbb0` | `83798690ad5f1cd6c06e94a1c7c3dc84e3935cf0d8ab0a889d8e00b8c27775c0` |

Use `bun run worker:build --config build-configs/csv-development.json`
in a disposable checkout and copy `target/debug/prisena-default-worker`
to a temporary artifact directory after each build. Use the modified
selection for the catalog variant. Run `bun run format-plugins:write`
for the native CSV revision variant. Restore each variant's inputs and
generated output before building the next one. The confined tests use the
six file names above.

```sh
PRISENA_RETRY_PROBE_DIRECTORY=/absolute/path/to/artifacts \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,plugin-parquet,query,generate,query-test-controls,developer-detail \
  spawned_retry_ -- --ignored --test-threads=1
```

The retry test checks both old Sessions, then closes the peer Window after
dispatching Retry and before waiting for Ready. Once the new epoch is
registered, both polling and cancelling the original Query still return
`WorkerEpochFailed`. The fresh CSV Open carries the rebuilt warning. The
original Parquet Worker remains callable. The four incompatible replacements
publish `repairRequired` and never acquire a new epoch. The compatibility
fingerprint covers the typed wire sources and the declared native revision.
An incompatible native request or reply change outside those sources
requires the producer to increase its revision.

The isolated, ad hoc signed debug App started on the same Mac and admitted
CSV and Parquet. The paired Host SHA-256 was
`4ecb1fa240cea8ce56879cb3655fa409ab4ca63fd9951d620c10cfed80306c41`
and the signed Worker SHA-256 was
`7ff9036255c2a1ae23ae08f2defc28c3173de5ddc5793dc7c1af7864bae68c1d`.
The 38-selection Worker matrix, Host and Runtime tests and strict checks,
119 Tauri tests, 2,531 frontend tests, wire generation and frontend
selection gates also passed.

On the same Mac, the paired App opened the single-column CSV in two
owning Windows and held a Query in the first. The second Window also
retained the Parquet demo. After replacing the local executable and
ending CSV PID 95165, both CSV Files displayed the lost Session banner
and the running Query failed with the Worker-stopped explanation.
Retry moved CSV from epoch 1 to epoch 3, PID 97230. The old Files
required explicit Reopen and the old Run stayed failed. The pinned
Worker Log still displayed Attempt 1 and signal 9. Reopening CSV in the
first Window returned the rebuilt warning. The second Window fetched
all 12 Parquet Row Groups from its original Session, epoch 2 and PID 95926.

A subsequent Retry with the Build Identity variant refused it in the
same App. Workbench displayed `workerIdentityMismatch` with worker
`9d0a87639271bbb0` and host `6245bb5a3358502f`, required repair and
showed no current CSV epoch. Parquet remained Ready on epoch 2.
The normal paired App also displayed the original Parquet Document
under Light, Dark and System appearance.

The minimum-size fixture used source `e032316d5` and one temporary
change to the native window's initial size in `editor_windows.rs`,
reusing the production 400×270 point minimum. The source was restored
after building. The signed Host SHA-256 was
`38e169884f03664c71d93679566161e75b8f605e3d29197d702143f1589cd65d`
and the Worker matched the signed baseline above. Each appearance
produced an 800×540 Retina screenshot with the real Workbench. Tab
scrolled the offscreen Retry action into view in System, Light and Dark.
The smallest Dark window opened the failed epoch's Worker Log, showed
Attempt 1 and signal 9, then successfully ran Retry and showed the
new Ready epoch and Reopen.

The integration at `f9fd1564f` includes the verified C1 adopters. Both
confined Retry cases passed with rebuilt variants from this revision.
The raw CSV/Parquet Worker SHA-256 was
`221969a1085bcbd13283b6bc0936b55ac0831f040432b091f45363e14b2ef2bf`
for the baseline and
`f16869f8e607d0201660740ce4f46ec5d7aa7caf9b646ed09df8a07e68551214`
for the compatible rebuild. The App and Host sources match the earlier
paired candidate. The 400×270 test App also admitted this integrated
Worker into its CSV epoch 3 and showed its rebuilt warning after Reopen.

The integrated locked workspace test run passed 3,543 tests. Workspace
all-target Clippy, 119 Tauri tests, 2,531 frontend tests, the 38-selection
Worker matrix, wire, plugin generation, selected frontend and Host graph
checks passed. The separately built signed integration App has Host
SHA-256 `d51a05126844a7f5bbbbce9562b55239218bdd4491ac4c46224b6a413d5af9e5`
and bundled Worker
`59e59275fe87ff8e2fbca751c3acd1db29ac58767dcc256b2bc45fdf084e4447`.

## Stage C: a lighter operation

### C1: SDK operation scopes

A proposed shape, settled by its first two adopters: an Open scope that owns
owner and deadline resolution, cancellation checkpoints, progress, the timing
and diagnostic scope of each stage, the source's Revision check, the
retention check and publication, and a read scope that owns read
authorization and completion. CSV and Parquet adopt it; ORC and Avro follow.
Acceptance: conformance and Host-path tests are unchanged, re-recorded
Browser Mock payloads differ only in timings, and the adapters' direct
`JobExecutionContext` calls fall.


CSV is the first adopter. `OpenScope` owns the Window and Session id, the
deadline, timing, the capture and validation progress events, the final
cancellation and Revision check, and publication under the frozen Session
policy. The adapter still resolves the source, chooses its parser and budgets,
and builds the Document. `LiveReadScope` owns authorization and completion
of the Preview read. The adapter binds it to the Session and supplies the
final Revision check. Query and retained projections keep their existing
entry points.

CSV parser tests exercise cancellation and deadline failures at a validation
checkpoint. The Host checks publication refusal at the Worker Session limit
and recovery after releasing the one admitted Session. Two opt-in tests
start a real confined CSV Worker. One changes the source after an initial
Open and Preview, then checks that Session binding refuses new Preview and
Query requests. The other cancels a running Query and checks that Preview
remains callable. Run them after building the CSV development Worker.

```sh
PRISENA_CSV_PROBE_WORKER=/absolute/path/to/prisena-default-worker \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-csv,query,query-test-controls confined_csv_ -- \
  --ignored --test-threads=1
```

At `69f6eafb9` the matching native CLI also opened the CSV fixture, projected
its Schema and sampled both rows. Re-recording the Browser Mock yielded
eight byte-identical files. The collected Query evidence and envelope
differed in timing values, their rendered text and derived byte counts.
The diff retained the original recordings. The other adopters and their
checks follow in their own changes.

Parquet is the second Open adopter. It shares the owner, Session id,
capture start, deadline, Document timing and publication with CSV.
Parquet's capture keeps its own descriptor witness, per-read authorization,
byte accounting and Row Group progress. It verifies the final Revision
before the Document stage. Parquet's range-based Preview and page reads
continue through its bounded reader.

At `c92b5d44d`, the scoped gate passed all four Parquet Worker selections,
the native crate's feature modes and SDK checks. The paired macOS Worker
`8782ee05d8c3adb3ff6c9b446f2b6fe836ddf0f48434533b5e793f424547761e`
passed the confined Document/Preview/Query and Open/Query timing probes.
Fresh recaptures from the base `7afb2c26e` and the candidate used the same
recorder and selection. Of 100 files, 94 matched byte for byte. The six
remaining files differed in sample timings, rendered plan timing, the
associated byte lengths and a generated partial-Job handle. The two
relocated failure sites retain their reviewed classifications.

ORC uses the Open scope for Session identity, Document timing and
publication. The Session id is assigned with the owner before capture.
The ORC adapter checks Revision before interpreting the capture outcome
and checks cancellation, Revision and deadline again after Document
encoding. The checked capture and format-specific read gates keep that
order.

At `be67d2351` the four ORC Worker selections and strict checks passed.
The macOS Worker `89c65d65aa497be5f784dcb2dc5ac5ddac07b9985111c8eaa5a452c944498afb`
passed the confined corrupt Open and out-of-scope Stream checks. The
matching CLI opened the inspection fixture, projected Schema, read two
Preview rows and counted four rows in SQL. Fresh recordings from
`67c0c7318` and the candidate matched 42 of 43 files byte for byte.
The remaining Query evidence differences were timing and the resulting
printed plan byte lengths.

Avro shares the Open scope for Session identity, Document timing and
publication. It derives the Session id with the owner. OCF capture and
checked Arrow schema construction still precede Document encoding.
Read-completion admission, final Revision and the Avro deadline follow
encoding in that order.

At `04a225fe3` the four Avro Worker selections and strict checks passed.
The macOS Worker `14ceab4985752b0ed9d219c5d9a8c890a3fd2416b752233b44196a63ca716979`
passed the confined truncated Header and out-of-scope Block cases. The
matching CLI opened the OCF sample, projected the Header, read two Preview
rows and counted three rows in SQL. Fresh recordings from `40f007896` and
the candidate matched 20 of 21 files byte for byte. The remaining Query
evidence differed in timing and its printed plan lengths.

The final scope regression at `cfaf6a8a9` uses Jobs and real bound
descriptors issued by the Worker runtime. A test adapter pauses after source
I/O and observes each SDK scope's return before the runtime settles the Job.
Cancelling Open during validation prevents publication. Cancelling a
LiveRead after its read prevents completion before the Revision callback.
Changing the file after the same read lets the callback run and returns
`sourceChanged`. Each case is terminal with no attached Session or fetched
result after cleanup. The regression passed all four CSV Worker selections.
[Scope boundary regression](../plugins/formats/csv/native/host_tests/scopes.rs)

### C2: resource accounting tiers

- C2a, documents only: what the runtime bounds for a Job without the
  adapter's help (result payload, Session retention, the owned-payload
  ledger, the Query memory pool, deadlines) against what only per-allocation
  prepayment bounds; the size of each table plugin's accounting modules; the
  records a coarser tier would supersede. Describe each guarantee a change
  would remove. Seatbelt restricts access, and the Worker process has no
  hard heap, RSS or native call limit under that profile.
- M3 succeeds C2b with an experiment on Delta's retained `delta.cdf.v1`
  callback. M0 provides the [proposed criteria](decisions/0296-pilot-a-development-worker-memory-ceiling.md#m3-go-or-no-go).
  M1 and M2 precede the pilot.
- M4 succeeds C2c with one table plugin and one operation family at a
  time, after a recorded M3 go decision.

The C2a audit compares the runtime limits and format-specific accounting
at a fixed source revision. It recommends preserving the current
per-allocation guarantee and moving equivalent mechanics into the SDK
where their ownership and failure order can be proved. The proposed
`delta.cdf.v1` experiment has a separate model and encoded-output budget,
allocation-refusal, cancellation, concurrent admission and last-Drop
checks, and rollback criteria. The [follow-up plan](FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md#delivery-stages)
owns the successor experiment and limits.
[Resource accounting audit](research/table-development-accounting-tiers-20261118.md)

### C3: guides

- `docs/PLUGIN_AUTHORING.md`, at most 400 lines: what a plugin is, the five
  Function classes, CSV read end to end, running it with the command line,
  testing it, diagnosing a failure, and the checks by kind of change.
- `docs/PLUGINS.md` keeps the contracts. The per-format status under "What a
  plugin is" moves to each format's plan or adapter guide.
  `docs/ARCHITECTURE.md` opens "Composition and ownership" with its diagram
  and component table.
- `AGENTS.md` and `CONTRIBUTING.md` point at the new guide.

The authoring guide presents the CSV example, the five operation classes,
Recognition, both Host test modes, diagnostics and the verification loop.
The architecture entry maps the live runtime ownership. The format plans
own the relocated source and acceptance notes, and the paused Reader
closure lives in its historical record. [Plugin authoring](PLUGIN_AUTHORING.md)

The guide's Open, Schema and Preview commands passed on a clean checkout
at `f9fd1564f`, with production code identical to merged B4b
`2edcb0f5a`. The CLI returned both Preview rows. The duplicate Header
case returned `csvContractViolation (header)` with a CSV adapter Origin
and Worker epoch. Adding the example CSV-owned test produced one passing
Host test, and both confined CSV examples passed. The clean scoped gate
at `2edcb0f5a` checked four Worker selections. Plugin and wire generation
matched all tracked outputs, and the added relative links and existing
contract headings were verified.

### C4: the largest shared files (deferred)

`job.rs` (about 5,700 production lines), `prisena-core/src/host.rs` (about
4,900) and `operation.rs` (about 2,600) split along the stages of a Job, one
behavior-neutral pull request per file. Moving code in these files makes
reconciling `remote-storage-development` expensive, hence D8.

## Verification at every boundary

From the repository root, by what the stage touches
([AGENTS.md](../AGENTS.md#verification-matrix)):

```sh
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bun run build && bun test tests
bun run wire:check && bun run format-plugins:check
bun run format-host:check && bun run default-worker:check
bun run worker:build && cargo test -p prisena-default-worker --lib spawned_worker -- --ignored
```

The last line follows every change to the Host, the Worker runtime or the
protocol (A2, A3, A4, B1). A4 and A5 change a Tauri payload and need the
native workflow of [Local Acceptance](LOCAL_ACCEPTANCE.md); the Browser Mock
proves A5's presentation only. Each stage updates the documents that own its
behavior and `CHANGELOG.md`.

## Measures

| Measure | Today | Target |
| --- | --- | --- |
| A corrupt Parquet file's Open | `parquetCaptureFailed (open)` | code and origin in every build, plus approved cause in development failure details and logs |
| An adapter panic | `adapterPanic (operation)`; message lost | message, location and Job in the Worker Log |
| A Worker that dies | `workerProtocolFailure`; status lost | exit status or signal in the Worker status |
| One operation without the application | not possible | `bun run plugin -- open <path>` |
| Shared files a new Host-path test edits | 2 to 3 | 0 |
| Plugin commits that touch no shared layer | 10 of 87 | at least half of the next 30, by the same count |
| Selections checked for one plugin's change | 38 | 4, plus the SDK's tests |

## Risks and traps

- **No subscriber.** Delta's constructor admission refuses unless
  `NoSubscriber` is current
  (`plugins/formats/delta/native/src/constructor_diagnostics.rs:28`). Stage A
  installs none.
- **Prepaid paths.** Formatting an error is an allocation nobody paid for.
  The origin is static; prepaid paths use `caused_static`.
- **Panic payloads.** A panic may carry a payment whose drop order matters
  (`adapter_execution.rs:47`). The message is read by reference before the
  existing drop.
- **A slow or disconnected sink.** The Worker's logging producers and
  shutdown paths never wait. Bound and report loss independently of Jobs.
- **Status size.** A retained projection's failure travels in gRPC status
  details. A4 keeps the widest failure inside the transport's header budget
  and tests it.
- **Text at rest.** Approved Developer Detail can name a local path.
  D2 limits development file output to an explicit opt-in. D3 withholds
  Developer Detail for remote and unknown sources.
- **Paired builds.** A4 changes the Build Identity. A Host and Worker from
  either side of it refuse each other, as designed.
- **The paused branch.** A4's protobuf fields and B3's file moves will
  conflict with `remote-storage-development`. The fields are additive; the
  moves are the reason B3 goes one plugin at a time.
- **Not verified here.** The Retry of a rebuilt Worker (B4) and every native
  check. WKWebView acceptance stays with the owner.

## Out of scope

Removing process isolation or the Seatbelt profile; plugins loaded at run
time; a logging framework or tracing subscriber in the Worker; telemetry or
upload of any kind; structured SQL error ranges; changes to the Inspection
Document, Query or Generate contracts; remote sources.
