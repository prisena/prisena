# ADR-0031: Adopt the locked VS Code 2026 Workbench direction

> [!NOTE]
> **Minimum window amended by
> [ADR-0174](0174-let-every-workbench-boundary-follow-the-pointer.md).** Windows now go down
> to Code-OSS's 400×270; at narrow widths the title bar folds its centre
> rather than wrapping. The original body is preserved.

- **Status:** Accepted; implementation pending issues #77–#79 and native
  acceptance pending issue #80
- **Date:** 2026-08-08
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0029's identity-only title-strip clause, its
  placement of every title action outside that strip, and its deferral of all
  command-center and content-surface work; ADR-0030's one shared card fill,
  two-plane backdrop/card choice, and persistent active-Pane accent edge
- **Preserves:** ADR-0029's macOS-native hybrid chrome, region geometry,
  ambient-redundancy Status Bar, Explorer icon language, and semantic/accent
  separation; ADR-0030's backdrop role, rounded hosts, 8px
  gutters/radii, and neutral segmented Tabs; ADR-0018 File/Run Tab and Route
  ownership; reducer, `src/api.ts`, and native-command seams; authoritative
  evidence, paging, virtualization, light/dark/system, and fixed semantic
  accent roles
- **Locks:** issue #75 Variant A, Balanced Role Planes, including the owner's
  amendment that the shared left Tool surface contains one collapsible Tab
  Outline below Explorer

## Context

ADR-0029 selected the VS Code-shaped macOS Shell and ADR-0030 replaced its
flat presentation with rounded Explorer and Pane hosts over a backdrop. Review
of pull request #70 found that the geometry was close to the desired shape but
the functional hierarchy still read as one generic card system: Explorer and
editor used the same surface role, active-Pane framing spent accent at rest,
the title center remained decorative, every wide Pane permanently paid for a
208px Outline, visible copy fell as low as 6.5–9.5px, and nested layout cards
prevented a Pane from reading as one evidence editor.

Issues #71–#74 resolved surface hierarchy, Command Center, structural
navigation, and evidence-editor density. Issue #75 combined them in a
permanently labelled, browser-only Mock. During live review the owner retained
Variant A and required a VS Code-shaped Outline section on the left. The
result keeps Pane-local navigation while adding one shared active-Tab
projection beside Workspace discovery.

VS Code 1.132 is a reference for hierarchy, typography, interaction grammar,
and accessibility, not a pixel specification or runtime dependency. The role
names below are Prisena's semantic vocabulary inferred from pinned upstream
theme sources and official UX guidance. Prisena neither embeds Code-OSS nor
claims Microsoft sponsorship or exact visual equivalence.

The accepted contract is not yet the production runtime. Issues #77–#79 must
rewrite it through existing production seams, and issue #80 must perform the
native macOS acceptance matrix before current-capability documentation may
claim it as implemented.

## Decision

### Role planes and accent budget

Keep ADR-0030's rounded macOS geometry, but assign explicit roles:

- the backdrop carries title, Activity Bar, Status Bar, and gutters;
- opaque **Editor** surfaces carry Panes and dense evidence;
- **Tool** surfaces carry Workspace Explorer and the shared Tab Outline; and
- transient **Action** surfaces carry Quick Access, menus, and notifications.

Editor and Tool must differ through neutral fill and hairline in light and
dark without relying on accent. Elevation shadow belongs only to Action
surfaces. Remove the resting active-Pane accent perimeter. Accent is reserved
for visible keyboard focus, current selection, the primary action, and
drag/drop feedback. Success, warning, danger, evidence, storage, type, codec,
Plan, and coverage colors remain independent.

Owner review on 2026-08-11 parked user-selectable accent palettes until a
separate appearance redesign. This does not widen Appearance state: the
implemented control owns only system/light/dark preference for the current
session, while the fixed accent remains a presentation token.

### Bounded Command Center

