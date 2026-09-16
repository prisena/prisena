# ADR-0051: Freeze format-native structure arenas behind a capture runtime

> [!WARNING]
> **Core ownership and publication partially superseded by
> [ADR-0141](0141-own-inspection-sessions-in-format-workers.md).**
> The Worker owns Session identity, arena, capture and local publication; the
> host keeps scoped handles and bounded presentation state. Core-hosted
> staging, resource-audit/admission and commit clauses below are historical.
> Immutable format-native structure, Revision witnesses and zero-source-I/O
> projections remain required. The selected native lifecycle seam implements
> the new ownership; production format adapters remain pending.

- **Status:** Core ownership/publication partially superseded by ADR-0141 on
  2026-09-15. Accepted baseline; the immutable structure/projection, provider inventory,
  native monotonic live-read state, Open Attempt, and publication core is
  implemented in the working tree on 2026-08-14, with automated
  Rust/Tauri/frontend/build/format/Clippy gates passing. Named public staged
  format types, consuming live-read lease and typed frontend-delta transport,
  format-loop runtime checkpoints, bounded parallel child capture, the full
  representation-vector acceptance matrix, and native WKWebView acceptance
  remain pending.
- **Implementation follow-up:** The bounded local Parquet control interface and
  focused core composition below were implemented on 2026-09-06. This records
  implementation without adding a new automated or native acceptance claim.
- **Amends:** ADR-0025's large-value projection, ADR-0026's internal native
  Interface, and ADR-0039's frontend-independent crate split
- **Implements:** ADR-0050's staged capture, final validation, atomic Session
  publication, and post-publication structure independence
- **Constrained by:** ADR-0052's versioned default budget, joint resource
  limits, deterministic diagnostics, and process admission
- **Preserves:** the Session-level format seam, format-native evidence,
  Paimon-to-Parquet reuse for Parquet-backed data files, existing typed
  structure commands, bounded WebView transfer, and the documented path-based
  TOCTOU limitation

## Implemented boundary on 2026-08-14

The current code realizes the product-critical boundary of this decision:
Parquet and Paimon retain complete admitted native structure arenas; structure
projection has no source capability; one Parquet Open uses one opened file
object and descriptor clones; Paimon retains the exact Snapshot/Schema graph,
active identities, provider-readable path witnesses, complete native entry
values, and unique active Parquet children; confirmed drift is latched in
native live state; and core publishes the Session and Retained Account only
after one Open Attempt wins the cancellation/publication claim.

The maintained frontend now polls the existing coalesced Open Attempt command
at a fixed 250 ms interval, rejects stale request identities before and after
each asynchronous boundary, and exposes accepted cancellation without a
WebView dialog. Presentation shows only exact native phases and counters; it
derives no completion percentage or ETA and keeps an already-open Editor Tab
mounted beneath a compact status row. Signed native WKWebView acceptance of
that interaction remains a separate gate.

Several Interface-shape and throughput parts below remain the accepted target,
not claims about the current Rust spelling. Core currently owns transaction-
local candidates rather than exported `Staged*` types. Preview, Page Detail,
separate-target Open, and Query use complete-operation pre/post validation but
return the existing command error contract rather than a consuming lease plus
`LiveReadAvailabilityDelta`; the frontend therefore does not yet render a
persisted stale-availability badge. Format capture is bounded and deterministic
but Paimon child capture remains sequential, and cancellation checkpoints sit
around dependency calls rather than inside every format loop. Retained-byte
audits are deterministic policy accounting, not yet the full fixed-layout
arena-vector acceptance matrix specified below.

## Implementation follow-up on 2026-09-06

The local standalone Parquet Open now composes the existing lifecycle through
[`parquet_open.rs`](../../crates/prisena-core/src/parquet_open.rs).
The leaf owns the narrow `ParquetCaptureControl` interface, and core adapts its
`CaptureRuntime` to liveness checks, bounded-unit progress and metadata-read
admission. Parquet still has no dependency on core or the capture crate.
Compatibility entry points retain
their standalone format policy; this note does not claim that every table-child
or remote capture uses the new local adapter.

