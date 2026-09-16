# ADR-0050: Publish structure snapshots at one validated boundary

> [!WARNING]
> **Publication ownership partially superseded by
> [ADR-0141](0141-own-inspection-sessions-in-format-workers.md).**
> Complete capture and final Revision/closure validation now precede a
> Worker-local Session Publication Point; host Tab attachment is separate.
> The core registry/admission owner below is historical. The replacement is
> implemented in the selected native lifecycle seam; production format
> adapters remain pending. Completeness and zero-I/O structure remain.

- **Status:** Publication ownership partially superseded by ADR-0141 on
  2026-09-15. Accepted baseline; the structural snapshot, provider-witness,
  native live-read latch, and atomic-publication slice is implemented in the
  working tree on 2026-08-14. Automated Rust/Tauri/frontend/build/format/Clippy
  gates pass. Deterministic mid-capture race hooks, loop-level cooperative
  cancellation coverage, frontend stale-availability presentation, and native
  WKWebView source-mutation/Open-lifecycle acceptance remain pending.
- **Amends:** ADR-0010's later-source-check wording, ADR-0015's lazy physical
  Page inventory, ADR-0023's open-time walk validation, ADR-0024's retained
  Paimon evidence lifecycle, and ADR-0028's opening order, partial-walk, and
  expiration behaviour
- **Preserves:** Revision-bound Inspection Sessions, Open Latest Revision as a
  new Session, Paimon open-time containment, bounded WebView projection,
  structure inspection separate from Query, and the documented path-based
  TOCTOU limitation
- **Implemented through:** ADR-0051's immutable structure arenas, shared
  capture runtime, and complete-operation pre/post Live Source Read validation;
  ADR-0052's versioned budget policy, Retained Account, and process admission

## Context

Before this decision, an opened file had two different metadata lifecycles. A standalone
Parquet Session retains its footer, but Row Group and Column Chunk projection
still re-stats the source and physical Page inventory reopens and scans the file
on every request. Loading retained Offset Index contents also reopens the path.
If a writer replaces the path between those reads, the Session can combine a
stamp or footer observation from one source state with metadata from another;
after a later mutation, already retained Row Groups disappear from navigation
because projection is blocked by a source check.

Paimon has the same problem over a larger closure. The current opening order
reads the latest Schema before selecting the latest Snapshot, so a concurrent
schema evolution can make Overview evidence name one Schema while the pinned
query Table silently switches to the Snapshot's referenced Schema. Manifest
evidence is retained, but its routes still check that the bound Snapshot file
exists, and nested Parquet structure is loaded lazily into a one-file cache.
The pinned provider itself keeps the Snapshot object but rereads Manifest and
data paths for each Query.

The product needs a successful Open to make every supported structure route
independent of later source reads. It cannot honestly promise a filesystem or
byte snapshot: the prototype follows paths, uses no writer lock or content
digest, and retains the existing descriptor-relative/no-follow release blocker.
The chosen contract is therefore one validated observation published atomically,
not an absolute claim that every concurrent mutation is detectable.

## Decision

### Capture is staged and published once

Every Open builds one complete candidate Open-time Structure Snapshot outside
the Session registry. Each source subject has a **Revision Witness** captured
before and immediately after its read, and every successfully captured subject
is validated again immediately before publication. The internal witness must
distinguish the opened regular-file object where the platform permits it and
include its size and high-resolution modification time; the current path must
also report the matching observation. Public Target Revision labels remain
format-native identities and do not become content digests.

The candidate must also satisfy the complete-closure and admission contracts.
Only then may `prisena-core` cross one **Session Publication Point** and register
the Session, its structure snapshot, and its File References together. There is
no prefix Session and no retry-pending structural subject. A detected source
change does not automatically restart Open or silently select a newer Revision;
the caller may explicitly use Open Latest Revision.

All displayed revision provenance, including modification time, comes from the
retained witness that qualified the capture. It is never reconstructed by a
later path stat.

### Standalone Parquet uses one capture subject

The Parquet module owns one deep capture operation. It opens one primary file
subject after canonical-path and regular-file validation, derives the opening
witness from that subject, and reads the Footer, retained optional Offset Index,
all Row Group and Column Chunk evidence, and every inline Column Chunk's
physical Page inventory through that subject or descriptor clones. The caller
does not assemble the snapshot by repeatedly reopening a path.

The primary subject and current path must match the opening witness after
capture and at final validation. Disappearance, replacement, or witness drift
is a coherence failure: the entire standalone Open is refused and the staged
evidence is discarded. Mutation detection takes precedence over interpreting a
parse error as stable corruption.

