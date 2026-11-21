# DuckDB read-only plugin

Approved scope on 2026-10-26: add local DuckDB database inspection and read-only
Query through the current generic plugin path. [ADR-0210](decisions/0210-add-local-readonly-duckdb-plugin.md)
owns this scope. This ledger separates planned work, implemented behavior and
verified native behavior. No DuckDB application dependency, declaration or
capability exists at P0.

## Current local-development closeout

Rows PR #793 carries functionality and ADR-0218's native C++ funding policy
in one acceptance change. All applicable local-development gates are complete
at actual tested source `cf2f1997b94702d893e80ba73150305c37620d65`, indexed by
`0d6404ab8edfe224a3b13f01b48fe5005b91adb5b51bb03535386851d4fc01cb`.
Signed ARM native evidence remains bound to `5f7b5c47`; the later documentation
commit preserves executable semantics without relabelling that App. The
[verification record](research/duckdb-local-readonly-development-verification-20261027.md)
preserves both cohorts and all nonpasses.
The owner explicitly authorized only the local-development exception; managed
P/W, source/FD/Job/alias/drain/account-zero requirements remain intact. P6 PR
#819 is the separate real Browser Mock recording/consumer/history slice and
carries no additional production behavior or native qualification. Its 29
recording assets are presentation evidence, never substitutes for native tests.

## A3b failure diagnostics

The failure mapper preserves DuckDB's bounded native diagnostic and its
original truncation marker. The origin identifies the Open mapping site.
A Preview table outside the retained catalog keeps
`invalidRequest (duckdb-table)` and carries a fixed Developer Detail in
the development selection.

```sh
PRISENA_BUILD_CONFIG=build-configs/duckdb-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-duckdb,query,developer-detail,test-support \
  host_query_tests::spawned_worker::duckdb_failure_smoke::duckdb_reports_corrupt_open_and_out_of_scope_preview \
  -- --ignored --exact
```

On 2026-11-17 the paired confined Worker reported the failure on a
disposable malformed database, then opened the tracked metadata fixture
and refused an out-of-scope Preview. The test matched code, subject,
explanation and origin to both owning Jobs and the same Worker Epoch.
The 34 adapter unit tests, 60 DuckDB-selected Worker unit tests and both
strict Clippy checks passed. The dependency tree selected the existing
`libduckdb-sys 1.20000.0`, DataFusion `55.1.0` and Arrow `59.3.0` cohort.

## E3b Session and result defaults

DuckDB checks the owning Window and looks up its covered Session before
using the SDK source-reference matcher. The adapter checks the standalone
file form and the held descriptor's Revision. Missing or mismatched
reference failures originate at the SDK matcher. The source-form refusal
originates in the adapter. Each keeps its existing code and subject.

The SDK wraps the already encoded Open, Preview and catalog payloads.
Open calls the constructor after the original covered publication. Catalog
encoding stays inside the existing working allowance and the 2 MiB payload
cap. DuckDB uses its original OFD lease, native database owner, managed
funding, Query witness and final drain. The adapter still forwards covered
Session and owner releases to its store.

The main handwritten Rust files, excluding inline and separate test
modules, went from 3,082 to 3,066 physical lines. There are 13 direct
`JobExecutionContext` calls including clones, or 12 without.

The first real recording pair at `96265c29d` and `bac1e02ba` ordered
some parallel partition observations differently. Remapping observation
positions confirmed the non-timing values and summary associations.
A fresh same-order pair matched 27 of 29 files byte for byte. The
normal Query plan moved from 49,824 to 49,807 bytes due to timing text.
The two remaining files reflect timing and the segment's derived length,
which moved from 370,960 to 370,899 bytes.

At `bac1e02ba`, `bun run default-worker:check --plugin duckdb` ran its
four DuckDB selections and warnings-denied Clippy. The gate passed 529
tests across eight processes, including SDK, adapter and Host checks.
The CLI used the paired development Worker with SHA-256
`860066bedf432a422d470b68f559961ba3cdc3d55dbfd0cf3a0f066871d06362`.
It opened the leased fixture, projected schemas, previewed two rows and
returned count 3 across the three schema-qualified relations. The paired
probe passed the corrupt Open and out-of-scope Preview cases.
The plugin generator, Host graph, wire, Rust format and failure-cause
checks passed. All 2,544 Bun tests passed and the frontend build excluded
Browser Mock recordings.

## DuckDB legacy cause reductions

Query catalog construction distinguishes a rejected catalog representation
from a managed admission refusal using fixed Developer Detail. The Job
authorization and held Revision checks keep priority. Query drain uses fixed
explanations for registry access and producer drain failures through the
existing stop, wait and final witness sequence. The ledger records the
intentional catalog classifications and the funded Query refusals at the
original P/W quotation, reservation, registry and retirement sites.

| Region | Legacy | Classification | Cancellation | Funded static |
| --- | --- | --- | --- | --- |
| DuckDB | 39 → 0 | 0 → 8 | 0 → 0 | 0 → 30 |
| Repository | 1,040 → 1,001 | 56 → 64 | 4 → 4 | 15 → 45 |

The four DuckDB-only Worker selections at `639cb43a2` passed 529 tests
across eight executions and strict Clippy, including original funding
and release checks. The exact cached native inventory and a build's
4,120 extracted DuckDB core files passed `native/check_source.py` under
`crates/prisena-duckdb`. The confined development CLI opened a copy of the
tracked fixture, projected schemas, previewed two rows and returned count 3
from a join across three schema-qualified relations. The Worker SHA-256
was `cde5ea4d1a11f5f445935b6cc6cd6a4089877dc63404246c0f040120101881eb`.
The paired failure probe retained `duckdbNativeOpen (duckdb)` and
`invalidRequest (duckdb-table)` with their original diagnostic or fixed
explanation, origin and owning Job and Worker Epoch. The catalog and drain
invariant explanations were reviewed at their mapping sites. The normal
catalog preflight and successful drain did not trigger those failure paths.
The cause gate passed with 1,114 exceptions and 1,001 legacy sites.

## Outcome and limits

Open a local DuckDB database, browse its schemas, base tables, columns and
declared constraints, preview a selected table and query multiple tables using
the existing Query editor and Run presentation. Each database is one Inspection
Session; table pages use native-issued identities within that Session.

The first delivery is an explicit `duckdb-development` build selection beside
Parquet. The default product remains Parquet. User SQL uses the existing
DataFusion dialect and read-only restrictions. DuckDB is an internal storage
reader; the plugin does not introduce a second SQL execution service or claim
DuckDB dialect/function compatibility. Results, Plans and Profile must identify
the engine and evidence that actually ran.

No Generate, writes to the opened database, remote sources, external tables,
extension loading, secret acquisition, arbitrary ATTACH or user-supplied
DuckDB SQL are included. WAL-dependent databases, encrypted databases, views,
macros and unsupported storage/type versions receive explicit scope or
unavailability information; they must never silently become empty or truncated
base tables. Catalog presence alone does not authorize executing a view/macro.
Inspecting a database does not mean every declared object is executable.

## Architecture and gates

### Source acquisition precedes support

The Host-delivered file descriptor remains the source authority; its display
path cannot be passed to DuckDB. P1 proved an excluded finite-copy candidate.
The later [exact descriptor-path experiment](research/duckdb-descriptor-path-verification-20261026.md)
also reads an FD delivered by SCM_RIGHTS after confinement under the unchanged
production profile, including rename-over, without a whole-file copy. This
supports evaluating a direct descriptor-derived reader in P2c/P4. It grants no
Worker access to the original parent directory or adjacent files and qualifies
no application reader or native allocation account by itself.