[`capture.rs`](../../crates/prisena-parquet/src/capture.rs) keeps one shared
read ledger across descriptor clones. Every nonempty `CaptureFile::read`,
including reads performed by the dependency's Footer and Offset Index
decoders, checks cancellation/deadline through admission and reserves the
requested byte allowance before the actual read. Its completion returns the
unused part of a short or failed read, including when cancellation was accepted
during that read. The settled counter
and the subject's separate observation therefore count delivered bytes; pending
reads temporarily occupy their requested allowance. The local Row Group,
Column Chunk and physical Page loops use cheap `check_live` calls between
bounded units, and required records pass a running retained-byte lower bound
before insertion. Final representation accounting streams serialization into a
counting sink instead of allocating a second serialized copy of the complete arena.

The second 2026-09-06 iteration separates hot-loop liveness checks from progress
publication. `CaptureRuntime::check_live` does not update the progress snapshot
or take the accounting lock on its successful path. Progress checkpoints count
completed Row Group capture units; another required capture pass adds its units
to the same attempt rather than resetting completed work. Canceled capture
drains resource guards and returns their occupancy to zero while retaining the
work already completed and bytes already delivered. Those work counters are
not live resource permits or a percentage-complete estimate.

The [hot-path measurement record](../research/parquet-open-hot-path-measurement.md)
keeps the initial dev-profile baseline separate from any later result. Measuring
two Open paths in the same run does not isolate the cost of an individual hook.

The third iteration introduces `LocalParquetOpenAttempt` as the private proof
that standalone local capture has its frozen process headroom, while all format
builders share the early Session-count check. This is a concrete core lifecycle
type, not the complete staged/retained format interface specified below.

The local Page-header reader uses a 64-byte stack prefix chained to the
remaining bounded source under one Thrift decoder. Long or short-prefix reads
continue at the current position; there is no failed-prefix decode followed by
seeking back and reparsing from the source. The structural scanner supplies its
validated Column Chunk end, and Page Detail supplies the exact retained header
end. The parser's consumed length remains distinct from all bytes delivered by
read-ahead. Both prefix and continuation retry `Interrupted` reads without
resetting decoder state; only delivered bytes enter their counts. Remote
Page-header readers retain their separate existing strategy.

Query orchestration also has focused private modules:
[`query_run.rs`](../../crates/prisena-core/src/query_run.rs) owns the shared Run
lifecycle and read-only SQL policy, while
[`query_run/parquet.rs`](../../crates/prisena-core/src/query_run/parquet.rs)
prepares the Parquet source, executes through `prisena-query`, and consumes the
prepared binding in final source validation before returning evidence. The
remaining format branches were relocated to
[`other_targets.rs`](../../crates/prisena-core/src/query_run/other_targets.rs),
not redesigned into a universal format interface.

The accepted staged/retained subject split remains incomplete: `ParquetSubject`
still carries its retained structure together with path/witness/live state.
The prepared Query binding does not make local Live Reads descriptor-bound;
they retain pre/post path-stamp validation. Checkpoints cannot interrupt an
already executing system or dependency call. The running retention bound is
not an allocator or RSS ceiling, and final serialized representation accounting
is not the full fixed-layout resource-vector audit. The remaining staged types,
typed Live Read delta, broader format-loop/parallelism matrix, and native
acceptance gates above remain pending.

## Context

ADR-0050 requires a successful Open to publish one complete Open-time
Structure Snapshot after final Revision Witness validation. The pre-decision
native Interface could not implement that contract cleanly. `ParquetSubject` combined a
retained footer with a live path, structure projection calls
`ensure_unchanged`, and physical Page inventory is rescanned from the source.
`PaimonSession` retains a validated walk but resolves nested Parquet structure
through a one-file lazy cache and checks Snapshot existence even for retained
Manifest projection.

Three alternative Interface shapes were compared. A minimal
`capture/project(enum)` pair minimized method count but moved route complexity
into growing request/result enums and made staged publication and Live Source
Read discipline harder to express. A fully extensible capture framework gave
excellent accounting and scheduling locality but exposed more scope and
resource machinery than current callers need. A caller-first staged Interface
made ordinary structure commands difficult to misuse but would have placed
mutable capture control inside the otherwise pure `prisena-model` Module.