When the witness remains stable, the current complete-capture rules apply: an
unreadable Footer, malformed required Page inventory, or external Column Chunk
that this local-file slice cannot capture refuses Open rather than publishing a
prefix. Optional Offset Index evidence may be `notRetained`, and an admission
breach refuses the whole Session. A successful Session later projects
Overview, Schema, Row Groups, Column Chunks, and Pages only from retained native
evidence and performs no source check for structure navigation or paging.

### Paimon selects one Snapshot and its exact Schema

Opening `main` has one selection point. It binds the valid latest Snapshot ID
observed at that point and never restarts merely because a correct concurrent
writer commits a newer Snapshot. A no-Snapshot table likewise binds the
no-Snapshot state and the exact latest Schema observed at selection time; it
opens with Query unavailable. Open Latest Revision is the operation that
selects again.

When a Snapshot exists, opening reads that exact Snapshot artifact first and
then reads `schema/schema-{snapshot.schema_id}`. Typed and raw evidence must
come from the same validated artifact observation. The pinned Table must resolve
the selected Snapshot and its referenced Schema; an ID mismatch or a different
pin result is a coherence failure. Reading `SchemaManager::latest()` first and
using that Schema for Overview is forbidden for a Snapshot-bound Session.

The selected Snapshot, exact Schema, every Manifest List and Manifest Artifact,
and each unique active Parquet child receive immediate pre/post witness checks
and final validation. Every other active path the pinned provider may read,
including ORC/Avro data, extra, deletion-vector, and index files, receives at
least an opening and final query witness even when its internal structure is a
deliberate product cut. Outcomes are layered:

- the selected Snapshot or exact Schema is a Revision root; missing, changed,
  undecodable, internally inconsistent, or differently pinned root evidence
  refuses the entire Open;
- an unstable or undecodable Manifest List or Manifest Artifact is retained as
  terminal `unavailable`, with its decoded descendants and every derived active
  identity, File Reference, or child capture whose proof depends on that
  incomplete branch discarded; whole-table Query is unavailable;
- a unique active Parquet child that is missing, corrupt, or unstable is terminal
  `unavailable`; its partial Footer/Page evidence is discarded, its already
  decided File Reference remains as the address of that outcome, peer structure
  remains available, and whole-table Query is unavailable;
- another provider-readable path that is missing or unstable makes whole-table
  Query unavailable without inventing a drill-in route or changing a deliberate
  `notImplemented` Structure Availability; and
- `rejected`, `inactive`, `conflict`, `notImplemented`, and `notRetained` retain
  the meanings settled by the complete-closure decision.

Final validation applies the same outcome layering. A source that drifts after
its immediate post-check but before publication cannot keep decoded evidence as
`available`. A budget or other failure that prevents a complete admitted
closure refuses publication rather than retaining a prefix.

After publication, Snapshot expiration or any Manifest/data-file disappearance
or mutation never invalidates or hides the retained Paimon structure. Manifest,
entry, Row Group, Column Chunk, and Page routes perform no existence check and
no source refill.

### Live Source Reads validate only what they use

Structure Availability is fixed at Open. **Live Read Availability** begins
eligible only for sources that obtained a witness and is monotonic after a
confirmed drift:

- a standalone Preview, Page Detail (including its Stored payload sample), or
  SQL Run validates the standalone subject before and after the operation;
  confirmed drift makes every new Live Source Read in that Session unavailable;
- a Paimon child Preview, Page Detail (including its Stored payload sample), or
  separate-target Open validates that the bound Snapshot still exists and that
  File Reference's child witness; child drift makes that reference and
  whole-table SQL unavailable without affecting an unchanged peer reference;
- a Paimon SQL Run validates before and after execution the bound Snapshot and
  exact Schema plus the complete retained inventory of Manifest, active data,
  extra, deletion-vector, and index paths the pinned provider may read; Snapshot
  expiration makes all Live Source Reads unavailable, while drift in another
  Query input makes SQL unavailable without disabling an unchanged child's
  direct reads; and
- a transient operation error that proves no witness drift fails that operation
  but does not permanently change Live Read Availability.

A confirmed invalidation is not reversed if a path later reappears with the same
surface attributes. Open Latest Revision creates the new binding. A child whose
Structure Availability was already `unavailable` at Open never obtained a
usable live-read witness and is not retried within that Session.

Preview, Page Detail, and a Query Run commit their new evidence only after their
post-validation succeeds. On post-drift, the new evidence is discarded; no Run
is created and the Latest successful Run is unchanged. Evidence committed by an
earlier successful Live Source Read remains revision-scoped evidence and is not
erased by later invalidation. Rendering a Stored payload already retained by a
successful Page Detail is projection, not another source read.

### Cancellation cannot race partial publication

