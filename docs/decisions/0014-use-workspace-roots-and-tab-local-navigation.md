# ADR-0014: Use Workspace Roots for discovery and Tab-local navigation for depth

- **Status:** Accepted
- **Date:** 2026-08-03
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0013's single global Context Navigator
- **Amended by:** ADR-0055's zero-or-one Root per native Window and Connections
  Activity; Root discovery remains separate from Tabs and Sessions
- **Preserves:** Pane-local mixed Tabs, recursive splitting, revision-bound
  Inspection Sessions, independent Query Contexts, format-native structure,
  immutable Run Target Bindings, typed Source Reveal, and explicit Comparison
  semantics
- **Scope:** Information architecture and interaction semantics; current
  implementation status is recorded below, and no arbitrary-path native open
  command is permitted

## Context

ADR-0013 correctly makes a Tab the highest visible work item, but its single
global Context Navigator still places one active Tab's internal hierarchy beside
the whole Workspace. That weakens the visual order: the control for navigating
inside a Tab appears above and outside the Tab that owns the route.

Users also need an IDE-like way to start from a local path, discover several
files, and open them as independent Inspection Tabs. That discovery surface
must not become another list of open work. Files and queries need to coexist in
Pane-local Tab Groups, while a query may bind targets discovered through
several roots and therefore cannot belong to one filesystem folder or catalog
root.

Discovery, lifecycle, and evidence ownership consequently need three distinct
levels. A Workspace Root locates candidates, a Tab owns one work context, and
the active Tab's Outline and Breadcrumb navigate within that context.

## Decision

- Define the **Workspace** as two sibling concerns: typed Workspace Roots
  exposed through a Workspace Explorer, and a recursive Split Tree containing
  Pane-local Tab Groups. A Root is a discovery starting point, not a parent of
  the Tabs opened from it.
- Define a **Workspace Root** as a typed discovery scope. The first planned root
  is a user-authorized local directory; future adapters may introduce other
  typed roots such as object-store prefixes, lakehouse catalogs, or database
  catalogs only when their own production contracts are designed. A Root owns
  no Tab, Inspection Session, Query Context, Revision, Run, route, or evidence.
- Keep one **Workspace Explorer** outside the Split Tree. It projects Roots and
  their discoverable targets and dispatches open or focus actions. It is not a
  second Open Tabs list, does not show Tab lifecycle, and does not own cached
  evidence. Removing or hiding a Root changes discovery only and never closes
  Tabs or cascades into Sessions, Query Contexts, Runs, or Table Bindings.
- Use this visible hierarchy:

  ```text
  Workspace
  ├── Workspace Roots / Explorer
  └── Split Tree
      └── Pane
          ├── pane-local mixed Tab Group
          └── Active Tab
              ├── Tab Outline
              ├── Structural Breadcrumb
              └── Content
  ```

- Replace ADR-0013's global Context Navigator with one **Tab Outline** in each
  Pane. It projects only that Pane's active Tab hierarchy and dispatches route
  navigation without owning the Route or evidence. The Tab Strip remains above
  the Outline, Breadcrumb, and content. A narrow Pane may collapse the same
  Outline into an overlay; this is presentation state, not another navigation
  or ownership model.
- Preserve format-native depth inside an Inspection Tab. For Parquet, the
  Outline exposes the target root, Schema, Row Groups, Row Group, and Column
  Chunks according to available evidence. A Query Tab instead exposes its Query
  root and evidence-backed Current Run children. Display modes such as Map,
  Profile, and Raw remain below structural routes.
- On ordinary Explorer activation, resolve the target's current Revision. If an
  Inspection Tab for that exact Target Revision is already open, focus it;
  otherwise perform a read and create a new root-level Inspection Tab. Explicit
  **Open Again**, **Open to Side**, or dragging an Explorer entry into a Pane
  always performs a fresh read and creates a new Tab. Dragging an existing Tab
  still moves only that Tab and performs no native I/O.
