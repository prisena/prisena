# ADR-0028: Bind a Paimon Session to a pinned snapshot

- **Status:** Accepted
- **Date:** 2026-08-07
- **Relates to:** ADR-0010 (revision-bound Inspection Sessions), ADR-0021,
  ADR-0023 (open-time containment), ADR-0024 (the validated walk), ADR-0026 (the
  seam at the Session), ADR-0027 (registration takes a pinned table)
- **Supersedes:** nothing
- **Amended by:** ADR-0050's snapshot-first exact-Schema selection, complete
  retained structure, and separation of expiration from structure navigation;
  ADR-0052's complete-or-fail Paimon budget and process admission policy;
  ADR-0054/ADR-0056's remote Object Revisions, Validated Object Closure, and
  same-Connection-Revision Open Latest semantics
- **Scope:** Revision identity, what opening reads, what later validation checks,
  what Open Latest Revision re-resolves, and close semantics for a Paimon target.

## Amendment enacted by ADR-0050 through ADR-0052

The historical Decision below no longer defines opening order or post-Open
structure access. Current Open selects one Snapshot first, reads that exact
Snapshot file and its exact referenced Schema, compares both with the pinned
table, retains the complete admitted Manifest/active-child structure, and
publishes atomically with a Retained Account. Structure and Retained Value
routes never check Snapshot existence or reread a source. Only later live reads
validate retained path witnesses; whole-table Query validates the complete
provider-readable inventory before and after execution. Snapshot expiration can
therefore block a live read without invalidating retained structure. Budget
exhaustion rejects Open rather than publishing a validated prefix.

## Context

A Parquet Session's Target Revision is its canonical path plus size and
modification time, and every later native call re-stats the file and rejects the
call if the stamp changed. That rule fits a format where a single file can be
rewritten in place.

Paimon behaves differently. A committed snapshot is immutable and is never
rewritten; new commits create new snapshot IDs, and an old snapshot leaves only
through expiration. A concurrent writer committing a new snapshot therefore
changes the table directory without invalidating a binding to an earlier
snapshot. Carrying the file-stamp rule across would invalidate Sessions whose
bound snapshot is still perfectly intact.

ADR-0023 requires validating every path the pinned snapshot can cause to be
opened, ADR-0024 makes that walk the same traversal that produces evidence, and
ADR-0027 requires the Session to hold an already-pinned table.

## Decision

- **Target Revision is the canonical table directory, the branch, the snapshot
  ID, and the schema ID**, scheme-qualified. It carries no directory timestamp
  or size stamp. The snapshot ID is already a commit identity, which is a
  stronger statement than a modification time.
- **Opening reads, in order:** the latest schema, the latest snapshot pointer and
  its snapshot file, then the validated walk of ADR-0023 and ADR-0024, then it
  pins the table. Validation and evidence come out of that one traversal.
- **A table with no snapshot opens.** Overview records that there is no snapshot
  and query is disabled. Inspecting a table that has not been written to is a
  legitimate thing to want.
- **Later native calls validate that the bound snapshot file still exists.** If
  it is gone, the call is rejected with that specific reason. Cached evidence
  stays visible under its old Revision label and is never silently refreshed or
  relabelled. Files that disappear after the walk surface as unavailable evidence
  where they are read, rather than being pre-scanned on every call.
- **The walk is complete or the table is not queryable.** It is bounded by a
  maximum validated entry count and a byte budget. Exceeding the bound disables
  query and marks the structure explicitly as validated only through the first
  entries walked. Everything displayed still comes only from validated entries,
  so ADR-0024's guarantee holds unchanged.
- **Open Latest Revision re-resolves the latest snapshot for the stored table
  directory and creates a new Session.** It copies the SQL draft. It copies a
  File route only after revalidating it against the new snapshot, and since
  manifest file names differ per snapshot most routes will not survive, so the
  usual outcome is Overview. It never copies the Latest Run.
- **Close is unchanged.** It releases only the named Session, and only after its
  final File or Run Tab closes. For a Paimon Session it additionally releases the
  pinned table and the retained walk.
- **Revision identity always carries the branch**, which is `main` throughout
  this slice, and the open path takes an internal revision selector with exactly
  one implemented variant. Adding tag selection or historical snapshots later
  must extend that selector without changing the identity's shape.

## Consequences

- A concurrent writer committing new snapshots does not invalidate an open Paimon
  Session, while a concurrent writer touching a Parquet file does invalidate a
  Parquet one. The two Session kinds look alike and behave differently here, so
  the documentation has to say this plainly rather than leave it to be inferred.
- Expiration is the one event that invalidates a Paimon Session, and the message
  should name it instead of reporting a generic change.
- The retained walk is the significant new per-Session memory cost, bounded by
  the same limit that bounds validation.
- Open Latest Revision usually lands on Overview, which is honest: the new
  snapshot's manifests genuinely are different objects.
- The Revision is a composite identity, not a hash, and must not be described as
  a content digest.

## Alternatives considered

### Carry the Parquet file stamp across

Rejected. It would invalidate a Session every time any writer committed anything,
including commits that cannot affect the bound snapshot.

### Revalidate every manifest on every call

Rejected. It pays a per-call cost for a guarantee the format's immutability
already provides, and it would make large tables slow at every interaction.

### Validate nothing after opening

Rejected. Expiration would then surface as an assortment of missing-file errors
rather than as the one thing that actually happened.

### Refuse to open a table too large to validate

Rejected. Large tables are worth inspecting, and structure evidence for a
validated prefix is more useful than nothing. Query is what must be withheld,
because a partial validation cannot support a whole-table read.

### Reuse the Session for Open Latest Revision

Rejected. It would contradict ADR-0010: a Session binds one Revision, and a new
snapshot is a new Revision.
