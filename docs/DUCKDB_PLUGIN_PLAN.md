# DuckDB read-only plugin

Approved scope on 2026-10-26: add local DuckDB database inspection and read-only
Query through the current generic plugin path. [ADR-0210](decisions/0210-add-local-readonly-duckdb-plugin.md)
owns this scope. This ledger separates planned work, implemented behavior and
verified native behavior. No DuckDB application dependency, declaration or
capability exists at P0.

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
path cannot be passed to DuckDB. The candidate reader copies a finite file
from that descriptor into the existing Worker-private scratch directory, then
opens only that private snapshot with DuckDB read-only settings. It grants no
Worker access to the original parent directory or adjacent files.

Copying the main file alone is insufficient: DuckDB read-only Open can replay
WAL, and a committed change may live only there. The candidate therefore needs
an engine-compatible shared source lock and Host-owned, no-follow negative
observations of every version-specific WAL/recovery sibling. Lock semantics,
descriptor ownership, sidecar races, inode replacement and failure cleanup
must be proved on macOS before application adoption. Checking the scratch
directory for WAL says nothing about the original database. A user assertion
that the database is closed does not replace those checks.

P1 decides whether that protocol can prove a clean single-file snapshot. P2
implements the proven protocol with a separate source-authority decision if
it changes the existing private source contract. If it cannot be made correct,
record the failed candidate and evaluate a descriptor-backed filesystem; do
not bypass confinement or silently ignore WAL. The current single-file source
contract remains unchanged until its successor is implemented and verified.

Snapshot admission must freeze file-size, aggregate scratch bytes, concurrent
snapshots, copy chunk, catalog count/bytes, identifier/type depth and operation
deadline limits before allocation or copying. P1 records concrete values and
their exact-boundary tests; P2 publishes the admitted policy. Source identity
checks surround copying and every later live read/Query; replacement and
in-place mutation follow the existing Revision rules. Snapshot/engine owners
must drain before deleting scratch and returning capacity on failed Open,
cancellation, Session release, Worker loss and normal Quit. Host ownership must
also reclaim the private snapshot directory after a crashed/reaped Worker;
Worker destructors alone cannot cover SIGKILL.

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
before P5 exposes rows. All overlapping native buffers, copied Arrow arrays,
queued batches and aliases require explicit accounting and stated limitations.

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
| P2 | Proven local snapshot acquisition and dependency adoption | Source/authority and pin decisions; no-follow/lock/race/limit/error/cleanup tests; generated private wire if needed; affected native regression | In progress through P2a; source/snapshot and dependency adoption remain later slices |
| P2a | Connection-bound Submit-owned descriptors, early refusal guards and Host-owned Worker scratch | Ownership/error/channel/drop/poison/reap tests, strict checks and paired native regression | Complete; integrated 30-selection matrix and scoped native Query/Quit pass; [#748](https://github.com/prisena/prisena/pull/748) ready to merge |
| P2b | Declarative standalone OFD lease/negative-sibling admission and bounded snapshot owner | Exact source-policy decision; no-follow, lock, witness, quota/copy/error/cleanup tests and native source acquisition | Implemented candidate in a separate worktree; generic wiring and affected checks pass; rebase, review and native integration pending |
| P2c | Exact published native reader dependency and application selection | Dependency decision, unchanged engine cohort, locked application/feature/artifact and native compatibility gates | Planned; no application DuckDB dependency yet |
| P3 | Neutral bounded database catalog Query bindings | Rust-owned wire/generated changes, actual registered-table evidence and frontend completion; schema/name/collision/empty-catalog tests; old plugin regression and native Query smoke | Planned, depends on P1; may proceed alongside P2 |
| P4 | DuckDB leaf and metadata-only generic plugin | Declaration/registration/selection/conformance; bounded catalog/Document and malformed-file tests; native Open and table navigation | Planned, depends on P2 |
| P5 | Selected-table Preview and guarded multi-table Query | Exact values/types, projection, JOIN, NULL/empty/zero-column, huge cell, LIMIT/early-drop, interrupt/drain/source-change tests; bounded frame and owner/account cleanup; native Preview/Query | Planned, depends on P3/P4 |
| P6 | Complete development acceptance and reconciled docs | Full automated matrix, confined Worker and paired native workflows; three themes/minimum window; real Browser Mock recordings, Run retention and FD/scratch/normal-Quit cleanup | Planned, depends on P5 |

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

## P2 preparation from the excluded source review

The candidate uses Host-acquired whole-file OFD read leases, whose ownership
survives `SCM_RIGHTS` and unrelated closes. Original POSIX process locks do not
provide that ownership. A lease must remain with the selected descriptor until
the Session and in-flight readers retire. The source policy is declarative and
neutral: the Host must not special-case a DuckDB format name or accept suffixes
from a WebView request. Exact bounded suffix observations and frozen witnesses
belong to the validated native Open declaration and private source contract.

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
This establishes the candidate lifetime seam; it adds no application OFD lease.

P2a also implements Host-owned private scratch through process reap, with
descriptor-relative no-follow identity checks before removal. Unit tests cover
normal exit, SIGKILL, startup/creation failures, replaced or moved roots and
cleanup bounds. Actual paired native startup, source delivery and cleanup are
recorded below, including the failed original Quit and its verified repair.
Host-crash orphan recovery remains unimplemented.
The excluded OS probe's real writer-conflict results remain separate from
application source-policy adoption in P2b.

## Execution evidence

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
- P1 is published as draft [#745](https://github.com/prisena/prisena/pull/745),
  implementation `874eb7f1`, stacked on P0 #739. The later publication-link
  update changes documentation only; it does not create new native evidence.
  Both PRs remain unmerged, and the goal continues with P2 source delivery.
- P2 is split into reviewable P2a lifecycle, P2b source/snapshot policy and P2c
  dependency slices. [Proposed ADR-0216](decisions/0216-own-prepared-descriptors-and-worker-scratch.md)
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