The selected design combines a deliberately small capture-lifecycle Module
with caller-first, format-native staged and retained Interfaces. It converts
decoded structure into Prisena-owned immutable representations rather than
making third-party decoder objects the long-lived Session Interface.

## Decision

### Add one shared capture-lifecycle Module

Add `prisena-capture` as a frontend-independent workspace Module. It owns only
the lifecycle mechanics genuinely shared by the two format implementations:

- Revision Witness acquisition and comparison for local subjects;
- one per-Open cancellation state and one coalesced progress snapshot;
- one bounded task and open-subject scheduler;
- checked resource reservation, rollback, high-water observation, and sealing;
- worker draining; and
- typed capture abort and admission failures.

Its public Interface stays close to five operations:

```rust
impl CaptureRuntime {
    fn checkpoint(&self, progress: CaptureProgress)
        -> Result<(), CaptureAbort>;

    async fn run_blocking<T>(&self, work: impl CaptureWork<T>)
        -> Result<T, CaptureFailure>;

    fn reserve(&self, delta: ResourceVector)
        -> Result<RetentionReservation, CaptureFailure>;

    async fn seal(self, audited: ResourceVector)
        -> Result<RetainedAccount, CaptureFailure>;

    async fn cancel_and_drain(self) -> CaptureReport;
}
```

The sketch fixes responsibility, not exact Rust spelling. The implementation
may use narrower helpers, but it must not grow format dispatch, structure-node
semantics, Session lookup, registry insertion, source authorization, or shell
presentation.

`prisena-model` remains limited to shared data values and pure helpers. It may
name pure terminal dispositions and shell-facing values, but it owns no mutable
capture controller, scheduler, filesystem operation, or Session state.

The dependency direction becomes:

```text
prisena-model
      ^
prisena-capture
      ^              ^
prisena-parquet <- prisena-paimon
       ^               ^
       +----- prisena-core ----> prisena-query
                    ^
               src-tauri
```

`prisena-paimon` continues to reuse `prisena-parquet` only because a
Parquet-backed Paimon child is physically Parquet. No format trait, runtime
format registry, universal structure-node Interface, or public filesystem
port is introduced. Local files remain a local-substitutable dependency tested
with disposable fixtures.

### Use staged and retained format Interfaces

Each format Module owns one staged candidate and one retained target. The
staged type cannot enter the Session registry. The retained type cannot be
constructed without consuming a staged candidate through final validation.

The Parquet Interface has this responsibility shape:

```rust
async fn stage_parquet_open(
    request: ParquetOpenRequest,
    capture: &CaptureRuntime,
) -> Result<StagedParquetOpen, ParquetOpenFailure>;

impl StagedParquetOpen {
    async fn final_validate(
        self,
        capture: &CaptureRuntime,
    ) -> Result<RetainedParquetTarget, ParquetOpenFailure>;
}

impl RetainedParquetStructure {
    fn row_groups_page(&self, offset: usize, limit: usize)
        -> Result<RowGroupPage, ProjectionError>;
    fn column_chunks_page(&self, row_group: usize, offset: usize, limit: usize)
        -> Result<ColumnChunkPage, ProjectionError>;
    fn pages_page(
        &self,
        row_group: usize,
        column: usize,
        offset: usize,
        limit: usize,
    ) -> Result<ParquetPagePage, ProjectionError>;
}
```

The Paimon Interface follows the same lifecycle while retaining its native
graph and operations:

```rust
async fn stage_paimon_open(
    request: PaimonOpenRequest,
    capture: &CaptureRuntime,
) -> Result<StagedPaimonOpen, PaimonOpenFailure>;

impl StagedPaimonOpen {
    async fn final_validate(
        self,
        capture: &CaptureRuntime,
    ) -> Result<RetainedPaimonTarget, PaimonOpenFailure>;
}

impl RetainedPaimonTarget {
    fn manifests_page(&self, offset: usize, limit: usize)
        -> PaimonManifestPage;
    fn manifest_entries_page(
        &self,
        manifest: &ManifestOccurrenceReference,
        offset: usize,
        limit: usize,
    ) -> Result<PaimonManifestEntryPage, ProjectionError>;
    fn retained_parquet(
        &self,
        file: &FileReference,
    ) -> Result<ParquetStructureOutcome<'_>, ProjectionError>;
}
```