Replace the identity-only center with one context-labelled trigger and one
bounded Quick Access overlay. The trigger displays the active File/Run Tab and
Route, falls back to the Workspace Root when no Tab is active, and displays an
open prompt when neither exists.

Search is limited to open Tabs, valid Routes projected for the active Tab, and
a closed set of admitted actions: open/replace Workspace Root, open Parquet,
open Paimon, toggle Explorer, move the active Tab to a new or existing other
Pane, focus an existing Pane, and equalize an existing split. Back/Forward are
omitted because no navigation-history model exists. `⌘P` is a fixed product
shortcut, not a configurable keybinding system.

The overlay owns only open, query, and highlighted-option state. It must call
existing Shell callbacks, `InspectorWorkspaceActions`, Session actions,
source actions, reducer admission, `src/api.ts`, and native pickers. It adds no
arbitrary-path command, universal Route protocol, extensible command registry,
native command, or second owner of Workspace state.

### Continuous editor and structural navigation

Remove the permanent 208px Pane-internal Outline. Every Pane retains its
Structural Breadcrumb and gains bounded Pane-local **Structural Quick
Navigation** over format-valid fixed roots plus its current evidence-backed
trace. It accepts no arbitrary ordinal, offset, path, manifest name, or File
Reference.

The shared left Tool surface contains two sibling projections:

1. Workspace Explorer, which remains Root discovery only; and
2. one collapsible **Tab Outline**, visible when an active Tab exists and
   projecting only the active Pane's active File or Run Tab.

Two Panes never create two shared Outlines. Hiding the Tool surface hides both
projections; collapsing Tab Outline does not change editor width beyond that
already occupied by the Tool surface. Adjacency transfers no Session ownership
to Explorer. Tab Outline and Structural Quick Navigation own no Session,
Revision, Run, Route, evidence, scroll, or native lifetime. Before navigation,
they re-resolve a typed Route from current Tab/Session/Revision evidence and
then call the existing action; reducer normalization remains authoritative.

### Shared-frame flattening and semantic evidence islands

Below the Breadcrumb, one Pane is one continuous evidence-editor canvas.
Flatten generic route frames, nested navigation/metric/property cards, and
decorative headers into document headings, summary bands, compact toolbars,
property grids, and hairline-separated sections.

Retain a bounded surface only when it expresses a real evidence scope,
interaction, warning/state, or repeatable physical entity. These Semantic
Evidence Islands include VirtualTable, CodeMirror/SQL, Raw Plan/JSON and other
authoritative code evidence, inline current-data preview, warnings, errors,
unavailable and containment/query-disabled notices, Column Chunk and Paimon
field items, Plan Map and selected-entity inspectors, source/path evidence,
and semantic tags. In-flow islands use fill, hairline, and modest radius but
no elevation shadow.

Schema, Row Group, Column Chunk, Page, Paimon, Results, Arrow, Plan, table, and
SQL internals change only through named shared chrome and typography work.
Their paging, virtualization, selection, completion, evidence, and immutable
Run semantics remain unchanged.

### Density and accessibility

- Primary Workbench, Explorer, Tab, and body text: 13px.
- Property/body labels and values: 12px.
- Secondary, caption, and Status copy: at least 11px.
- Table header: 11px; table cells: 12px.
- Numeric, code, and SQL evidence: 12px monospace at 18–19px line height.
- Section headings: 13–14px; route titles: 16–18px.
- No visible text below 11px, except a 10px micro-badge with a complete
  accessible name. Non-text status dots and decorative marks may be smaller.
- Preserve 35px Tabs, 22–24px Breadcrumb, 28–30px compact controls, 30–32px
  table rows, and 34–36px section toolbars unless clipping evidence justifies
  a documented adjustment.

At 1080×700 the title remains one line, center detail elides before native or
trailing controls collide, property grids become one column, and overlays stay
inside their owning Pane or viewport without page-level horizontal scrolling.
Title controls opt out of the drag region; the remaining strip continues to
drag the native window.

