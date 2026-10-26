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
| P0 | Scope ADR, this plan, cited research and current-document links | Fact/link/diff checks and independent scope review | In progress |
| P1 | Excluded exact-version source/locking/reader probe | Locked tests and warnings-denied Clippy; real clean/WAL/locked/corrupt fixtures; exact Arrow handoff, cancellation/drain and cleanup; no app dependency | Planned |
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

## Execution evidence

- 2026-10-26: P0 starts from clean remote `main` at `21ed0d918a7777f78e4bc76eec1809847a4bef29`
  in the isolated `duckdb-readonly` managed worktree. GitHub API confirms that
  main SHA. The original checkout is the unrelated open #738 branch and is
  preserved. Free disk was about 107 GiB; no build caches were removed.
- [Official-source research](research/duckdb-readonly-plugin-research-20261026.md)
  records candidate versions, C/Arrow choices and WAL/source constraints. These
  are research findings, not executed compatibility or native acceptance.
