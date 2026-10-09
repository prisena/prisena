# ADR-0034: Adopt a presentation-only Tool Dock Layout

> [!WARNING]
> **Persistence clauses superseded by
> [ADR-0173](0173-remember-the-workbench-layout-and-presentation-choices.md).**
> The Tool Dock layout is now remembered across restarts in the native
> Workbench State Document; the layout interface stays pure and validates what
> is restored. The original body is preserved.

> [!WARNING]
> **Default Outline placement superseded by
> [ADR-0174](0174-let-every-workbench-boundary-follow-the-pointer.md).**
> The active-Tab Outline now stands under the Explorer in the Primary Sidebar
> by default, and stacked Views are separated by sashes whose heights are
> remembered. The original body is preserved.

- **Status:** Implemented; native acceptance pending
- **Date:** 2026-08-08
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0031's fixed shared Tool surface, its placement of
  Tab Outline below Explorer, and the rule that hiding that one surface hides
  both projections
- **Preserves:** ADR-0031's Editor/Tool/Action roles, bounded Command Center,
  active-Tab structural projection, typed navigation, continuous evidence
  editor, typography, accessibility, and ownership protections; ADR-0032's
  bounded Code-OSS visual reuse; ADR-0033's recursive directional Editor Groups
- **Implementation gate:** Passed 2026-08-08 — pure transition/isolation tests,
  the complete frontend suite/build, and required-size light/dark Browser Mock
  geometry, keyboard, move-menu, reveal, and resize checks pass
- **Native acceptance:** Pending — Browser Mock evidence cannot satisfy the
  separate WKWebView/macOS drag, resize, title-drag, source-open, and Session
  lifecycle recheck

## Context

ADR-0031's **Variant A** selected Balanced Role Planes: one shared left Tool
surface containing Workspace Explorer and the active-Tab Tab Outline beside a
continuous Editor. That contract is implemented and natively accepted. The
later `docking-workbench` prototype reused the letter **Variant A** for a
different question: whether three fixed Tool Views should move among VS
Code-shaped Primary Side Bar, Secondary Side Bar, and Bottom Panel Parts. This
record calls the latter the **Docking Workbench Variant A** so the two decisions
cannot be mistaken for the same prototype or acceptance evidence.

The owner selected Docking Workbench Variant A after reviewing the three
placement alternatives. Explorer remains the discovery projection, Tab Outline
remains the single projection of the active Pane's active Tab, and the proposed
Evidence surface can be honest only if it projects existing typed active
context. Tool placement therefore needs a small presentation state machine, not
a second Workspace, Session, Route, Run, or evidence owner.

Code-OSS 1.132 supplies the interaction and visual reference, but its Workbench
Part, ViewContainer, View, service registry, layout persistence, extension,
Electron window, and terminal implementations remain incompatible with
Prisena's React and Tauri seams. The selected layout is an independent Prisena
implementation behind the bounded reuse policy in ADR-0032.

## Decision

### Orthogonal layout modules

Add one pure **Tool Dock Layout** module for presentation state. It owns only
fixed Tool View placement, order, visibility, collapse state, active Bottom
Panel tab, requested region sizes, effective responsive sizes, and reset
defaults. Its closed transition interface admits move, reorder, reveal,
view-toggle, view-collapse, region-toggle, region-resize, and reset intents and
projects render-ready Primary, Secondary, and Bottom regions.

The Tool Dock Layout is orthogonal to the existing Workspace **Editor Split
Tree**. File and Run Tabs remain inside recursive directional Editor Groups;
they never enter a Tool region. Moving a Tool View never moves a Tab, changes a
Pane, navigates a Route, rereads a source, opens or closes a Session, creates a
Run, or asserts Comparison. Moving a File/Run Tab continues through the existing
Workspace reducer and separate Tab-drag adapter. Tool View drag payloads and
drop targets must use a distinct adapter and namespace so neither layout can
dispatch the other's action accidentally.

### Fixed Tool Views and regions

The admitted Tool Views are fixed product projections, not a registry:

1. **Workspace Explorer** — the existing discovery-only projection and its
   existing open/focus/fresh actions;
2. **active-Tab Tab Outline** — exactly one shared structural projection of the
   globally active Pane's active File or Run Tab, with no Tab, Route, Session,
   Run, evidence, or native ownership; and
3. **Evidence Tool View** — a read-only active-context projection of exact
   existing typed state. It may display facts already held by the active
   Tab/Session/Run bindings, such as target identity and kind, Target Revision,
   current typed Route, current busy/error state, and the availability or
   bounded summary of existing Run evidence. It creates no new evidence and
   must not synthesize a log, event chronology, timestamp, progress history,
   filesystem observation, query result, native status, or provenance claim.

Those Views may be placed only in **Primary Sidebar**, **Secondary Sidebar**,
or **Bottom Panel**. Docking Workbench Variant A supplies the reset/default
layout:

- Explorer in Primary Sidebar;
- active-Tab Outline in Secondary Sidebar; and
- Evidence in Bottom Panel.