Triggers expose expanded/popup state. Quick Access and structural pickers use
dialog plus combobox/listbox semantics with Arrow, Home/End, Enter, Escape,
and focus restoration. Prisena retains a visible 2px keyboard focus indicator;
this is an explicit acceptance requirement, not a copied upstream pixel value.

### Protected ownership and evidence contracts

This decision changes presentation only. It does not change:

- File/Run Tab, Session, Revision, Run, preview, or Split Tree ownership;
- the two-visible-Pane cap or empty-Pane contraction;
- target discriminators, typed Routes, Route normalization, or opaque native
  references;
- Session lifetime, Latest Run, successful immutable Run Tabs, or scroll keys;
- native containment, read-only SQL, complete execution drain, Plan authority,
  result/Arrow limits, metadata paging, or inline preview limits;
- `src/api.ts` normalization and the explicit Tauri command surface; or
- typed-i18n ownership of static copy and untranslated authoritative evidence.

## Consequences

Theme vocabulary expands from one generic card to explicit backdrop, Editor,
Tool, Action, focus, and selection roles in every appearance mode. ADR-0030's
geometry remains recognizable, but identical Explorer/editor fills and the
focused-Pane accent ring cease to be conforming implementations.

The title strip gains real controls and a finite command union without gaining
a command platform. The shared Tool surface gains active-Tab Tab Outline while
Workspace Explorer remains discovery-only. Removing the Pane-internal Outline
returns width to evidence, while Breadcrumb and quick navigation remain usable
when the Tool surface is hidden.

Flattening requires explicit component presentation roles rather than broad
CSS selectors: shared frames may flatten without changing disclosure or local
state, while Semantic Evidence Islands retain their interaction boundaries.

The retained prototype is Mock decision evidence, not production code. It is
archived only after #77–#79 land and #80 passes the native 1440×920 and
1080×700, light/dark/system acceptance matrix. Until then, product documents
must label this direction accepted but not implemented or native-accepted.

## Rejected alternatives

- **Keep ADR-0030 unchanged.** Rejected because one card fill collapses the
  Editor/Tool hierarchy and the resting Pane edge overspends accent.
- **Restore ADR-0029's flat full-bleed planes.** Rejected because it discards
  the owner-approved rounded macOS geometry.
- **Permanent Pane-local Outline or Outline-only Tool View.** The former
  duplicates width in two Panes; the latter removes always-local Breadcrumb
  and quick navigation. One shared Tab Outline plus Pane-local navigation
  preserves both overview and local context.
- **Flat Evidence Canvas.** Rejected because removing every boundary erases
  real evidence scopes, repeated entities, interaction state, and warnings.
- **General command palette, history, and configurable keybindings.** Rejected
  because no honest history or extensible command model exists and the platform
  scope is unjustified.
- **Pixel-copy VS Code or embed Code-OSS.** Rejected because Prisena's typed
  evidence model, native seams, identity, and maintenance constraints require
  an independent implementation.

## References

- [VS Code 1.132 Workbench typography and focus CSS](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/media/style.css)
- [VS Code 1.132 2026 Light theme](https://github.com/microsoft/vscode/blob/1.132.0/extensions/theme-defaults/themes/2026-light.json)
- [VS Code 1.132 2026 Dark theme](https://github.com/microsoft/vscode/blob/1.132.0/extensions/theme-defaults/themes/2026-dark.json)
- [VS Code UX guidance](https://code.visualstudio.com/api/ux-guidelines/overview)
- [VS Code editor-action guidance](https://code.visualstudio.com/api/ux-guidelines/editor-actions)
- [VS Code Quick Pick guidance](https://code.visualstudio.com/api/ux-guidelines/quick-picks)
- [VS Code Views guidance](https://code.visualstudio.com/api/ux-guidelines/views)
- [VS Code accessibility guidance](https://code.visualstudio.com/docs/configure/accessibility/accessibility)