- Keep Query Tabs independent from Roots. One Query Context may bind several
  exact Target Revisions discovered through different Roots, and later removal
  of a Root does not mutate its Table Bindings or immutable Run Target Bindings.
- Keep Source Reveal independent from Explorer state. It resolves the exact Run
  Target Revision through typed Scan Binding evidence; it never substitutes
  the currently discoverable Revision at the same path.
- Treat browsing files beneath a local-directory Root as discovery, not as a
  directory-backed Parquet dataset. Dataset membership, partition discovery,
  schema reconciliation, and multi-file query registration remain separate,
  explicitly deferred contracts.
- Do not infer a generic production source seam from this information
  architecture. Every new Root kind still requires a real adapter, explicit
  access and identity semantics, bounded enumeration, and security review.
  The WebView must not gain arbitrary filesystem paths or broad filesystem
  access as an implementation shortcut.

## Consequences

The visual hierarchy now matches ownership: Workspace discovery sits beside
the Split Tree; Tabs remain the lifecycle surface; and navigation inside an
active Tab appears beneath its Tab Strip. Several files can be opened directly
from one or more locations without making the Explorer compete with open Tabs,
and Query Tabs remain first-class work that can span roots.

The focus-or-open rule avoids accidental duplicate Tabs for an unchanged exact
Revision, while explicit duplicate and side-by-side actions remain available.
Because Root removal is non-cascading, Tabs and immutable Run evidence do not
silently disappear when the discovery configuration changes.

At acceptance time, this decision did not itself change the runtime. The
migration required a bounded native Root registry and enumeration contract,
explicit user-authorized path handling, typed Explorer state, Pane-local Outline
state, stale-completion guards, and cross-stack verification. Mixed Inspection
and Query Tabs from ADR-0013 remain a separate migration. The current partial
implementation is recorded below.

## Implementation status

On 2026-08-03, the Pane-local Outline and local Workspace discovery portions
were implemented over the current Inspection Session/File Tab model. Each Pane
projects its own active Session's typed File, Query, and available Latest Run
routes; narrow Panes show the same projection as an overlay. This presentation
owns no route or evidence and does not implement mixed Inspection/Query Tab
kinds.

The implemented discovery slice consists of one bounded process-local native
registry and one Workspace Explorer outside the Split Tree:

- a native folder picker authorizes up to eight canonical non-symlink local
  directories;
- lazy, generation-scoped directory pages expose only opaque Root, Entry, and
  Cursor references plus display strings, directories, and regular `.parquet`
  or `.pq` candidates;
- native scans and caches are count-bounded, while root refresh invalidates the
  prior generation and there is no filesystem watcher or persistence;
- ordinary activation focuses an already-open exact path-and-stamp Revision or
  opens one, while explicit fresh, fresh-to-side, and Explorer drag actions
  create a new Inspection Session; and
- removing a Root removes discovery only and never closes a Tab or Session.

This is a concrete local discovery implementation, not a generic source
adapter. Directory-backed datasets, remote/object-store/lakehouse/database
Roots, independent Query Tabs, multi-table bindings, and typed Source Reveal
remain deferred or accepted-next. Browser Mock Explorer data is still visual
development evidence only; native folder selection and the complete GUI
workflow require manual sign-off.

## Alternatives considered

### Keep one global Context Navigator

Rejected because it places Tab-internal navigation outside the Pane and above
the Tab whose Route it projects, especially ambiguously when two Panes are
visible.

### Use the Workspace Explorer as the list of open work

Rejected because discovery targets and open work have different identity and
lifetime. It would restore the sidebar-owned lifecycle problem that ADR-0013
removed.

### Make Tabs children of the Root from which they were opened

Rejected because a Query may bind several Roots, a Tab must survive Root
removal, and the exact Revision owned by a Tab is not the live location shown
by the Explorer.

### Treat a local-directory Root as one queryable dataset

Rejected because directory discovery alone does not define membership,
partition semantics, schema reconciliation, or a reproducible dataset
Revision.