Method names remain format-native. `prisena-core` keeps an explicit
`InspectionSession::{Parquet, Paimon}` union and performs small typed dispatch;
it does not call a generic projection enum or downcast a universal result.
Shell-facing evidence types remain owned by their format Module and are
selectively re-exported by `prisena-core`.

### Freeze Prisena-owned immutable structure arenas

Final validation converts staged decoder output into compact, immutable,
Prisena-owned arenas. A retained Parquet arena contains complete Schema, Row
Group, Column Chunk, optional Offset Index disposition, and one terminal Page
collection outcome for every inline Column Chunk. It does not retain a
`PathBuf`, open `File`, mutable live-read state, or third-party
`ParquetMetaData` as the structure projection Interface. Display provenance is
retained as immutable evidence values.

A retained Paimon arena contains the selected Snapshot and exact Schema typed
evidence, their complete raw JSON bytes, every manifest-list occurrence, each
unique Paimon Manifest Artifact, every Paimon Manifest Entry Occurrence, every
complete Paimon Data File Identity, active-set resolution, provider-readable
path inventory, opaque references, and every unique active Parquet child's
terminal structure outcome.

Dense ordinals use boxed slices and offset indexes; graph relationships use
typed arena indexes. Repeated strings and large immutable binary values use a
single owner with `Arc<str>` or `Arc<[u8]>` only where sharing is real. A
structure projection receives no live source capability and performs
`O(returned_limit)` work, or `O(log n + returned_limit)` for a sorted lookup,
with zero filesystem calls. Native pages stay capped at 500 items and current
frontend requests stay at 100.

The pinned Paimon `Table`, canonical source paths, Revision Witnesses used by
future source reads, and monotonic Live Read Availability belong to separate
live state beside the immutable arena. They are not reachable from structure
projection methods.

### Normalize identity and deduplicate only within one Session

The retained Paimon graph separates three identities:

```text
Manifest Occurrence Reference -> one manifest-list occurrence
                              -> one shared Manifest Artifact ID

Manifest Entry Occurrence -> one interned Paimon Data File Identity ID

File Reference -> one unique active Paimon Data File Identity
               -> one terminal Parquet child outcome
```

Repeated manifest-list occurrences preserve separate role and provenance while
sharing one decoded Paimon Manifest Artifact. Every Manifest Entry Occurrence
remains independently addressable evidence. Full Paimon Data File Identity,
including large embedded-index and statistics values, is interned once. Every
active ADD occurrence for that identity shares one File Reference and at most
one heavy Parquet child arena.

An active child whose supported Parquet capture is terminal `unavailable`
retains its File Reference. DELETE, inactive, rejected, conflicting, and
deliberately non-drillable occurrences receive none. Two identities are never
merged merely because they resolve to the same path; contradictory claims are
`conflict`.

Manifest Occurrence Reference, File Reference, and Retained Value Reference
are distinct, unforgeable internal newtypes and distinct serialized namespaces.
Each is opaque, process-local, Session- and Revision-scoped. No resolver accepts
another reference kind, a path, or a caller-derived ordinal in its place.

Deduplication stops at the Inspection Session. Separate Sessions, including a
Paimon child opened as an independent Parquet Target, own and account for
independent snapshots even when their current paths or bytes happen to match.
There is no process-wide evidence cache, eviction, refill, or cross-Revision
lifetime.

### Keep complete native values behind bounded projections

Complete native retention does not authorize an unbounded WebView transfer.
Snapshot and Schema JSON, partition rows, key/statistics values, embedded
indexes, and other large `DataFileMeta` fields remain complete in the Paimon
arena. Their ordinary DTO carries a bounded preview, complete byte length,
explicit truncation state, and a Retained Value Reference.

`get_paimon_retained_value` accepts only Session ID, Retained Value Reference,
retained-buffer byte offset, and bounded limit. It returns a base64 byte window,
the value kind, offset, effective limit, and total bytes. The offset addresses
an already retained buffer, never a source-file location. This operation
performs zero source I/O and is a Paimon-specific evidence projection, not a
universal structure-node command.