An Open attempt checks cancellation at phase boundaries and inside bounded
capture loops. Once cancellation wins before the Session Publication Point, the
attempt becomes permanently non-publishable. It remains `canceling` and keeps
the single foreground-Open gate until the worker has unwound and released file
subjects, staged evidence, the pinned Table, and unpublished File References;
only then is it terminal `canceled`. An uninterruptible dependency or operating
system read may delay that transition, but no hidden second Open begins beside
it.

Publication and cancellation use one winner. If publication wins first, Open
succeeds and a later cancellation request has no effect. If cancellation wins,
even a worker that subsequently finishes cannot insert its result. Failure and
cancellation leave existing Sessions unchanged.

### The guarantee is deliberately observational

The user-facing and developer-facing contract is:

> A successful Open means the complete Structure Snapshot is rooted in one
> selected Target Revision; every `available` subject reported the same Revision
> Witness before capture, after capture, and before publication, and all evidence
> became visible at one Session Publication Point. An observed unstable subject
> published no decoded evidence.

That statement must stay next to its limit:

> This is a validated observation based on file identity, size, modification
> time, and Paimon's immutable-Snapshot semantics. It is not a one-instant
> filesystem or byte snapshot, a content identity, or a writer lock. A
> same-witness content replacement, a symlink or path race, or a change that is
> reversed between observations may escape detection.

Race-free provenance remains a separate descriptor-relative/no-follow and
stronger-content-identity problem. This ADR neither fixes nor weakens that
documented release blocker.

## Consequences

- The native capture modules need transaction-local candidates and resource
  accounting; the Session registry receives only a complete admitted result.
- The Parquet interface must accept one capture subject throughout Footer,
  optional index, and Page scanning rather than reopening the path per layer.
- The Paimon interface must expose the selected Snapshot/exact Schema pair,
  terminal artifact and child outcomes, all source witnesses needed by Live
  Reads, and zero-I/O bounded projection over the retained closure.
- Final validation adds a metadata sweep whose time and file-operation cost must
  enter the admission and progress design. It does not authorize unbounded
  parallelism.
- ADR-0028's old rule that every later native call checks Snapshot existence is
  replaced: only new Live Source Reads do. Cached structure always remains
  navigable.
- ADR-0028's validated-prefix behaviour on walk bounds is replaced by atomic
  admission: a successful Session never contains a cap-truncated closure.
- Existing successful Preview, Page Detail, Stored payload, and Run evidence can
  remain visible after source drift, but later presentation work must label stale
  Live Read Availability without presenting it as Structure Availability.

## Alternatives considered

### Copy bytes, hash every source, or require a writer lock

Rejected for this destination. Any could offer a stronger guarantee, but each
would turn the Open-time Structure Snapshot into a different product with much
larger I/O, storage, writer-coordination, or lifecycle scope.

### Trust size and modification time across repeated path opens

Rejected. It permits the previously observed A/B evidence mixture and does not
make one module responsible for coherent capture.

### Re-resolve latest or automatically retry after drift

Rejected. It silently changes the selected Revision, can starve under an active
writer, complicates cancellation, and repeats expensive capture without user
intent.

### Reject the whole Paimon table when one artifact or data child fails

Rejected. A damaged table is still worth inspecting. Terminal unavailable
evidence preserves the honest structural outcome while whole-table Query remains
closed wherever complete semantics cannot be proven.

### Retry an unavailable child later inside the same Session

Rejected. It would reintroduce unloaded structure and could bind source bytes
that were not part of the Open attempt. Open Latest Revision is the explicit
retry and rebinding operation.

## Required acceptance scenarios

Implementation tests must use deterministic capture hooks rather than timing
sleep races. They cover:

- stable standalone capture and mutation, disappearance, or replacement between
  Footer, optional Offset Index, Page-collection, final-validation, and
  publication phases;
- a stable malformed Footer, optional Offset Index, Page header, external chunk,
  and admission breach, proving mutation detection takes precedence over the
  settled terminal classifications;
- Paimon exact-Schema selection during concurrent schema evolution, a newer
  Snapshot committed after selection, no-Snapshot selection, root drift,
  Manifest drift, child drift, duplicate identities, and final validation;
- post-open Snapshot expiration and child mutation while every cached structure
  route still pages successfully with zero source reads;
- Live Source Read pre/post drift discarding Preview, Page Detail, or Run output
  while preserving earlier committed evidence and unchanged peer availability;
- cancellation before publication, publication winning the race, worker cleanup,
  no partial registry entry, and the one-Open gate remaining held through
  `canceling`; and
- documented escape cases for same-witness replacement and path-based TOCTOU,
  so tests do not overstate the guarantee they exercise.
