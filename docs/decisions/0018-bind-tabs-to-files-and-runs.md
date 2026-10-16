# ADR-0018: Bind Tabs to Files and Execution Runs

> [!NOTE]
> **Run Tab lifecycle superseded in part by
> [ADR-0180](0180-give-every-accepted-query-run-its-own-run-tab.md).**
> Every accepted Run now gets its own Run Tab at acceptance, failed and
> canceled ones included; the Latest successful Run pointer is gone and the
> Session's Current Run is its most recently accepted Run; closing a queued or
> running Run's Tab cancels the Run after asking, and closing any Run Tab
> leaves a Run Record. File Tabs, Pane-local Tab groups and the final-reference
> release of the native Session stand. Implementation pending.

- **Status:** Accepted
- **Date:** 2026-08-05
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes:** ADR-0016 and ADR-0017 clauses that make a route-specific Page
  the visible work item or allow several route Pages to reference one Session
- **Preserves:** revision-bound Inspection Sessions, uniform Tab controls,
  Pane-local ordering, layout-only drag, final-reference native cleanup, the
  two-Pane limit, and the compact Structural Breadcrumb below the Tab strip

## Context

The Page-managed model made Overview, Schema, Row Groups, Column Chunks,
physical Pages, Query, and Run destinations independently openable Tabs. That
treated navigation depth as work-item identity: drilling through one file
filled the Tab strip with route snapshots and made the Breadcrumb secondary to
Tab management.

The intended workbench model is closer to an IDE document surface. A Tab should
identify durable work—a particular opened file Revision or a particular query
execution—not every destination visited inside that work.

## Decision

- A **File Tab** binds exactly one revision-bound Inspection Session. One native
  file open creates one File Tab. Its title remains the source name while its
  File-or-Query Route changes in place.
- Overview, Schema, Schema Field, Row Groups, Row Group, Column Chunk, physical
  Page, and Query navigation never creates a Tab. The Structural Breadcrumb
  renders the active Route's ancestors and navigates the same File Tab back to
  an ancestor.
- A successful query updates only its Session's Latest successful Run pointer
  and creates one new **Run Tab**. The initiating File Tab remains at Query.
- A Run Tab retains the exact returned `QueryResult` as an immutable frontend
  snapshot. Summary, Plans, Results, and Arrow change only that Run Tab's Run
  Route. Later successful queries create later Run Tabs and never replace an
  older Run Tab's evidence.
- A File Tab exposes no Latest Run destination or prior Run summary. Successful
  execution is the only automatic Run-Tab creation path; afterward the Run Tab
  is reached through the Pane's Tab group. Its Outline and Breadcrumb describe
  only that exact Run.
- A Pane owns one ordered group containing both File and Run Tabs. Reorder,
  cross-Pane move, and second-Pane creation remain layout-only and perform no
  native read or rerun.
- Closing a Tab removes only that work item. The native Inspection Session is
  released after the final File or Run Tab that references it closes.
- The reducer under `src/workbench/` remains the sole durable authority for Tab
  kind, Route, Run snapshot, Pane membership, Split Tree, and final-reference
  cleanup. The dnd-kit adapter owns transient drag geometry only.

## Consequences

File exploration now has one stable visual anchor. Deep structure is expressed
by the Outline and Breadcrumb, so navigating from a Row Group to a Column Chunk
or physical Page does not grow the Tab strip. Query executions remain
independently inspectable and draggable, and retaining more than one Run makes
their evidence genuinely immutable in the frontend.

The native backend still retains only the Session's Latest successful Run; Run
history is not persisted or fetched from a native registry. Open Run Tabs hold
the bounded `QueryResult` payloads already returned to the WebView and disappear
when closed or when the process exits.

## Alternatives considered

### Keep one Tab per route

Rejected because route depth is navigation state, not durable work identity,
and it makes the Tab strip compete with the Structural Breadcrumb.

### Keep only one mutable Latest Run destination inside the File Tab

Rejected because a later successful query would replace evidence the user may
still be inspecting and would not satisfy the requirement that one Tab bind one
query Run.

### Create a separate Query-editor Tab before execution

Deferred. The implemented query draft is still Session-scoped and single-file;
introducing independent multi-source Query Contexts requires its own product
and native-lifetime decision.