Silently truncating raw JSON or complete `DataFileMeta` evidence is forbidden.
No File Reference or source path can be exchanged for a Retained Value
Reference.

### Make terminal outcomes and errors disjoint

The pure domain vocabulary may share terminal disposition names, but each
format exposes only the variants legal for that subject. The Interface has
three non-overlapping failure layers:

- `OpenFailure` means no Inspection Session was published;
- retained Structure Availability is evidence inside a successful Open-time
  Structure Snapshot; and
- `LiveReadError` belongs to one new Live Source Read and cannot change retained
  Structure Availability.

`ProjectionError` means only an invalid retained address or a retained terminal
outcome. It has no stat, open, read, Snapshot-existence, or source-drift variant.

Row Group, Column Chunk, and Page responses become format-specific tagged
unions. The `available` variant preserves the existing offset, limit, total,
items, warnings, and ordinal fields while adding `status`. A legal terminal
variant carries the retained subject identity and stable code/reason; it never
uses an empty `items` collection to imply unavailability. Invalid references or
ordinals remain errors rather than invented availability.

### Put Live Source Reads behind complete operations or consuming leases

Immutable structure and mutable Live Read Availability are separate owned
states. Parquet Preview and Page Detail methods own their complete
pre-read/read/post-read validation. Their result is returned only after the
post-read Revision Witness check succeeds.

Query and opening a Paimon child as an independent Target cross Module seams,
so they use consuming leases or candidates. A provisional value cannot become
a Run, Latest successful Run, Preview, Page Detail, Stored payload, or new
Session until `commit` performs post-validation and returns it. Dropping a lease
does not commit evidence.

A Paimon child operation validates both the bound Snapshot root and the child's
witness. Confirmed child drift latches that File Reference and whole-table SQL
unavailable while leaving unchanged peer File References eligible. Snapshot
expiration latches all Paimon Live Source Reads. A transient operation failure
without proved drift does not latch availability.

Confirmed drift returns a typed `LiveReadAvailabilityDelta` naming every
affected Session, File Reference, and/or table Query scope. The frontend reducer
applies the monotonic delta. Previously committed Preview, Page Detail, Stored
payload, and Run evidence remains revision-scoped evidence and may be presented
as stale; structure commands neither produce nor refresh this state.

### Account the representation that is actually retained

`prisena-capture` maintains a checked resource vector. Format Modules define
compile-time, namespaced axes with declared units; shell input cannot invent an
axis. The required axes include:

- representation-accounted retained bytes;
- staging high-water reservation and observed source bytes;
- witnessed subjects and provider-readable paths;
- Schema fields, Row Groups, Column Chunks, physical Pages, Offset Index bytes;
- Manifest List occurrences, Paimon Manifest Artifacts, Manifest Entry
  Occurrences, Data File Identities, active files, File References, and retained
  value bytes; and
- peak blocking tasks, peak open subjects, and opaque pinned-query handles.

Representation-accounted bytes mean fixed record layouts plus boxed-slice,
string, and binary payload lengths, with one charge at the unique arena owner.
They do not claim allocator headers, fragmentation, RSS, operating-system cache,
or unknown third-party transient heap. Opaque dependency state remains a
separate count or conservative reservation rather than a fabricated byte
measurement.

Capture reserves before retaining, rolls reservations back when a branch or
whole candidate is discarded, and uses checked arithmetic. `seal` independently
recomputes the final frozen arenas and rejects any mismatch. A published Session
owns one `RetainedAccount` until final close. Closing the Session removes its
account at the same registry accounting seam; File and Run Tabs do not add
charges.

ADR-0052 chooses every numeric default, joint constraint, time limit,
parallelism value, process allowance, Session count, overflow precedence, and
diagnostic. This ADR fixes the resource dimensions and accounting semantics;
ADR-0052 supplies their versioned policy and requires the final representation
to be remeasured before implementation acceptance.

### Bound parallelism once per Open Attempt