Reading the main file alone is insufficient: DuckDB read-only Open can replay
WAL, and a committed change may live only there. The candidate therefore needs
an engine-compatible shared source lock and Host-owned, no-follow negative
observations of the selected namespace's exact version-specific WAL/recovery
siblings. Lock semantics,
descriptor ownership, sidecar races, inode replacement and failure cleanup
must be proved on macOS before application adoption. Checking the scratch
directory for WAL says nothing about the original database. A user assertion
that the database is closed does not replace those checks.

P2b implements a generic opt-in declared lease under proposed
[ADR-0217](decisions/0217-admit-declared-standalone-file-read-leases.md).
File selection preserves the original no-follow basename and canonicalizes
only its parent. Admission requires nlink one, read-only regular-file kind,
the frozen source-byte cap, a shared OFD lock and ENOENT-only checks of at most
four exact literal suffixes. A typed prepared source retains the actual lease
and Host-only parent through the checked Submit send; after taking the lane
lock, final identity/negative/deadline checks precede every nonblocking attempt
and retry. Neither those checks nor the existing two-second send bound can
renew the original absolute Open deadline. Ordinary File,
different-policy and different-path inputs cannot satisfy that proof. The eight
existing plugins leave this policy absent; the new P4 DuckDB metadata candidate
declares its exact three WAL suffixes. Application source-policy qualification
and paired native acceptance remain required gates.

This proves only the selected pinned parent/basename's declared observations
and exclusion of cooperating writers, not object-global WAL absence or Complete
crash recovery. The pinned native reader normally canonicalizes an existing
leaf before deriving WAL names, but a historical/new dangling-leaf alias can
leave an alias-name WAL beside a nlink-one target whose target-name WAL is
absent. Out-of-namespace recovery is unsupported. Do not add a global scan,
directory grant, original-path fallback or unsupported completeness claim.

The eventual reader must freeze source size, catalog count/bytes, identifier/type
depth, operation deadlines and native working/concurrency allowances before
allocation. Source identity checks surround every live read/Query; replacement
and in-place mutation follow the existing Revision rules. The original RO FD
must outlive every native connection, interrupt and scan alias; close native
owners before the source owner. A successful lease has no admission-time expiry.
If a copy fallback is proposed later, it also needs aggregate scratch/concurrency/
copy-chunk bounds and copy source fences; no full snapshot is required by the
current descriptor candidate. Engine/scratch owners must drain before cleanup
on failure, cancellation, Session release and normal Quit. The Host reclaims
Worker scratch only after actual reap/group cleanup; destructors cannot cover
SIGKILL, and Host-crash orphan recovery is not implemented.

### One catalog and one Query runtime

DuckDB enumerates an admitted catalog without evaluating stored SQL. Overview,
Schemas, Tables and table detail/Columns pages use generic Inspection Document
blocks, deferred pages and bounded collections. Row counts are unknown unless
actually counted; declared constraints are not assertions about observed data.
Only real storage evidence may receive an extent, statistic or structure mark.

Existing `QueryTable` binds one `data` provider plus retained metadata tables
with static bare names. A database needs a separate bounded set of dynamic,
schema-qualified data bindings, with optional default-table semantics. P3
defines that neutral interface rather than disguising source-backed tables as
retained `MetadataTable`s or leaking strings to obtain static lifetimes.
Preserve old `data` behavior for current plugins, quote identifiers correctly,
validate collisions, and update completion and actual Table Bindings evidence
from the same registered catalog. Empty databases and databases whose own
tables are named `data` or shadow catalog-like names need explicit tests.

Each admitted base-table provider decodes fixed internally constructed DuckDB
SELECTs into the pinned Arrow cohort. It receives only native catalog identity,
projection and finite scan settings. User SQL stays inside the shared DataFusion
service and its actual Query TaskContext, memory pool, cancellation, result
bounds, Run Evidence transport and final source guard. Avoid a full-table
MemTable or a DuckDB result materialization before applying result limits.

DuckDB C++ allocations and buffers are separate from DataFusion reservations.
DuckDB `memory_limit` is not a complete RSS bound and a Query account does not
automatically pay for native engine allocations. P1 must identify a finite
admissible reader path, allocation ownership, interrupt/drain and batch lifetime
before P5 exposes rows. All managed copied Arrow arrays, queued batches, controls, errors and aliases
retain original admitted payment. ADR-0218 explicitly excepts only its exact
native C++ boundary; native buffers, heap/RSS/read volume remain unmeasured.

### Dependency policy

The current engine stays DataFusion 55.1.0 / Arrow-Parquet 59.3.0. Probe exact
DuckDB candidates under `spikes/duckdb-readonly/`, outside the application
workspace, with an independent lockfile and original source/license identity.
Compare stable C-API v1 through `libduckdb-sys` with higher-level bindings;
reject an implicit Arrow 60 upgrade, ambient system library, runtime download
or unstable API chosen merely to make the ordinary example work.

P0 adopts no dependency pin. Successful probes must precede a dependency ADR,
manifest/lock review and application/architecture feature-cohort checks.
Malformed storage, large values, unsupported types and engine errors must
produce contextual bounded failures, without panic or partial publication.

## Pull-request sequence

