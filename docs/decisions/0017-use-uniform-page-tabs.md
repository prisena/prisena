# ADR-0017: Use uniform Page Tabs

- **Status:** Superseded by ADR-0018
- **Date:** 2026-08-05
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0016 clauses that divide Pages into Pinned and
  Preview lifecycles
- **Preserves:** Page-owned Routes, revision-bound Inspection Sessions,
  final-reference native cleanup, Pane-local ordering, layout-only movement,
  the two-Pane limit, and the 42-pixel Tab row above the 24-pixel Breadcrumb

## Context

ADR-0016 introduced a visibly separate Preview slot, explicit Pin action,
double-click promotion, persistence state, and promotion rules during dragging.
That model made ordinary Page management feel heavier than the investigation
needed and spread one presentation distinction through the reducer, App
orchestration, drag adapter, and Tab UI.

## Decision

- Give every Page the same lifecycle. A Pane owns one ordered Page Tab Group and
  one active Page, with no Pinned/Preview partition or persistence flag.
- Opening a Route focuses the already-open Page for the same Session and Route,
  or appends a new ordinary Page when no exact Page exists. Route navigation
  never replaces another Page automatically.
- Keep file opens explicit: ordinary Explorer activation focuses an exact open
  Revision when possible or creates a Session and Page; picker, fresh,
  fresh-to-side, and Explorer drag actions always create a new Session and Page.
- Keep Page close and movement unchanged in meaning. Reorder and cross-Pane
  movement perform no native read, while a native Session is released only
  after its final Page reference closes.
- Keep drag geometry in the dnd-kit adapter and all durable Page, Pane, Route,
  Split Tree, and final-reference rules behind the reducer interface.
- Render one horizontally scrollable Tab strip per Pane. Remove Pin controls,
  Pinned/Preview labels, italic Preview styling, double-click promotion, and
  promotion side effects from dragging.

## Consequences

The Page-state interface is smaller and the visible Tab strip has one clear
model. Navigation may retain more Pages because none are silently replaced;
users close unwanted Pages explicitly, while exact Session-and-Route reuse
prevents duplicate Pages for the same work item.

The change does not revert Page ownership to Inspection Sessions and does not
change native evidence, query, revision, or IPC contracts.