Primary and Secondary Sidebars render all assigned Views as independently
collapsible vertical stacks. Bottom Panel renders assigned Views as one tabbed
deck with one active View. An empty region is not rendered. Reveal preserves a
View's current placement, makes its region visible, expands/selects the View,
and never silently returns it to its default region. Toggle changes only the
named View or region. Reset restores the three default placements, order,
visibility, collapse/active state, and default sizes.

Pointer header drag is the direct move path. Every move, reveal, toggle,
collapse, and region resize also has a labelled keyboard path; separators use
ARIA separator semantics and bounded values. Resize state records requested
sizes separately from effective sizes so a narrow viewport can suppress or
clamp Parts without destroying the user's in-memory request. No state from this
decision survives process exit.

### Modern UI geometry

Use the pinned Code-OSS 1.132 `workbench.experimental.modernUI` direction
through Prisena's semantic tokens and local components: transparent shell
chrome over the backdrop, rounded floating Tool/Editor/Panel Parts, compact
neutral Tab and Tool headers, tight Part gaps, neutral resting fills and
hairlines, three-dot resize handles, and accent reserved for focus, selection,
primary action, and drag/drop feedback. Light, dark, and system modes keep the
13/12/11px visible-type floor selected by ADR-0031.

Prisena deliberately adds a neutral one-pixel border around the central Editor
host. Upstream Modern UI rounds the Editor content without outlining it; the
hairline is retained because Prisena's evidence canvas otherwise merges with
the shared backdrop when both Sidebars and the Bottom Panel are visible. It is
neither an active-Pane indicator nor an accent/focus perimeter. Internal Editor
Groups remain one continuous Editor Part separated by their existing Split
geometry rather than becoming independently floating Tool cards.

### Explicit exclusions

This decision adds no layout persistence or serialization, native command,
Tauri capability, filesystem or network access, PTY, shell or process surface,
terminal emulation, extension host, runtime View registry, detached native
window, configurable keybinding platform, telemetry, or Code-OSS Workbench
service graph. It does not adopt Code-OSS Part/View TypeScript or change
`src/api.ts`, native registries, target adapters, Workspace ownership, evidence
limits, read-only execution, containment, or Session lifetime.

## Consequences

The Shell gains a second small layout model, so its naming and adapter boundary
must remain visibly separate from the Workspace Split Tree. The Activity Bar,
title layout controls, Tool headers, and keyboard menus become projections over
that one Tool Dock state instead of maintaining local visibility booleans.
Responsive suppression becomes reversible because requested dimensions are not
overwritten by viewport clamps.

Explorer, Outline, and Evidence can occupy any admitted region without changing
their meaning. In particular, adjacency to a Pane or Panel never transfers
Session or evidence ownership. The Evidence Tool View is useful only to the
extent that current typed bindings already support its claims; an absent active
context produces an honest empty state rather than Mock evidence.

The `docking-workbench` page is frozen decision evidence. The production
implementation has passed the recorded automated/browser gate; the page is
retained temporarily for the explicitly pending native recheck and must not
continue as a parallel Workbench implementation.

## Rejected alternatives

- **Keep ADR-0031's fixed Explorer/Outline composition.** Rejected because the
  owner requires VS Code-shaped repositioning, Secondary Sidebar use, and a
  resizable Bottom Panel while retaining the existing Tool projections.
- **One universal Dock Tree for Tools and documents.** Rejected because it
  conflates presentation utilities with lifecycle-bearing File/Run Tabs and
  creates another path around the Workspace reducer.
- **Embed or copy the Code-OSS Workbench.** Rejected for the service-graph,
  ownership, upgrade, branding, and React/Tauri incompatibilities already
  recorded by ADR-0032.
- **General extension-contributed Views.** Rejected because only three real
  product projections exist and no plugin lifecycle, permission, or registry
  model is justified.
- **A shell Terminal as the Bottom Panel fixture.** Rejected because Prisena has
  no PTY/process capability and Mock terminal output would misrepresent product
  evidence.
- **Persist the layout now.** Rejected under ADR-0019; in-memory use must expose
  real needs and migration semantics before a durable format is admitted.
- **Match upstream by removing the Editor hairline.** Rejected because the
  owner-reviewed Prisena composition needs a neutral boundary around the dense
  evidence canvas; the deliberate adaptation is documented rather than
  presented as an exact upstream pixel copy.

## References

- [ADR-0031: Adopt the locked VS Code 2026 Workbench direction](0031-adopt-the-vs-code-2026-workbench-direction.md)
- [ADR-0032: Reuse bounded Code-OSS visual primitives through Prisena adapters](0032-reuse-bounded-code-oss-visual-primitives.md)
- [ADR-0033: Use recursive directional Editor Groups](0033-use-recursive-directional-editor-groups.md)
- [`docking-workbench` historical prototype record](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/docking-workbench/README.md) (source retired 2026-09-22; native acceptance remains separate)
- [Retired design prototype record](../PROTOTYPE_GOVERNANCE.md)