Each row is independently reviewable and may split further. Open draft PRs for
dependent slices with explicit base/head relationships. The owner's request
authorizes commits, pushes and PR creation. The owner's later instruction also
authorizes merging each completed PR. Do not merge or rewrite another task's
branches. A source-only experiment does not
qualify an application feature or a native path.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| P0 | Scope ADR, this plan, cited research and current-document links | Fact/link/diff checks and independent scope review | Merged [#739](https://github.com/prisena/prisena/pull/739); `d1464728` |
| P1 | Excluded exact-version source/locking/reader probe | Locked tests and warnings-denied Clippy; real clean/WAL/locked/corrupt fixtures; exact Arrow handoff, cancellation/drain and cleanup; no app dependency | Merged [#745](https://github.com/prisena/prisena/pull/745); `a74f2a7e`; excluded tests and strict Clippy pass |
| P2 | Descriptor acquisition and exact native dependency adoption | Source/pin decisions, checked authority and native compatibility | P2a/P2b complete; #779/#789 merged. ADR-0218 permits only qualified local-development native C++ coverage after `cf2f1997b94702d893e80ba73150305c37620d65` gates. |
| P2a | Connection-bound Submit-owned descriptors, early refusal guards and Host-owned Worker scratch | Ownership/error/channel/drop/poison/reap tests, strict checks and paired native regression | Complete; integrated 30-selection matrix and scoped native Query/Quit pass; [#748](https://github.com/prisena/prisena/pull/748) merged as `384515e6` |
| P2b | Declarative standalone OFD lease/negative-sibling admission | Typed policy/path/identity/deadline/refusal and real native lifetime tests | #765 merged; the old seven-None generic cohort remains historical. DuckDB is now the single enabled exact-source policy, without broader source authority. |
| P2c | Exact native dependency/private bridges | Source/feature/artifact/architecture qualification and explicit risk policy | #779 merged; ADR-0218 accepts only local-development C++ coverage after `cf2f1997b94702d893e80ba73150305c37620d65` gates. ARM runtime source `5f7b5c47`, Intel compile/link only; no RSS or release claim. |
| P3 | Neutral bounded database catalog Query bindings | Rust-owned wire/generated changes, actual registered-table evidence and frontend completion; schema/name/collision/empty-catalog tests; old plugin regression and native Query smoke | Complete neutral component under accepted ADR-0219; source-bound workspace/strict, 34-selection matrix, frontend/browser and legacy native Query/retention/Quit gates pass; later main integration has a shared-source byte audit and affected Hudi checks; [#777](https://github.com/prisena/prisena/pull/777) merged as `ca2114f0` |
| P4 | DuckDB leaf and metadata-only generic plugin | Declaration/registration/selection/conformance; bounded catalog/Document and malformed-file tests; native Open and table navigation | Scoped metadata native workflow complete at `b99d1001`: inspection, refusals/recovery, Open Latest, appearances/minimum window, last-owner/loss/Retry/Quit pass ([record](research/duckdb-metadata-native-verification-20261027.md)). Historical leaf 31/1, plugin 8/1 and Hosted 5/strict cohorts remain separate; broad automated/resource/row gates are not inferred |
| P5 | Selected-table Preview/shared read-only SQL and scoped policy | Managed/alias/source/Job tests, current integration matrix/strict and native workflow | Final local-development acceptance `cf2f1997b94702d893e80ba73150305c37620d65`; actual signed ARM rows at `5f7b5c47`, current `cf2f1997` automation and exact remaining-gate receipts in the [record](research/duckdb-local-readonly-development-verification-20261027.md); historical fe0/other nonpasses retained. |
| P6 | Real Browser Mock replies, consumer tests and historical verification ledger | Actual Worker recorder, generated validators and bounded presentation consumers | Separate #819 recording slice; 29 real replies, no production runtime change or new native acceptance. |

## Verification

- P0: check facts against source, relative links, preserved accepted ADR bodies
  and `git diff --check`. No native support claim.
- P1: preserve independent lock/source identities; run format, locked tests,
  strict Clippy, exact feature/Arrow tree checks and adversarial probes. Include
  a writer with committed WAL, every recovery sidecar, conflicting live writer,
  checkpointed clean DB, nonregular/symlink siblings, concurrent source change
  and rename-over. An ordinary successful SELECT is only one test.
- P2–P5: apply the [repository verification matrix](../AGENTS.md#verification-matrix):
  Rust format/workspace locked tests/strict Clippy, Bun tests/build, wire/plugin
  generation/import/selection and engine-free Host/Worker gates as affected.
  Review both individual and combined selections and exact dependency graphs.
- Native: follow [LOCAL_ACCEPTANCE.md](LOCAL_ACCEPTANCE.md) with a freshly built
  matching Host/Worker pair bound to a Git commit. Cover native chooser and
  Explorer, malformed/locked/WAL refusal and recovery, real catalog/table
  routes, Preview, aggregate/JOIN Query and actual Plan/Profile, canceled work,
  source changes/Open Latest, Worker Retry and retained Runs after File closure.
  Close the last source/Run owner and verify source FDs, locks and scratch
  cleanup before ordinary Quit; report exactly which cases ran.
- Visual: System/Light/Dark and the minimum native window; large catalogs stay
  paged or virtualized, keyboard routes/focus and unavailable-object guidance
  remain usable. Browser Mock verifies presentation only.
- Fixtures: deterministic tracked generator and deliberate small fixtures;
  never overwrite the canonical Parquet file. Keep large/adversarial generated
  files and logs ignored. Assert independent expected values across two schemas,
  duplicate table names, quoted identifiers, empty tables, NULL and supported
  scalar/nested types; document excluded types without coercing them silently.

The generated macOS test entry places the catalog, Host lease, selected-table
Preview and operation conformance cases beside the adapter. The shared Worker
row probes use the same fixture and native-capacity test mutex while they
observe the real runtime and its Query ledger.
[B3d test mapping](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#b3d-duckdb)

The chronological entries below preserve their original source and stage. Their
then-pending statements do not override the current closeout scope above.

## P2 preparation from the excluded source review

The candidate uses Host-acquired whole-file OFD read leases, whose ownership
survives `SCM_RIGHTS` and unrelated closes. Original POSIX process locks do not
provide that ownership. A lease must remain with the selected descriptor until
the Session and in-flight readers retire. The source policy is declarative and
neutral: the Host must not special-case a DuckDB format name or accept suffixes
from a WebView request. The validated native Open declaration freezes the
bounded suffix policy. The Host owns actual identity/negative observations;
the unchanged private source grant carries the original FD, and the Worker
observes its own later Session Revision rather than an invented Host witness.

The earlier prepare path sent the source descriptor before all submission
checks and left rejected/unclaimed rights until later inbox eviction. The P2a
candidate now retains descriptors locally until Submit and uses an early Worker
claim guard for admission refusal. Each preparation has a weak binding to its
original connection allocation; a foreign attempt fails without consuming it.
One connection shares a quota of 64 retained prepared source/output rights
across all preparations, with capacity returned after each physical descriptor
closes. This is separate from transient opens, Worker inbox capacity and
whole-process FD/memory accounting. Ambiguous send/Submit failure fences the
epoch for actual termination/reap. Released grants retire their original FD
owner while already-issued aliases retain their selected object independently.
This establishes the P2a candidate lifetime seam. P2b builds its opt-in generic
lease on that seam; it adds no DuckDB application reader.

P2a also implements Host-owned private scratch through process reap, with
descriptor-relative no-follow identity checks before removal. Unit tests cover
normal exit, SIGKILL, startup/creation failures, replaced or moved roots and
cleanup bounds. Actual paired native startup, source delivery and cleanup are
recorded below, including the failed original Quit and its verified repair.
Host-crash orphan recovery remains unimplemented.
The excluded OS probe's real writer-conflict results remain separate from
application source-policy adoption in P2b.

## Execution evidence

### P4 metadata source candidate, 2026-10-26

`codex/duckdb-plugin` adds the first DuckDB Open/Metadata Preview declaration,
exact Host file-lease policy and development selection. The generic Document
projects schemas, base tables, unbound views, columns and normalized grouped
constraints in fixed windows; row counts remain unknown and no Preview/Query
capability is declared. The [source-stage record](research/duckdb-metadata-plugin-source-verification-20261026.md)
separates completed frontend/source, locked component and in-process Hosted
checks from pending full-selection/native/application gates. This intermediate candidate does not complete
the full read-only Preview/Query goal. That source-stage checkpoint preceded
the separate native follow-up below.

### P4 scoped metadata native workflow, 2026-10-27

The signed ARM pair at clean `b99d1001` completes the actual metadata workflow:
two schemas/three base tables/one view, grouped constraints and quoted names;
three exact WAL sibling refusals, real writer/corrupt refusal and recovery;
held-original rename/Open Latest with independently retired locks; real
400×270 System/Light/Dark; last-File FD release; Worker-loss/reap, Retry without
automatic Open and explicit Reopen; ordinary native Quit and all three exact
scratch retirements. Existing Parquet COUNT 6,000, generated `region` COUNT 5
and retained-Run FD release pass separately in the same selection. The
[native record](research/duckdb-metadata-native-verification-20261027.md) binds
artifacts, observations and excluded failed-resize/wrong-route attempts.

This completes the intermediate metadata native stage, not the full DuckDB
goal. The source-stage component/strict results retain their original cohorts;
no new full workspace/selection result is inferred from GUI evidence.
ADR-0218 remains Proposed, native C++ heap/RSS/read accounting remains
unqualified, and P5 Preview/multi-table Query remains separate.

### Historical P5 declared row source candidate, 2026-10-27

The adapter and generated declaration now wire selected-table Preview,
`schemaQualified` Query and complete eligible-catalog hints. This is declaration
and source integration, not an executed new Open/hint/row Job. The prior clean
`005e7bb8` test-only phase passed 303 component tests/four ignored and its
frontend build; its selected Worker executable linked but was not run. The
[source record](research/duckdb-row-source-candidate-20261027.md) separates those
cohorts and the activated frontend nonpasses/scoped corrections. The later
same-postimage checkpoint passes 2,433 frontend tests, the development build
and 15 generated plugin outputs; actual Hosted/strict/selection/application row
gates remain unrun. ADR-0218 stays
Proposed and its native heap/RSS/read-volume boundary remains unqualified.

### P5 scoped automated completion at fe0bce50, 2026-10-27

A single clean natural five-package cohort at
`fe0bce50cf08904f629ace297b56fa480f1bf40d` passes all-target strict, then a fresh
build and all four component suites (57/one ignored, 33/one ignored, 139,
75/two ignored), six exact Worker listings, all ten DuckDB Hosted cases and all
seven unique neutral lifecycle cases: **321 passed, zero failed, four ignored**.
All twelve owned process groups are confirmed empty. No bundled-core C++
recompilation, warning suppression or budget change is used; existing external
warnings and every earlier nonpass remain preserved in the
[source record](research/duckdb-row-source-candidate-20261027.md#scoped-automated-completion-at-fe0bce50).

This closes the scoped automated entrypoint/value-lifecycle batch. It does not
complete the workspace/Worker feature matrix, current Intel or release cohorts,
new recordings, paired confined/native row workflow or P6 acceptance. P4's
`b99d1001` native metadata evidence stays separate. ADR-0218 remains Proposed
and native heap/RSS/read volume remains unqualified.

### P3 neutral catalog component candidate, 2026-10-26

The original `codex/duckdb-query-catalog` component candidate was committed as
`3a2b6fe4` from `7c451f22`. The scoped results below describe that historical
cohort, not qualification of the subsequently integrated source. Integration
now uses main `3b216dc4`, including merged P2a [#748](https://github.com/prisena/prisena/pull/748),
P2b [#765](https://github.com/prisena/prisena/pull/765) and the independent Hudi
leaf-caller change [#770](https://github.com/prisena/prisena/pull/770).
[ADR-0219](decisions/0219-bind-session-query-catalogs-with-qualified-relations.md)
records the cross-cutting layout/wire decision. No application DuckDB reader,
dependency, plugin selection or native row support is introduced here.

The source implements the compatible `query_binding` hook, declaration-selected
layouts before the actual TaskContext, full-key programmatic registration and
bounded plan-derived labels. New synthetic retained-provider tests cover two
schemas with equal bare names, exact JOIN values, CTE/scalar subqueries,
self-join deduplication, quoted Unicode/dots/quotes, reserved-like schema names,
empty catalogs, exact UTF-8/count limits, owning rejection/final failure and
interrupted-drain provider/account cleanup. Test-only schema aliases over the
existing Parquet reader additionally traverse the real Host/Worker Job channel:
JOIN COUNT 6,000, exact TaskContext/pool/options, original preparation/source
guard and account close, genuine running triple-sum cancellation and a
subsequent COUNT 6,000. They are in-process component tests, not a native
DuckDB artifact or reader-budget qualification.

That cohort's locked/offline, jobs 1, Rust 1.98.1 checks passed: contract 49, model 67;
SDK all-features 137; Query all-features 70 with 2 ignored; one selected
Parquet/Query Worker cohort 107 with 16 ignored. The initial focused executor 22/1
ignored and preparation 7 are subsets of that Worker result. SDK/Query and
selected Worker all-targets Clippy with warnings denied pass. Existing
inventoried Delta dependency warnings and the Apple linker unwind advisory
remain recorded; no dependency patch or warning-suppression workaround was
introduced. The initial default SDK build was deliberately interrupted before
linking to choose the one all-features SDK cohort; it is no test result.

The original generator suite passed 15 tests. Frontend typecheck, 117 focused tests
(836 assertions), and the frontend-only bundle pass. Generated checks confirm
98 Rust schemas, both TypeScript outputs and all 12 plugin generated outputs.
Legacy Open JSON omits absent catalog hints; Browser Mock recordings were not
edited or re-recorded. No engine cohort, Cargo lock or source/output authority changes.

The original synthetic fixture reported nine DOM/AX assertions for a 65-table
catalog in a 400×270 pane inside normal light Chrome. Follow-up found its
missing production workarea parent gave the editor zero height; those results
do not qualify a visible editor or the whole browser viewport. The ignored
fixture was corrected and that history retained. An actual 400×270 Chrome
check on `f21c4ee4` then found the catalog's first-page keyboard focus below the
visible popover. The narrow UI-only fix `48f9af75` keeps the caption and pager
visible while the names alone scroll. A fresh in-app browser passes all 12
populated/empty × System/Light/Dark cases at actual 400×270 and default
1280×720 viewports, including active-focus containment after Enter/Tab,
Escape return, 32/32/1 pages and no horizontal overflow. The default in-app
viewport is distinct from historical Chrome's 2560×1323. No source is read
and no Query executes in this fixture. Exact cohorts, failures and remaining
gates are recorded in the [P3 verification record](research/session-query-catalog-verification-20261026.md).
An initial independent backend review reported no concrete findings. A later
focused review found one P2 issue: declared engine options could override the
layout's `information_schema` flag before TaskContext construction, with refusal
only at registration. Actual TaskContext and native declaration counterexamples
and the generator test failed before the fix. The layout is now reapplied after
engine assignments, while generator/native/settings validation rejects this
reserved option; no existing repository plugin assigns it. The selected public
native-admission regression avoids the lifecycle-gated private helper (an initial
filter there executed zero tests and was not counted as evidence). This late
finding/fix does not turn the initial review into a claimed final zero-finding
review. A separate independent review of the final policy delta reports no
concrete remaining findings. Rebase integration retains both declared native
lease and Query-layout policies, regenerates all seven native declarations and
wire outputs, and adds Hudi's absent catalog compatibility fields. On the
integrated candidate, locked/offline jobs-1 contract 50, model 67 and schema 6
tests pass; generator 16 tests/298 assertions, typecheck, rustfmt, 98 schemas/two
wire outputs, 13 plugin outputs and diff checks pass. An independent auto-merge
audit found no source-policy/lifecycle regression; accepted ADR-0216/0217 bodies
and the merged Host/source implementation are unchanged. These bounded rebase
checks do not requalify the historical SDK/Query/Worker execution results.
The integrated Rust source `f21c4ee4` subsequently passes 1,814 workspace tests
with 28 ignored across 71 suites and strict Clippy after normal icon setup;
the earlier missing-icon setup failure is not counted. The Rust source is
unchanged by `48f9af75`, whose final frontend suite passes 2,416 tests/37,694
assertions, build and 17 selections. At clean `800ff94d`, the subsequent
canonical 30-selection Worker matrix passes 54 suites/2,085 tests with 289
ignored, graph and strict checks. Its first disk-guard stop remains an
incomplete nonpass. The paired native legacy regression at that same source
passes Open/Preview, data/metadata/information-schema queries and their JOIN,
retained Run/source-FD release and ordinary Quit/scratch cleanup. The
[verification record](research/session-query-catalog-verification-20261026.md)
binds the exact pair and evidence scopes.

A later rebase preserves main `2e3697e8`'s independent Paimon metadata plugin
and current acceptance records. Its absent catalog compatibility fields,
legacy layout and retained-overview audit refusal are explicit; official
outputs now include eight declarations and 100 Rust-owned schemas. Historical
`800ff94d` results do not qualify this newer integration. At clean `08fc484f`,
current workspace tests pass 1,861 with 28 ignored across 75 suites and strict
Clippy passes. The canonical 34-selection matrix passes 2,303 with 319 ignored
across 62 suites; all 48 test commands, graph and strict checks complete.
Frontend tests pass 2,417/37,709 assertions, build and 18 selections; generated
plugin/wire, imports, marks, format and engine-free Host graphs pass. The
independent narrow integration audit reports no concrete findings. Exact
source/log/cleanup scopes are in the verification record. A fresh signed debug
Host/release Worker pair on clean `08fc484f` passes native Open/Preview,
data/metadata/information-schema SQL and JOIN, retained Runs, same-process
source-FD release and ordinary Quit/exact scratch cleanup. The Worker is
bit-identical to the older selected Worker; the new GUI/process observations
remain independently recorded. ADR-0219 is accepted on 2026-10-27. P3 is complete
as a neutral component, without a DuckDB row capability; publication is tracked
in [#777](https://github.com/prisena/prisena/pull/777).

The same `08fc484f` signed pair additionally passes actual native 400×270-point
System/Light/Dark legacy Parquet binding help, visible focus/Escape, real JOIN,
retained Run, same-process FD 1→0 and ordinary Quit/exact scratch checks. Its
28-file record remains distinct from the synthetic dynamic-catalog browser.
Later fixed-main `4ba666f0` adds only HDFS documentation/excluded proofs and
Hudi-owned active metadata relative to this shared source. A byte audit
preserves 5,454 shared shipping/build/wire/dependency inputs. The inherited
Hudi timeline test initially fails compilation for its missing Overview field;
the test-only `query_catalog: None` fix at `2cd76563` passes Hudi 25 units,
selected Worker 11/one ignored and both all-target strict checks, alongside
affected frontend/build/generated gates. Full workspace/matrix/native evidence
stays bound to `08fc484f`; the verification record states each source scope.

- 2026-10-26: P0 starts from clean remote `main` at `21ed0d918a7777f78e4bc76eec1809847a4bef29`
  in the isolated `duckdb-readonly` managed worktree. GitHub API confirms that
  main SHA. The original checkout is the unrelated open #738 branch and is
  preserved. Free disk was about 107 GiB; no build caches were removed.
- [Official-source research](research/duckdb-readonly-plugin-research-20261026.md)
  records candidate versions, C/Arrow choices and WAL/source constraints. These
  are research findings, not executed compatibility or native acceptance.
- P0 [#739](https://github.com/prisena/prisena/pull/739) contains the scope and
  plan at `667b0b92`. Independent review found and corrected a research sentence
  that could exclude the accepted multi-table Query scope, and made crashed/
  reaped-Worker snapshot cleanup explicit. Local link targets in all eight
  changed documents exist, `git diff --check` passes and existing accepted ADR
  bodies are unchanged. No merge was requested or performed.
- P1's [excluded probe](../spikes/duckdb-readonly/README.md) uses an independent
  90-package lock and unmodified published `libduckdb-sys =1.20000.0`, only
  `bundled,capi-v1,cc` in the actual native unit. All four Arrow packages are
  exactly 59.3.0. The application manifest and lock are byte-for-byte unchanged.
  The published source's actual version label is `v2.0.0-dev88614`; its runtime
  source ID `d54cbbe3df` matches the official 2.0.0 tag commit. Both exact runtime
  values are asserted before returning an opened reader. The packaging-label
  anomaly remains explicit for later dependency adoption.
- Final Rust reader source SHA-256
  `27c6693782172e61ccbd448a2f087c1bc237724349ecab3db3148308ee583cd3`
  passes 11 tests in 4.15 seconds under pinned Rust 1.98.1, locked/offline, two
  build jobs. One ignored subprocess helper actually runs and exits with its
  expected crash code inside the WAL test. The measured native test executable
  SHA-256 is `d340bc48395c458a95fc7e4f462c25c8e1c2ba6f9a548ac2ef04736d65b5d41b`.
  The tests cover the admitted original FD through private snapshot and native
  rows, both-direction real-engine/OFD conflicts, catalog/quoted identifiers,
  scalar values/NULL/unsupported types and logical copy limits, effective
  security settings, pending-created cancellation and wrapper-handle cleanup.
  Actual committed WAL is refused by the source probe; direct native read
  returns two rows while a blind main-file copy returns one. Original database
  and WAL bytes remain unchanged.
- Final Python source SHA-256
  `adcd5bdc45e23a009d2f5af28bcf1fff4529ebca07d632dfafd4cd0a61f20b4c`
  passes 15 tests in 1.858 seconds on macOS 27.0.1 arm64 / Python 3.12.10.
  An independent source review found and fixed final-copy deadline and repeated
  admission-state defects; it reran the affected OS tests. Independent Rust
  review verified the exact native pending/chunk ownership implementation and
  final composition, with no remaining actionable findings. These tests do
  not qualify actual application source delivery, C++ allocator/P/W budgets,
  DataFusion multi-table Query or native GUI behavior.
- Probe lock SHA-256 is
  `54b35772c2834405e9a90490ac5e199e3bdf2c5507afee98f58e92e9893b0133`.
  Final format, diff and local-link checks pass. Earlier configuration/version
  non-passes and the stale dependency-graph Clippy attempt are retained in the
  probe README. Final all-target locked/offline Clippy with warnings denied
  passes in 4m08s on the frozen source/lock. P1 is complete as an excluded
  compatibility/source experiment; P2 application adoption has not begun.
- P0 [#739](https://github.com/prisena/prisena/pull/739) and P1
  [#745](https://github.com/prisena/prisena/pull/745) were squash-merged as
  `d1464728` and `a74f2a7e`. Their publication/merge does not create new native
  evidence. P2 source delivery continues in separate slices.
- P2 is split into reviewable P2a lifecycle, P2b source lease policy and P2c
  dependency slices. [ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md)
  records P2a. Preparation now retains rights locally, identifies its original
  connection through a weak reference and allows one Submit; the Worker claims
  both rights before admission and closes inbox/epoch on channel end. Released grants drop their
  original FD ownership while active aliases retain the opened object. The
  Host creates/validates scratch and owns bounded cleanup after actual reap.
  Early independent review found and fixed pre-RAII scratch creation cleanup
  and cross-connection prepared-right delivery. Later regressions cover poisoned
  release, foreign-connection preparation, the shared 64-right quota and physical
  close before capacity return. The completed broader automated results below
  supersede the earlier affected-only counts; paired native/GUI acceptance is
  still pending.
- Cross-PR documentation reservation: parallel Paimon draft #740 also chose
  ADR-0210, while Hudi #741 reserves ADR-0213. The current DuckDB scope is
  unambiguous by its file/link, but current numeric identities must be reconciled
  before combining those independent lines. Preserve accepted bodies during
  that administrative correction; no Paimon/Hudi scope is imported here.

### P2a automated verification, 2026-10-26

These results cover the P2a candidate committed as `1df845fb`. Logs are
ignored local execution artifacts under `.scratch/`; they do
not constitute a paired native build, spawned application acceptance or GUI
evidence. No DuckDB application dependency, plugin declaration, source lease,
snapshot reader or row capability is admitted by these checks.

| Check | Completed result |
| --- | --- |
| `cargo test --workspace --locked` | 1,619 passed, 0 failed, 25 ignored; `.scratch/p2a-workspace-tests.log` |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed with no workspace warnings; `.scratch/p2a-workspace-clippy.log` |
| `bun test tests` | 2,398 passed, 0 failed, 37,544 expectations across 208 files; `.scratch/p2a-bun-tests.log` |
| `bun run build` | Frontend type-check, production bundle/import checks and no-recordings check passed; `.scratch/p2a-frontend-build.log` |
| `bun run format-plugins:check` / `bun run plugin-imports:check` | All 12 generated registration outputs current; plugin import boundaries passed |
| `bun run marks:check` | 114 Semantic Marks verified |
| `bun run frontend-selection:check` | All 15 selections passed; `.scratch/p2a-frontend-selection.log` |
| `bun run wire:check` | 98 schemas and both generated TypeScript outputs current; `.scratch/p2a-wire.log` |
| `bun run format-host:check` | Host and schema-export graphs engine-free on both macOS targets; `.scratch/p2a-host-graph.log` |
| `bun run default-worker:check` | All 26 Worker selections, plugin feature modes, SDK/generator tests, strict Clippy and graph checks passed; 48 test suites total 1,722 passed, 0 failed, 255 ignored across repeated cohorts; `.scratch/p2a-worker-matrix.log` |

The successful strict workspace Clippy command still reports eight existing
warnings from the unchanged external vendored `deltalake-core` dependency and
a `proc-macro-error2` future-incompatibility notice. These are dependency
diagnostics, not warnings from the workspace packages or new lint allowances.

### P2a native regression and ordinary-Quit non-pass

Draft [#748](https://github.com/prisena/prisena/pull/748) is stacked on P1 #745.
An isolated default-selection debug Host/release Worker bundle was built from
`1df845fb`, using identifier `app.prisena.p2a-native-20261026`. Local ad-hoc
signing corrected the bundle's initial incomplete resource signature; strict
signature verification then passed. Its final Host SHA-256 was
`60b97a04738f1811f0aaa58435adfcf9008fcd386c8fa8ce264a74e869c291a0`,
and its Worker SHA-256 was
`2bdb1e70003056100ebcd4b935a1f12b6afb5058628c6d8471bb77c8272f4a77`.
All seven actual ignored spawned-Worker tests passed on those signed Worker
bytes; the independent confined-source mechanism passed 37 checks.

The real GUI exercised native picker cancel, Open/Preview paging (6,000 rows,
12 Row Groups), data and retained-metadata COUNT, executed Plan/Profile, real
Query cancellation followed by a successful COUNT, malformed-Open refusal and
FD release, sourceChanged/Open Latest, descriptor identity after rename-over,
Parquet Generate/reopen (five region rows), retained Run after File close,
all-Tabs source-FD zero, and Worker SIGKILL/Retry. The old Worker was reaped and
its exact scratch directory removed; Retry made a new PID/epoch/directory and
a fresh COUNT returned 6,000. These are scoped regression observations, not
DuckDB application acceptance. System appearance was observed; no new full
theme/minimum-window acceptance is claimed. A second small region generation
completed while attempting a larger cancel case; genuine Generator cancellation
was not exercised in this run.

**Ordinary Quit failed:** both native Host and Worker PIDs ended, but the exact
empty scratch directory remained. A fresh-app, single-Open, ordinary-Quit
reproduction failed the same cleanup assertion without Query, Generate or Retry.
The actual supervisor regression blocked shutdown before Worker cleanup and
observed `(shutdown_pending, concurrent_shutdown_returned) = (false, true)`;
both values were premature. Starting shutdown had been mistaken for completing
it, allowing a reentrant native exit request to bypass waiting.

The follow-up separates `shutdown_complete` from the admission fence and makes
concurrent shutdown calls join the same completion. The real supervised-Worker
regression changed from red to green; the full Host suite passes 93 tests with
six ignored, and strict Host library/test Clippy passes. This fixed a real
concurrent-shutdown defect but did not fix ordinary native Quit by itself:
source `75fccb40` still failed through both Cmd+Q and the application's Quit
menu. A temporary tagged trace observed `Ready → Exit` with shutdown still
pending, and no `ExitRequested`. The default AppKit Quit selector reaches the
final exit event directly; the application had cleaned up only in the
preventable-request branch.

The next follow-up shares one shutdown routine between both branches. The
preventable request keeps its asynchronous wait; final `RunEvent::Exit` joins
shutdown synchronously before the native callback returns. An actual
`Ready → Exit` regression first failed with skipped cleanup, then passed with
the synchronous branch. All 128 Tauri unit tests pass (four ignored), and
strict Tauri all-target Clippy passes. Temporary trace instrumentation is
removed from source; its ignored logs and source snapshot remain diagnostic
evidence. A clean matching build from `7c451f22` then passed the original
single-Open/Cmd+Q reproduction and a second active-Query/native-menu Quit: both
Host and Worker ended, and each exact captured scratch directory was removed.
The [scoped native record](research/prepared-descriptor-native-acceptance-20261026.md)
binds those observations to their executable hashes. No new appearance or
Generator cancellation result is inferred.

The owner subsequently authorized merging completed PRs. P0 #739 merged as
`d1464728`; P1 #745 merged as `a74f2a7e`. The repository permits squash merges
only. P1 was rebased with an identical file tree before merging; P2a was then
rebased onto main. Main had independently gained Hudi planning documents,
which introduced no application-code change into this native regression.

### P2a final test stabilization and integration

The complete workspace rerun exposed a test publication race: the diagnostics
receiver increments its packet counter before publishing to the queue. Waiting
on that counter did not fence the subsequent drain. The original real-overflow
test failed 17/3,000 isolated repetitions; the test now waits for its actual
Begin/Partial/End observations and passes 3,000/3,000. Production diagnostics
behavior is unchanged. A real macOS descriptor-lane pressure regression also
passes under a kill/reap watchdog: the unchanged send path refuses a full queue
in about two seconds without delivering the ticket/right, then succeeds after
drain. This baseline test does not claim an existing macOS send hang was fixed.

On production source `7c451f22` plus these two test-only changes and the SECURITY
ownership correction, the locked offline workspace rerun passes 1,622 tests,
zero failures and 27 ignored across 65 suites. Full strict workspace Clippy
passes with the same external dependency diagnostics listed above. Logs are
`.scratch/p2a-final-workspace-tests-rerun.log` and
`.scratch/p2a-final-workspace-clippy.log`; these changes do not alter the native
production source cohort.

Before publication, upstream independently merged Hudi/Paimon stages, including
Paimon ADR-0214/0215. The still-proposed P2a record was administratively
renumbered to ADR-0216; its former number was never an accepted decision here.
P2b source admission and P2c dependency/resource policy reserve ADR-0217/0218.
This does not import another chat's branch or grant DuckDB source/row authority.

Integrated with upstream `384af331`, the final stage passes 1,746 workspace
tests/27 ignored, strict workspace Clippy, 2,403 Bun tests, production build,
17 frontend selections, 98 schemas/two TypeScript and 13 plugin outputs,
engine-free Host graphs, 114 marks/imports/format checks. All 30 Worker selections
pass, including the added Hudi modes: 54 repeated suites total 1,886 passed,
zero failed and 289 ignored; strict mode/graph gates pass. A clean `35eacdd3`
native pair passes actual COUNT 6000/Plan/Profile and native-menu Quit during
a running triple JOIN, with Host/Worker gone and exact scratch removed.
Independent integration review reports no open finding. ADR-0216 is accepted;
this completes P2a, without adopting a DuckDB source or reader.

### P2b generic source-policy implementation, 2026-10-26

Proposed [ADR-0217](decisions/0217-admit-declared-standalone-file-read-leases.md)
records the implemented generic opt-in mechanism. The Rust declaration and
native source generator freeze the closed lease mode, byte cap and at most four
literal suffixes. Validated selection/deferred binding preserve the policy;
typed preparation accepts only a matching actual lease and path. The picker and
core preserve the original basename, final admission checks happen before any
right, and the Worker checks received read-only regular-file kind and static cap.
The original OFD remains with existing source/Session/issued aliases to last
close. All six production declarations emit `None`. No DuckDB app dependency,
plugin, row path, parent grant, path fallback or copy requirement is added.

Source-based synthetic tests cover policy closure/limits, plain-file and
cross-policy/path refusal, final deadline/sibling/source-change refusal with
no rights sent and a healthy connection, deterministic would-block/clock/final
mutation checks, same-lane fresh delivery after refusal, fresh Open Latest admission, initial
and raced leaf aliases, replacement identity, hard links, read-only Worker
installation/cap checks and real Host→SCM_RIGHTS→Worker→Session OFD retention
through orphan-result release. Primitive tests additionally exercise POSIX/OFD
interoperability, unrelated closes, queued/delivered/unread rights, last-alias
release and permission errors that cannot qualify absence. These tests prove
mechanism; they do not qualify a repository producer or a native reader cohort.

The engine-free Host/contract/runtime/core unit suite passed 551 tests with
11 ignored native/helper entries in `.scratch/p2b-engine-free-tests.log`.
The new source-lock helper subprocesses are explicitly run by their parent unit tests.
Strict Clippy for those packages passed with warnings denied in
`.scratch/p2b-engine-free-clippy.log`. Official `format-plugins:write` and
`wire:write` regenerated the six native registrations, 98 schema registry outputs
and the two TypeScript outputs; most schema files remain byte-identical.
SDK `--all-features --lib` passed 136 tests and its strict Clippy gate;
`.scratch/p2b-sdk-tests.log` / `.scratch/p2b-sdk-clippy.log` retain the results.
The SDK test link reports a macOS large `__eh_frame` compact-unwind
notice; strict Clippy reports no workspace warning. The selected Worker command
`cargo test -p prisena-default-worker --no-default-features --features plugin-parquet,query,generate --lib --locked --offline -j 1`
passed 99 tests with 16 ignored, including the synthetic generated-SDK policy
agreement/refusal test. Strict Clippy with the same features and `--lib --tests
-- -D warnings` passed. Logs are `.scratch/p2b-selected-worker-tests.log` and
`.scratch/p2b-selected-worker-clippy.log`. The Worker test link has the same
compact-unwind notice; unchanged vendored Delta emits its eight dependency
warnings and `proc-macro-error2` its future-incompatibility note. These are not
new workspace lint allowances or a spawned native acceptance result.

The frontend suite passed 2,399 tests with 37,579 expectations across 208 files;
`.scratch/p2b-bun-tests.log` records that final run. Exact integer/UTF-8/control
literal generator assertions also passed all 14 focused tests with 287 expectations
in `.scratch/p2b-generator-tests.log`. The production frontend build/import/
no-recordings checks passed, as did all 15 frontend selections, 114 Semantic
Marks, generated plugin checks, `wire:check` and engine-free Host/schema graphs
on both macOS targets. Their ignored logs use the `.scratch/p2b-` prefix.
The final P2a rebase, broader/feature matrix, fresh paired native workflow and
actual DuckDB adoption remain separate pending gates; P2b is not natively
accepted by these results.

The final delivery review found that dropping lease proof before the send loop
could let a retry pass the original admission deadline. The final code keeps
the full lease and parent through send success/failure, uses `MSG_DONTWAIT` and
checks the original deadline, identity and exact siblings after lane-lock
acquisition and before every attempted send/retry. Deterministic injected
would-block/clock/mutation tests send no datagram after local refusal and prove
fresh delivery on the same lane. Late original-deadline refusal, queued/received
OFD retention and actual last-receiver close are also covered. The 551-test and
selected-Worker/strict/wire results above were rerun after that fix; standalone
Host evidence is in `.scratch/p2b-host-retry-{tests,clippy}.log`. These remain
cooperative checkpoints around syscalls, not a kernel hard-timeout or atomic
global filesystem transaction.

The earlier source-level concern about an unbounded old Darwin send was not
confirmed by the real kernel-pressure check. On Darwin 27, a full blocking
AF_UNIX datagram receiver returned ENOBUFS for flags-zero sends, the existing
helper returned its bounded two-second error without delivering the source FD,
and a fresh send succeeded after draining. P2a therefore keeps its production
flags unchanged and adds that baseline-green pressure coverage. P2b's per-call
`MSG_DONTWAIT` is an explicit guarded-delivery policy; its concrete admission
fix retains the original lease/deadline checks through retries. No old macOS
blocking hang, Linux result or memory-pressure behavior is claimed here.

### P2b integration baseline

P2a [#748](https://github.com/prisena/prisena/pull/748) was squash-merged as
`384515e6` after its complete automated and scoped native gates. The P2b source
candidate `4ac4c008` was rebased onto that main, preserving the accepted
ADR-0216 body and all final-Exit/shutdown/test repairs. The newly merged Hudi
plugin's absent source policy was generated through `format-plugins:write`;
all seven current declarations remain `None`. The earlier six-plugin results
above retain their historical scope. Integrated checks/native regression are
being rerun before publication; this adds no actual DuckDB producer or rows.

The integrated first compile exposed an inherited test's now-missing `Errno`
import after the source helper stopped importing it for production. Adding it
inside `cfg(test)` fixed compilation. The inherited real-pressure assertion then
rejected the new helper's explicit `TimedOut` deadline result; the test now
accepts that result or the original kernel ENOBUFS/EAGAIN at the deadline, while
retaining its two-second bound, no-right/ticket delivery and post-drain recovery
assertions. The real focused case passes and the complete Host suite passes
118 tests/8 ignored. Both original integration attempts remain preserved; these
are test-only integration repairs, not a change to delivery or lease policy.

### P2b final descriptor-owner review

The integrated source `85062661` passes the full workspace (1,774 tests/28
ignored), strict workspace Clippy, frontend 2,404 tests/build, wire/Host graph
and all 30 Worker selections. These remain the recorded pre-review cohort.
Independent Spec review reports zero findings. Standards review found one P2:
`PreparedDescriptor::ready` destructured resource and quota into locals, whose
reverse drop order refunded capacity before closing a refused source.

Two refund-boundary regressions first failed against that implementation:
the Unix socket peer still read WouldBlock at counter zero, and a fresh actual
OFD writer was still excluded at counter zero after expired lease validation.
The fix creates an ordered `ReadyDescriptor` before all fallible checks. Both
regressions turn green; Host 120 tests/8 ignored and strict Clippy pass. A
test-only observer runs after the real counter refund and changes no production
release. Independent closure review confirms the P2 is closed, with no remaining
concrete issue. Logs are `.scratch/p2b-ready-refund-{red,green,host-tests,clippy}.log`.

Native UI acceptance of the earlier `85062661` pair was not completed: the
computer was locked. After the owner's manual unlock the stale isolated app
was normally quit before rebuilding. A fresh pair from the repaired source and
its new native regression remain separate gates; no DuckDB row acceptance is
inferred. The current generic plugin/source code and Worker feature composition
are unchanged by this Host-only close-order repair.

P2b completes at repaired production source `5585c5ea`: final workspace
1,776 tests/28 ignored and full strict Clippy pass; all seven real spawned-Worker
cases pass against the exact signed Worker and repaired Host library. The
fresh native GUI verifies Open/Preview, data COUNT6000, metadata COUNT12, actual
Plan/Profile, retained Run after File closure, same-live-process source FD1→0
and ordinary Cmd+Q with actual Host/Worker disappearance and exact scratch
removal. All 17 frontend selections, 114 marks, imports and formatting pass.
[The scoped verification record](research/standalone-file-lease-native-verification-20261026.md)
keeps the pre-fix 30-selection matrix separate from the Host-only repair and
records the concrete non-passes/reviews. ADR-0217 is accepted for this generic
mechanism. No repository producer enables it and ADR-0218 remains unadopted;
actual DuckDB source/reader/catalog/rows are still required.


### P6 real-recording preparation, 2026-10-27

The existing ignored `record_browser_mock_payloads` test now has a macOS
DuckDB branch. It reuses the real Hosted Open/Some-lease route, existing bounded
Document crawler and official `test-data/mock/documents/duckdb/` destination.
Its finite extra traversal captures the fixture's four relation pages and
three eligible Preview windows. One quoted three-table JOIN is recorded in
the existing collect/off modes, with actual result/default/NULL and binding
oracles. Four frontend consumption tests require those real files; missing
recordings fail instead of silently skipping. There is no new production
Mock mechanism, DTO, format registration or user SQL engine.

This is preparation only. The recording has not executed and no generated
payload is committed yet. A dedicated only-DuckDB Query test cohort, exact
nonzero ignored-test listing, frozen source/pin and a bounded allowed-output
fence are required before generation. The original tracked database remains
unchanged; the recorder uses its existing fixed neutral temporary copy.
Other plugins' recordings are outside this change. Source/temporary/output
identity and hashes, four actual consumption results, remaining matrices and
the matching final confined/native application workflow must still be recorded.

### P6 real Worker recording checkpoint, 2026-10-27

The existing ignored recorder actually ran at clean producer
`957601033dbec0fabfe5371eaca02f512d03fd29`, selected with only
`plugin-duckdb,query`: exact listing one test, then one passing recording test.
It created 29 real files (561,158 bytes): Open/index, 18 retained projections,
three Preview windows and the same quoted three-table JOIN in collect/off
profiles. The original fixture and every other frozen input/recording remained
unchanged; all three owned process groups exited and the neutral source has no
remaining FD owner. No new bundled-core compilation occurred.

The first consumption run passed three tests and failed one invalid comparison
between the source Revision and its SDK wire ID. The test-only correction uses
the existing Query frame decoder with the actual Job, SQL and raw source
Revision, checks the stable native target across both profiles, and retains the
existing Evidence decoder. The corrected four tests pass with 50 assertions;
all 29 original recording hashes and the neutral source remain unchanged. The
first nonpass is preserved; no recording or production binding was rewritten.

This closes real recording/finite consumption only. Current-main integration,
broader checks, browser presentation and the final paired native row workflow
remain pending. See the [recording record](research/duckdb-browser-recording-verification-20261027.md)
for exact producer/artifact and output provenance.

### P6 workspace lifecycle failure and repair, 2026-10-27

The first full-workspace attempt at `9780d3be` stopped before tests when Cargo
created a new empty natural DuckDB sys unit. After separate review and resource
coordination, the next attempt built that exact `f11b7cee14c70314` unit without
copying artifacts or changing fingerprints. Source checking verifies the 29
published sys and 4,120 expanded core entries. Its 304 core and one registration
objects are ARM64/macOS 26.0; this source/archive proof is separate from native
application and bridge qualification.

That workspace run then failed three existing generic Query lifecycle tests:
`canonical_value_hold_outlives_active_guard_actual_task_and_runtime`, and both
collect/off `settlement_first_stop_unwind_*` tests. The Worker suite reported
49 passed, three failed and six ignored; later packages were not run. Its owned
process group exited naturally with code 101 and was empty. The earlier seven
neutral P5 cases do not include these three tests, so their earlier pass does
not supersede this failure.

Source diagnosis identifies `BoundQueryBinding`'s field order: its guard could
release the last schema/payment owner while its later provider field still
owned the input schema. Providers now precede the guard in destruction, while
`Drop` still requests source stop first. Two independent source reviews confirm
the change adds no allocation, clone, bound, wire field or new allowance. The
existing complete-Job value hold, single getter and every failing assertion
remain unchanged. This repairs the binding's own order; it does not replace
canonical ownership across runtime, encoder or escaped aliases.

The original failures and new core proof remain preserved. Execution of the
corrected workspace/strict/Worker matrices and final native acceptance is still
pending; no passing result is inferred from this source repair.

### P6 default-harness fixture isolation, 2026-10-27

The corrected `2e618faa` workspace run actually passes all three previously
failed Query lifecycle assertions. It then reaches the DuckDB leaf and reports
50 passed, seven failed and one ignored. Every failure reports
`NativeOwnerLimit` for the process-wide native database allowance; six occur at
the common fixture Open and one while the unwind case starts its next fixture.
The process group exits naturally with code 101 and is empty. This remains a
whole-workspace nonpass.

The default parallel test harness can start more than four unrelated native
fixtures in one process. Earlier scoped commands explicitly used one test
thread and did not exercise this fixture interaction. Source diagnosis finds
no remaining database owner in the unwind case: it drops the database, verifies
source Weak retirement and reopens a real writer before its next fixture.

Only the native test module now shares a mutex across its 31 ordinary tests
and one ignored subprocess helper. The guard is each body's first local,
covering direct Opens and the complete unwind loop; nested helpers do not
reacquire it, and exec'd children have their own process mutex. Pure tests and
each case's internal scan/interrupt concurrency stay unchanged. Recovering a
poisoned test mutex prevents cascading fixture failures; production native
mutexes, the four-database/eight-scan limits and all oracles remain untouched.

The original seven failures are preserved. Default-harness workspace execution
after this test-only isolation is still pending.

### P6 integrated workspace checkpoint and evidence-label repair, 2026-10-27

At clean `74f03cc547bfddbdea04c7fd99a8e87ca7488626`, the complete locked
workspace test command actually passes with the default parallel harness:
2,011 passed, zero failed and 30 intentionally ignored across the raw package
and doc-test summaries. All three prior Query lifecycle cases and all 57 leaf
tests pass. The original test assertions and production limits remain intact.
The owned process group exits zero and is empty; the native sys inventory is
unchanged. These raw workspace totals overlap earlier component suites and
must not be described as additional unique tests.

The next full all-target Clippy attempt is a preserved nonpass: the original
no-new-C++ guard stops its owned group while Cargo naturally compiles the leaf's
owned bridge against the sys headers. The sys core inventory remains unchanged
and the stopped group is empty. This is neither a Clippy success nor permission
to force an older artifact. A separately reviewed bridge-only allowance and
new coordinated execution are required; all other broad/native gates remain
pending.

The actual recorded DuckDB Browser Mock exposed a presentation error in the
shared evidence-chip renderer: its general tag style uppercases raw SQL table
identities, including quoted names and Greek delta. Only chips inside the
evidence-value container now disable that transform. Raw bindings, producer
labels, typed values and status tags are unchanged. The corrected frontend
passes all 2,438 tests (37,875 assertions across 213 files) and its production
development-selection build; the nine dist files contain no Mock recording.
Actual recorded Preview, quoted JOIN values, Plan/Profile and six System/Light/
Dark normal/minimum viewport slots are observed. All three normal-size table
bindings have computed `text-transform: none`; minimum presentation hides the
Properties sidebar responsively. Earlier screenshots invalidated by development
hot reload and a mistaken minimum-sidebar assertion remain excluded. The own
browser tab and Vite service are closed, System is restored and the viewport
override reset. These Mock observations cannot qualify native database reads,
keyboard-grid navigation or the final paired application workflow.

### P6 native-free feature-mode check, 2026-10-27

The explicit `--no-default-features` leaf attempt at `6519c6bc` actually runs
eight tests successfully. Its following all-target warnings-denied Clippy fails:
`ManagedVec::as_mut_slice` and `swap_remove` are compiled by `cfg(test)` but used
only by native constraints and scan-value owners. Both process groups exit and
are empty, and the sys core inventory remains unchanged. The whole two-command
phase remains a preserved nonpass.

Only these two private methods now require `feature = "native"`, matching their
existing callers. Their native bodies, allocation/ownership behavior, all
bounds and every test assertion remain unchanged. No warning suppression or
extra native dependency is introduced. The crate introduction now describes
the local development selection without its obsolete metadata-only wording.
Native-free test/strict and the affected integrated checks must pass on the new
source; no result is inferred from the feature annotations.

## Plugin guide qualification checkpoint

This checkpoint preserves the source and acceptance notes from the shared plugin guide. Dated records describe their named revisions and cohorts.

**Local DuckDB development:** [ADR-0218](decisions/0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md)
accepts the exact dependency/private bridges and native C++ coverage exception
only for the final qualified `duckdb-development` cohort `cf2f1997b94702d893e80ba73150305c37620d65`.
The [verification record](research/duckdb-local-readonly-development-verification-20261027.md) separates signed ARM rows at `5f7b5c47`,
current integrated automation at `cf2f1997`, final gates and older metadata.
User SQL stays in DataFusion; Open publishes the complete bounded eligible
catalog, including present-empty, and selected-table Preview shares the same
admitted base-table identities. Views/generated or unsupported whole tables
remain metadata. Source drain, runtime/provider Drop before encoding, the
canonical original `retained_value_owner`, actual managed payments and Job zero
checks remain mandatory; escaped controlled values retain their original debit
and fault the real account. No second retirement hook or invented allowance is
introduced. The native C++ decoder/catalog/execution/errors/chunks are outside
P/W under this explicit exception, not funded by a guessed scan allowance.
Native heap/RSS/read volume and hard native-call deadlines stay unmeasured.
All other readers keep their full funding requirements. Parquet remains the
default; no DuckDB writes, Generate, remote sources or arbitrary native SQL.
Recording/consumer publication is a separate presentation slice.