One Open Attempt owns one shared semaphore for actual blocking read tasks and
one independent open-subject ceiling. Snapshot selection, exact Schema binding,
Manifest graph capture, containment, and active-set resolution establish a
deterministic graph first. Paimon then captures unique active Parquet children
with bounded parallelism; each child scans its own Column Chunks sequentially so
parallelism does not multiply. A standalone Parquet capture may scan independent
Column Chunks in bounded parallel. Final validation follows stable subject order.

Task completion order cannot change arena IDs, opaque references, Structure
Availability, warnings, or projection order. Capture loops checkpoint
cancellation at bounded intervals. Once cancellation wins, no new task is
scheduled; the attempt remains `canceling` and holds the foreground Open gate
until every worker and file subject drains.

Progress is one constant-size, replaceable snapshot rather than an event log.
Its phases are:

```text
bindingRevision
capturingMetadata
capturingChildren
finalValidation
admission
publishing
canceling
```

It carries completed and discovered resource counters, an optional known total,
current retained reservation, in-flight task count, and open-subject count. A
phase with no known total is indeterminate; the shell must not fabricate a
percentage. Progress exposes no source paths or per-file log history.

### Keep publication and Open-attempt transport in the core

`prisena-core` owns the one non-queued foreground Open gate, `OpenAttempt`,
explicit staged Session union, process allowance, registry, and Session
Publication Point. Only one private operation may publish:

```rust
impl Workbench {
    async fn publish_open(
        &self,
        attempt: OpenAttempt,
        staged: StagedSessionOpen,
    ) -> Result<FileOverview, OpenFailure>;
}
```

It performs, in order:

1. format-specific final validation;
2. capture-worker drain;
3. independent resource audit and `RetainedAccount` seal;
4. process admission under the registry accounting lock;
5. one atomic cancellation/publication claim; and
6. one registry insertion containing the retained target, live state, opaque
   references, and RetainedAccount.

No format Module, shell Adapter, structure command, or partially completed
worker can insert a Session. Failure or cancellation drops the entire candidate
and leaves existing Sessions unchanged. A second Open Attempt returns busy
immediately and is never queued.

The frontend Adapter supplies a correlation-only `openRequestId` to the existing
picker, Explorer activation, Open Latest Revision, and child-as-target commands.
It grants no path or reference authority. Core maps only the current request to
its internal opaque attempt. Existing Open commands still await and return their
terminal result; two additional commands may act concurrently:

- `get_open_attempt(openRequestId)` returns the coalesced progress state; and
- `cancel_open_attempt(openRequestId)` requests cancellation and reports whether
  the current attempt accepted it.

The main Open command finishes as canceled only after drain. Native picker
dismissal remains a canceled selection rather than a failed capture.

### Cut the shell Interface over once

The maintained Tauri Adapter keeps existing structure command names and
addressing parameters. Open commands add `openRequestId`; available structure
pages add `status`; Live Source Reads return typed completion/failure evidence;
Paimon DTOs add bounded previews, full lengths, truncation state, and Retained
Value References. Add exactly three bounded commands for this design:

- `get_open_attempt`;
- `cancel_open_attempt`; and
- `get_paimon_retained_value`.

`src/api.ts` continues to accept native payloads as `unknown` and normalizes the
new tagged values. The browser mock, Tauri serialization tests, and frontend
reducers change in the same cut. There is no long-lived v1/v2 native command
family: this prototype has one maintained shell, so a pass-through compatibility
Adapter would add surface without leverage.

## Migration

Implementation replaces the shallow/lazy paths rather than layering a second
cache beside them:

1. add `prisena-capture`, resource values, and staged/retained types;
2. freeze complete standalone Parquet arenas and route structure projection to
   them;
3. move Parquet Preview, Page Detail, and Query source access behind Live Source
   Read state and leases;
4. rebuild Paimon opening around exact Snapshot/Schema selection, the normalized
   Manifest/identity graph, and unique active child capture;
5. connect core OpenAttempt, RetainedAccount, final validation, admission, and
   atomic publication;
6. cut over Tauri/API progress, cancellation, tagged pages, Live Read deltas,
   and Retained Value windows; and
7. delete structure-path `ensure_unchanged`, structure-path
   `ensure_snapshot_present`, the one-slot nested `parquet_cache`, lazy Page
   inventory scans, silent large-value truncation, and prefix Session behavior.

