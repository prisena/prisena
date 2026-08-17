# ADR-0010: Bind each File Tab to a revision-scoped Inspection Session

- **Status:** Accepted
- **Date:** 2026-08-01
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0002's flat eight-destination navigation
- **Supersedes in part:** ADR-0009's shared Document, Pane-owned navigation,
  and accepted Comparison Studio composition
- **Preserves:** ADR-0007's Plan evidence model and ADR-0008's same-Run Plan
  Phase Pair boundary
- **Amended by:** ADR-0050's Session Publication Point, retained structure, and
  scope-specific Live Read Availability contract; ADR-0052's versioned Open
  Budget Policy, Retained Account, and process Session admission; ADR-0056's
  immutable remote access lease, Object Revision binding, and reused Session
  interface
- **Implementation status:** Implemented; automated and Browser Mock gates pass.
  Native GUI file selection and the full workflow still require manual sign-off

## Context

The first Workspace implementation retained one current Parquet Document and
one latest Execution Run, then placed two independently navigated Panes over
that shared state. This made a split look like two working contexts while file
identity, query evidence, and refresh lifetime remained shared. It also made
opening another path destructive: the new file replaced the current Document
and closed the split.

Prisena instead needs ordinary IDE-like work: several local files can remain
open, the same path can be opened more than once, and a File Tab can move into a
second column without silently rereading or sharing evidence. A file may change
after it is opened, so refreshing in place would also mutate the provenance of
the view the user is already inspecting.

## Decision

- Treat one **Inspection Session** as the state and evidence ownership boundary.
  One File Tab represents exactly one Session, and opening a file always creates
  a fresh Session even when another Tab already names the same path or Target
  Revision.
- Bind a Session once to one canonical path and observed Target Revision. The
  Session owns its Inspection Route, Structural Breadcrumb, metadata paging and
  selection state, scroll state, SQL draft, and at most one Latest Run.
- Keep an Execution Run beneath its owning Session. A successful query atomically
  replaces only that Session's Latest Run and enters `Latest Run / Summary`; a
  failed query remains in Query and does not erase the last successful Run.
- Use three stable root routes inside every File Tab: **File**, **Query**, and
  **Latest Run**. File contains format-native structure pages; Latest Run
  contains Summary, Plans, Results, and Arrow. Structural Breadcrumbs show route
  ancestry, not visit history or cross-revision identity.
- Make **Open Latest Revision** create a new Session for the same canonical path.
  It copies the source Session's SQL draft and re-resolves its presentation route
  against the new Revision, falling back to the nearest valid ancestor when
  necessary. It never copies the Latest Run or mutates the source Session.
- Keep Pane as an internal layout concept. A Pane owns only its File Tab order,
  active Tab, and layout position. Moving a Tab between Panes moves the existing
  Session reference without rereading, duplicating, or rebinding it.
- Represent layout as a recursive Split Tree whose leaves are Panes. The current
  prototype exposes at most two visible Panes and contracts an empty leaf; that
  presentation cap does not hard-code a two-column state model.
- Keep the native Session registry keyed by opaque process-local Session ID.
  Metadata and query commands identify the Session explicitly. Closing its File
  Tab releases its native state; there is no hidden Session,
  Revision, or Run history.
- Preserve already captured, revision-scoped evidence in an old Session. Any
  later native operation that would rely on the path's current bytes still
  verifies size and modification time against the Session's stamp and may reject
  the operation. Prisena does not claim that an old Session is a byte snapshot.
- Treat ordinary side-by-side Panes as independent inspection only. They do not
  synchronize route, selection, scrolling, query state, or Run evidence and do
  not create Comparison Participants, Alignment, or semantic deltas.
- Keep same-Run Plan Phase Pair inside `Latest Run / Plans` with ADR-0008's
  Artifact-local semantics. Its Twin Canvas is unrelated to Workspace splitting.

## Consequences

The same path and different revisions can remain visible at once without hidden
sharing. Opening, refreshing, moving, and closing now have separate meanings,
and an Execution Run always retains an unambiguous Session and Revision owner.
Future format-specific View Modules can preserve native hierarchy beneath the
File root without forcing Row Groups, Manifests, or database Relations into the
Workspace shell.

The frontend and native command interfaces must carry Session identity, reject
stale completions, and release native state explicitly. Several open Sessions
can retain several complete Parquet footers, so memory is no longer implicitly
bounded by a singleton current file; the prototype must either enforce and test
an open-Session limit or document the missing limit. Because old bytes are not
snapshotted, a changed path can leave cached evidence readable while preventing
new metadata I/O or query execution in that old Session.

## Alternatives considered

### Share one Document and Latest Run across split Panes

Rejected because independent-looking views would still affect each other's
query evidence and revision lifetime.

### Refresh the active Tab in place

Rejected because it would change the evidence identity beneath existing
navigation and make old/new revision inspection impossible without a separate
history model.

### Make an Execution Run a Workspace Tab

Rejected because it would separate query evidence from the Session, SQL draft,
Target Binding, and Revision that produced it.

### Enter a Comparison mode whenever a second Pane opens

Rejected because layout alone proves no compatible identity, alignment, metric
semantics, or synchronization contract.

## Revisit conditions

Revisit this decision when durable Workspace persistence is accepted, when
measured Session memory requires eviction or disk-backed snapshots, when an old
Revision must remain queryable after its path changes, or when a real semantic
Comparison Capability is implemented.
