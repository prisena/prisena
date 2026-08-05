# ADR-0016: Use Page-managed Tabs with Pinned and Preview lifecycles

- **Status:** Superseded by ADR-0018
- **Date:** 2026-08-05
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0013 and ADR-0014 clauses that make one Tab own
  exactly one Inspection Session or make an Inspection Session own the active
  presentation Route
- **Preserves:** revision-bound Inspection Sessions, Pane-local ordering,
  recursive splitting, Workspace Root discovery, format-native navigation,
  explicit fresh reads, layout-only Page movement, and explicit Comparison
  semantics
- **Scope:** Page lifecycle and Pane navigation; independent Query Contexts
  from ADR-0013 remain accepted-next rather than implemented by this slice

## Context

The implemented Workbench uses one File Tab as both the visible page and the
lifecycle owner of one native Inspection Session. Navigating from File Overview
to Schema, Query, or a Run mutates that Session's sole Route and therefore
replaces the visible work in place. This makes it impossible to keep a stable
page open while using an IDE-style reusable preview for another route.

The selected B prototype instead treats Tabs as graphical handles for open
Pages. It separates stable Pinned Pages from one reusable Preview Page in each
Pane, keeps a smaller Structural Breadcrumb inside the Pane navigation frame,
and lets Pages move between the two allowed Panes without changing native
evidence ownership.

## Decision

- Make **Page** the highest visible work item in a Pane. A **Page Tab** is only
  the Pane-local graphical handle for activating, moving, pinning, or closing
  that Page.
- Give each Page one exact Route and Page-local presentation state. An
  Inspection Page references one revision-bound Inspection Session; the
  Session owns native identity, cached evidence, query draft, and the currently
  implemented Run, but no durable presentation Route.
- Allow several Pages to reference one Inspection Session while retaining
  independent Routes and inline preview state. Activating a Page determines
  which Route is projected without rereading or cloning the Session.
- Give each Pane an ordered set of Pinned Pages and at most one Preview Page.
  Single-click navigation opens or replaces that Pane's Preview Page. Double
  click, an explicit Pin action, editing that requires stability, or dragging a
  Preview Page promotes it to Pinned before movement.
- Keep explicit native opens distinct from Page navigation. The file picker,
  Open Again, Open to Side, and Explorer drag perform fresh reads and create a
  Pinned Page for the new Session. Ordinary Explorer activation focuses an
  exact open Revision when possible; a newly read ordinary activation creates
  a Preview Page.
- Close only the named Page. A native Inspection Session is released only after
  its final Page reference closes. A final-reference close keeps the Page
  visible until native release succeeds; failure reports an error without
  resurrecting or silently losing ownership.
- Keep Page movement layout-only. Reorder, cross-Pane move, and second-Pane
  creation dispatch one reducer intent and perform no native read, close, or
  Session recreation. An empty Pane contracts and at most two Panes remain
  visible.
- Keep the reducer under `src/workbench/` as the sole durable Page, Preview,
  Pin, Pane, and Split Tree authority. A drag adapter may own transient pointer
  geometry and overlays only.
- Render each Pane's navigation as one 66-pixel frame: a 42-pixel Page Tab row
  above a 24-pixel Structural Breadcrumb row. The visibly separate Preview slot
  is a Prisena design choice inspired by, but not copied from, VS Code.

## Consequences

Stable evidence pages can remain open while outline or drill-down navigation
uses one automatically managed Preview Page. Page titles describe the current
route rather than exposing native Session identity, while Revision and source
details remain available as evidence metadata.

The frontend state gains Page identity and final-reference Session cleanup.
Async requests that depend on a Route must carry or validate the initiating
Page identity instead of reading a Session-owned Route. Existing Session-local
query and Run behavior remains an explicitly implemented limitation until the
independent Query Context migration from ADR-0013 is completed.

## Alternatives considered

### Keep one Page per Inspection Session and only restyle the strip

Rejected because it would preserve Session-owned navigation and could not
provide real Preview replacement or several independently restorable routes.

### Embed the Code-OSS Workbench or adopt a second layout model

Rejected because neither choice supplies Prisena's Page-to-Session lifetime
rules, while both would weaken reducer ownership. A narrow dnd-kit adapter may
be used only for transient drag mechanics.