Tests that assert source mutation hides retained Row Groups or Manifests are
replaced, not preserved as a second semantic mode.

## Interface acceptance

Tests exercise the same external Module Interfaces as production callers.
Private `cfg(test)` checkpoints and file-observation hooks may deterministically
pause capture or count operations, but no test-only filesystem port enters a
public Interface. Required acceptance includes:

- capture a standalone file, delete or replace its source, and prove Overview,
  Schema, Row Group, Column Chunk, and Page projection is unchanged with zero
  source observation;
- expire a Paimon Snapshot and remove or mutate Manifest/data children after
  Open, then prove all retained Snapshot, Schema, Manifest, Entry, and available
  child structure still projects identically;
- prove repeated Manifest occurrences share one artifact charge and repeated
  active occurrences share one identity, File Reference, and child arena while
  keeping occurrence provenance distinct;
- independently recompute fixed-fixture resource vectors and match sealed
  accounts with no duplicate shared-payload charge;
- prove the semaphore and open-subject ceilings, deterministic retained order,
  cancellation drain, and publication/cancellation winner;
- prove every legal terminal Structure Availability outcome and that projection
  has no source-access failure variant;
- prove a post-read drift discards provisional Preview, Page Detail, stored
  sample, Query, or separate Target evidence and produces the exact monotonic
  LiveReadAvailabilityDelta;
- prove a transient Live Source Read failure does not latch availability;
- prove invalid reference namespaces cannot cross-resolve; and
- lock available and terminal Rust DTO, Tauri JSON, browser-mock, and
  `src/api.ts` normalization fixtures together.

The implementation gate also includes workspace formatting, all-target Clippy
with warnings denied, locked Rust workspace tests, frontend tests, production
build, and the repository's required Browser Mock and later native WKWebView
acceptance. Browser evidence does not replace the outstanding macOS native
acceptance.

## Consequences

The format Modules become deeper: coherent capture, immutable normalization,
terminal classification, deduplication, and Live Source Read validation sit
behind small, typed Interfaces. `prisena-core` gains locality for Open lifetime,
admission, and publication without learning Parquet Page or Paimon Manifest
semantics. Structure paging becomes mechanically independent of later source
availability rather than relying on callers to omit a check.

The costs are a new workspace crate, one open-time normalization pass, more
owned evidence types, typed lifecycle states, and mandatory conservative
admission. Retaining a complete snapshot without eviction, refill, or spill can
reject large targets; ADR-0052 selects a versioned default envelope and requires
the measured final representation to fit it.

The guarantee remains observational. Immutable arenas prevent post-publication
source rereads from changing retained structure, but they do not turn path-based
capture into a byte snapshot, content identity, writer lock, or race-free
descriptor-relative traversal. ADR-0050's same-witness replacement and
change-and-restore limitations remain visible.

## Alternatives considered

### One `capture/project(enum)` pair per format

Rejected as the primary Interface. It minimizes method count but makes every new
route widen dispatch enums and requires callers to match result variants they
already know statically. It provides less leverage than named format-native
projection methods and obscures the Live Source Read split.

### Put mutable capture control in `prisena-model`

Rejected because it would turn the shared pure-value Module into a scheduler and
lifecycle owner. The capture logic is substantial enough to pass the deletion
test as its own Module.

### Keep third-party metadata objects as the retained structure Interface

Rejected because their deep allocation cost is difficult to account, their
shape couples evidence to dependency upgrades, and they do not encode complete
terminal Page collections or Paimon identity sharing. They may exist during
decode or in separate query/live state, but they are not the immutable structure
Interface.

### Deduplicate across Sessions

Rejected because it introduces a process-wide cache, cross-Revision ownership,
close-time coordination, and eventual eviction policy. Equal paths or bytes do
not change the rule that Sessions are independent revision bindings.

### Publish progress as an event history

Rejected because per-subject events are unbounded, leak source details, and add
chronology the product does not need. One coalesced current state is sufficient
for progress and cancellation.

### Keep versioned native command families

Rejected because only one shell is maintained. Updating the typed Adapter and
its fixtures in one cut preserves a smaller Interface than permanent
pass-through compatibility commands.
