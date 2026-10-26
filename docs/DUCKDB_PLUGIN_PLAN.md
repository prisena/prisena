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
authorizes commits, pushes and PR creation; it does not request merging. Do not
merge or rewrite another task's branches. A source-only experiment does not
qualify an application feature or a native path.

| Stage | Deliverable | Completion gate | State |
| --- | --- | --- | --- |
| P0 | Scope ADR, this plan, cited research and current-document links | Fact/link/diff checks and independent scope review | Draft [#739](https://github.com/prisena/prisena/pull/739); complete for review |
| P1 | Excluded exact-version source/locking/reader probe | Locked tests and warnings-denied Clippy; real clean/WAL/locked/corrupt fixtures; exact Arrow handoff, cancellation/drain and cleanup; no app dependency | Draft [#745](https://github.com/prisena/prisena/pull/745); 11 Rust / 15 OS tests and strict Clippy pass |
| P2 | Proven local snapshot acquisition and dependency adoption | Source/authority and pin decisions; no-follow/lock/race/limit/error/cleanup tests; generated private wire if needed; affected native regression | Planned, depends on P1 |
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

The current prepare path sends the source descriptor before all submission
checks, and the Worker can retain rejected/unclaimed rights until later inbox
eviction. That is insufficient for database-lock lifetime. P2 must retain the
descriptor in a prepared local owner, deliver it only at Submit, and create an
early Worker claim guard that drops on every admission refusal. Ambiguous
send/Submit failure needs confirmed discard or epoch failure and actual reap.
Terminal Job records must not prolong a released Session's lock. The exact
successful/failed/rejected/duplicate/unsubmitted lifecycle needs unit and real
writer-conflict tests before source adoption.

Private scratch needs Host cleanup ownership through process reap, with
descriptor-relative no-follow identity checks before removal. Worker Drop is
insufficient after SIGKILL. Host-crash orphan recovery is a separate lifecycle
case and must be explicitly implemented or left unaccepted. These are planned
P2 changes; the excluded OS probe does not modify these application behaviors.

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
