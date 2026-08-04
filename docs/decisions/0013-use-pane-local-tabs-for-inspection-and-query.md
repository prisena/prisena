# ADR-0013: Use pane-local Tabs for independent inspection and query work

- **Status:** Accepted
- **Date:** 2026-08-03
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes:** ADR-0012's Open Sessions selector, tabless Panes, and Pane
  Assignments
- **Supersedes in part:** ADR-0009's Inspection-Document-only Tab role,
  ADR-0010's Session-local Query and Latest Run roots, and ADR-0011's Latest
  successful Run and failure-preservation semantics
- **Superseded in part by:** ADR-0014's Workspace Roots, Workspace Explorer,
  and Pane-local Tab Outline
- **Preserves:** revision-bound Inspection Sessions, independent Query
  Contexts, recursive splitting, format-native structure, immutable Run Target
  Bindings, typed Source Reveal, and explicit Comparison semantics
- **Scope:** Accepted information architecture and ownership model; the current
  Session-local File / Query / Latest Run runtime remains implemented until a
  separately verified migration completes

## Context

ADR-0012 removed Pane-local Tabs because a persistent Open Sessions navigator
appeared to provide the same selection surface. That makes the sidebar, rather
than the work item, own lifecycle and leaves no natural way to keep files and
queries open together. It also makes a Pane look like a permanent source slot,
even though users need IDE-like Tabs that can move between Panes without
changing their evidence.

Structure inspection and query analysis must remain distinct. Opening a file
reads structure and metadata; it is not shorthand for `SELECT *`. A query can
bind several files, lakehouse tables, or database relations, and its Run must
retain the exact revisions it actually used. Both activities nevertheless need
the same top-level affordances: several may remain open, each remembers its own
route, and any Tab may move to another Pane for ordinary side-by-side work.

The product retains only one Run per Query Context. Calling it Latest Run and
preserving an earlier success after a failed attempt hides which attempt the
user just made. The visible Run instead needs to represent the current accepted
attempt, including Running and Failed states.

## Decision

- Keep a recursive **Split Tree** whose leaves are **Panes**. Each Pane owns one
  local mixed Tab group: Tab order, active Tab, focus, and layout position only.
  Moving a Tab between Panes changes no Revision, route, binding, Run, or native
  resource identity.
- Make **Tab** the highest visible work-item and lifecycle level. A Tab is
  exactly one of two kinds:
  - an **Inspection Tab**, which owns one Inspection Session bound once to one
    Inspection Target and Target Revision; or
  - a **Query Tab**, which owns one independent Query Context.
- Keep one global **Context Navigator** outside the Split Tree. It projects the
  focused Pane's active Tab: format-native structure for an Inspection Tab, or
  Query, Run, Plans, Results, and Arrow structure for a Query Tab. It owns no
  Tab, Session, Revision, route, binding, Run, or evidence, and it is not a
  second list of all open work.
- Give every Pane content area its own Structural Breadcrumb for its active
  Tab. Each Tab owns one current structural Route, not browser Back/Forward
  history. Sidebar expansion, paging, selection, scroll, and display modes do
  not become breadcrumb levels.
- Make an Inspection Tab's target root its Overview page. Format-native children
  begin directly beneath that root. For Parquet the initial hierarchy is
  `Schema` and `Row Groups`, then `Row Group N`, then its Column Chunks; no
  generic Physical Storage or redundant Overview node is inserted.
- Keep an Inspection Tab fixed to its opening Revision. **Open Latest Revision**
  creates a new Inspection Tab at the target root and leaves the old Tab and
  cached evidence unchanged. A Target Revision is an identity, not a retained
  byte snapshot; unavailable old bytes remain unavailable rather than being
  replaced by latest content.
- Put SQL draft, explicit Table Bindings, execute controls, and status on the
  Query Tab root. A Table Binding maps one SQL-visible relation name to one
  exact Target Revision. Source changes require an explicit rebind; execution
  never silently resolves latest bytes.
- Retain at most one **Current Run** beneath a Query Context and label it `Run`,
  not `Latest Run`. Client-side validation that does not create a Run leaves the
  prior Run intact. Once native execution accepts an attempt and assigns a Run
  ID, it immediately replaces the prior Run and freezes its SQL, options, and
  Target Bindings. Planning or execution failure leaves that new Run visible as
  Failed; it never restores an earlier successful Run.
- Keep an existing Run visible while the SQL draft or current Table Bindings are
  edited, but identify that they differ from the Run Input. Source Reveal and
  provenance always use the immutable Run Target Bindings, never the Query
  Context's later editable bindings.
- Make the Run root its Summary or failure page without a redundant Summary or
  Error route. Expose only evidence-backed children:
  - `Plans / Plan Artifact / Operator / Child Operator`;
  - `Results` as a leaf containing output schema, authoritative totals, bounded
    preview, and explicit truncation; and
  - `Arrow Batches / Batch N`, with total batch count kept separate from the
    bounded collection of captured summaries.
- Treat Map, Profile, Raw, grid paging, sorting, preview row selection, and
  similar controls as display state rather than structural breadcrumb levels.
  A completed zero-row output is still Results evidence; failed Runs expose no
  Results or Arrow children unless such evidence was actually captured.
- Resolve Plan-to-source navigation only through typed Scan Bindings. **Source
  Reveal** is a weak, non-owning cross-Tab navigation to the exact Run Revision.
  It focuses an already open matching Inspection Tab when possible, otherwise
  tries to create one; explicit Open in New Tab or Open to Side may duplicate
  the view. It never appends storage structure to a Query breadcrumb, parses Raw
  Plan text, moves an existing Tab between Panes, or substitutes a newer
  Revision.
- Make closing an Inspection Tab release only its Inspection Session and cached
  evidence. Make closing a Query Tab release only its Query Context, editable
  bindings, Current Run, and captured evidence. Source Reveal creates no
  cascading ownership in either direction. Because query cancellation is
  deferred, a Running Query Tab cannot be closed until its Run becomes
  terminal.
- Keep ordinary splitting and side-by-side Tabs separate from Comparison. No
  split, drag, Source Reveal, or shared Target Revision implies alignment,
  synchronized navigation, equality, or semantic delta.

## Consequences

Files and queries can remain open together and move between Panes using one
consistent interaction model, while their evidence ownership stays distinct.
Inspection routes remain format-native, multi-source query provenance remains
Run-scoped, and a failed attempt cannot be mistaken for an older successful
Run. The global navigator and breadcrumbs expose hierarchy without becoming a
second lifecycle model.

The current reducer, UI routes, Tauri command facade, native Session registry,
and query result contract do not implement this decision. Migration requires
mixed Inspection and Query Tab identities; independent Query Context and
multi-binding state; accepted-attempt Run lifecycle; exact Run Input capture;
typed Target and Scan Bindings; evidence-driven Run routes; weak cross-Tab
navigation; and stale-completion guards. Until that migration passes its own
cross-stack and native workflow gates, current documentation must continue to
label Session-local File / Query / Latest Run behavior as implemented and this
record as accepted-next.

## Alternatives considered

### Keep Open Sessions as the sole selector with tabless Panes

Rejected because it gives lifecycle to the sidebar, duplicates the user's
mental model of open work, and does not naturally accommodate independent Query
Contexts beside Inspection Sessions.

### Treat opening a file as `SELECT *`

Rejected because metadata inspection and full execution have different costs,
failure modes, evidence, and lifecycle, while a real query may bind several
targets.

### Resolve every execution against latest source content

Rejected because it breaks reproducibility and makes Plan Source Reveal unable
to identify the exact source state used by a Run.

### Preserve the last successful Run after failure

Rejected because the visible Run would no longer represent the user's current
accepted attempt and could make stale successful evidence look current.
