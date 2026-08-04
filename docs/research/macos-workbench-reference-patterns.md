# macOS workbench reference patterns

- **Status:** Research note for UI design decisions
- **Researched:** 2026-07-30
- **Scope:** Prisena document tabs, typed Resource Graph projections,
  draggable panes, comparison, plan inspection, and modular themes
- **Source policy:** Primary sources only: Apple design/developer
  documentation and first-party product documentation

## Decision summary

Prisena should remain a **workbench**, but its next design should replace the
current fixed three-column page with a constrained, composable shell:

```text
macOS window
└─ titlebar / toolbar
   └─ workspace
      ├─ navigator (a projection, not the Resource Graph itself)
      ├─ document area
      │  └─ split tree
      │     └─ pane group
      │        ├─ document tabs
      │        └─ one active view module
      ├─ contextual inspector
      └─ optional bottom evidence shelf
```

The central interaction should be **tabs first, split on demand**. Opening a
target adds a Document Tab to the active Pane Group. Dragging a tab or a view
to an explicit left, right, top, or bottom drop zone creates or moves it within
a bounded split tree. It must also be possible to perform every layout action
from menus, commands, and the keyboard. This combines Safari's document-tab
mobility, Xcode's focused editor panes, and the resettable docking of VS Code
and DataGrip without adopting an unconstrained canvas.

The shell should know about `Document`, `PaneGroup`, `SplitNode`,
`ViewModule`, `Selection`, and `ThemeTokens`; it should not know about Row
Groups, Iceberg manifests, database pages, or plan operators. Format and
execution adapters contribute typed nodes, capabilities, evidence, and view
modules. The same typed Resource Graph can therefore have several honest
projections — outline, column browser, table, timeline, or plan graph — without
pretending that the graph has one canonical tree.

## What current macOS guidance requires

Apple's current design principles emphasize clear hierarchy, harmony with
system geometry, consistency across window sizes, preserving context as a
layout adapts, and treating accessibility as a starting condition rather than
a retrofit. Its macOS-specific guidance explicitly favors comfortable
information density, resizable and configurable windows, menu-bar commands,
keyboard workflows, and personalization of toolbars and views
([Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines),
[Design principles](https://developer.apple.com/design/human-interface-guidelines/design-principles),
[Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos/)).

For Prisena this implies the following rules.

1. **Use familiar window regions.** Put global or document-level commands in
   the titlebar/toolbar, broad navigation at the leading edge, primary evidence
   in the center, and selection-specific details in a revealable trailing
   inspector. Don't put essential actions only in a bottom status area.
   Apple describes the macOS frame/body model and recommends a trailing
   inspector when a bottom bar cannot hold the information
   ([Windows](https://developer.apple.com/design/human-interface-guidelines/windows)).
2. **Keep toolbar structure stable as width changes.** Sidebar and history
   controls belong at the leading edge; high-frequency actions occupy the
   customizable center; inspector, search, and critical actions stay at the
   trailing edge. Every toolbar action also needs a menu command because a
   toolbar can be hidden or customized
   ([Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars)).
3. **Treat the sidebar as broad navigation, not the entire storage
   hierarchy.** Apple's guidance recommends no more than two hierarchy levels
   in a sidebar and moving deeper structures into a split content view. A
   sidebar should be revealable, resizable, and able to collapse as the window
   narrows
   ([Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars)).
4. **Use split views as the spatial grammar.** macOS split panes may be
   horizontal, vertical, or nested, with thin draggable dividers, sensible
   minimum and maximum sizes, persistent selection, hide/reveal commands, and
   drag and drop between panes
   ([Split views](https://developer.apple.com/design/human-interface-guidelines/split-views)).
5. **Make drag and drop additive, reversible, and explicit.** Apple recommends
   supporting it broadly, supporting multiple items where useful, and making
   mistaken drops undoable. Drop feedback must distinguish moving within a
   container from copying across containers
   ([Drag and drop](https://developer.apple.com/design/human-interface-guidelines/drag-and-drop)).
6. **Design the compact state, don't merely squeeze it.** A window needs a
   useful minimum size, and complex layouts should hide tertiary panes before
   collapsing the primary content. This is consistent with Apple's resizing
   guidance and Prisena's existing `1440 × 920` default and `1080 × 700`
   minimum
   ([Layout](https://developer.apple.com/design/human-interface-guidelines/layout),
   [current Tauri window configuration](../../src-tauri/tauri.conf.json)).
7. **Separate focus from selection.** Use a focus ring for fields and
   persistent row highlighting for hierarchy selections. Do not move focus
   unexpectedly when a linked pane updates
   ([Focus and selection](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection/)).
8. **Make the complete workflow keyboard accessible.** Full Keyboard Access,
   standard shortcuts, visible focus, commands for focus-next-pane,
   split/move/join, show/hide navigator and inspector, and an escape route from
   every pane are requirements, not optional power-user features
   ([Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards),
   [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility)).

### Liquid Glass and theme behavior

Liquid Glass is a **functional layer for controls and navigation**, not a
texture to apply to every card, table, or plan node. Apple says to keep Liquid
Glass out of the content layer, use it sparingly, prefer the regular variant
when text density or the background threatens legibility, and let standard
components adapt to Reduce Transparency and Increase Contrast
([Materials](https://developer.apple.com/design/human-interface-guidelines/materials),
[Adopting Liquid Glass](https://developer.apple.com/documentation/TechnologyOverviews/adopting-liquid-glass)).
The current macOS design applies glass to grouped toolbar controls, floating
sidebars, and edge-to-edge inspectors; standard split-item behaviors receive
the appropriate material automatically in AppKit
([Build an AppKit app with the new design](https://developer.apple.com/videos/play/wwdc2025/310/)).

Prisena is a React UI in a Tauri WebView, so it must not imply that a CSS blur
is a native AppKit material. The demos should use subtle translucent treatment
only for window chrome, the navigator, the inspector, and transient controls;
dense tables, code, raw plans, and graph canvases should use opaque or standard
content surfaces. Under Reduce Transparency they should become fully opaque.

Themes should be data, not component forks:

```text
Theme
├─ appearance: system | light | dark | high-contrast
├─ structural tokens: canvas, sidebar, panel, separator, elevation
├─ content tokens: text, code, table, graph edge
├─ interaction tokens: focus, selection, hover, drop target
└─ semantic tokens: observed, declared, warning, error, comparison delta
```

Accent must remain separate from evidence and status meaning. Theme modules may
change token values, typography roles, and approved icon sets, but must not
change layout semantics or recolor observed/declared/warning states into
conflicting meanings. Apple's color guidance calls for semantic, adaptive
colors, light/dark/increased-contrast variants, and communication that does not
depend on color alone
([Color](https://developer.apple.com/design/human-interface-guidelines/color),
[Dark Mode](https://developer.apple.com/design/human-interface-guidelines/dark-mode)).
This extends the repository's existing semantic token and system/light/dark
seam rather than replacing it
([current theme module](../../src/theme/index.tsx),
[current CSS tokens](../../src/styles.css)).

## Reference matrix

| Reference | First-party pattern | Adopt for Prisena | Avoid copying |
| --- | --- | --- | --- |
| Apple HIG | A macOS window has stable frame/body roles; toolbars group global and contextual commands; split views have resizable and hideable panes | Native-looking titlebar/toolbar hierarchy; thin dividers; menu and keyboard equivalents; hide inspector before compressing evidence | Essential commands that exist only in toolbar icons; critical state in a bottom bar |
| Finder | Customizable sidebar and toolbar; list, column, gallery, and preview projections over the same file objects; selection reveals metadata in a resizable Preview pane ([sidebar](https://support.apple.com/guide/mac-help/customize-the-finder-sidebar-on-mac-mchl83c9e8b8/26/mac/26), [views](https://support.apple.com/guide/mac-help/change-how-folders-are-displayed-mchldaafb302/mac), [Preview pane](https://support.apple.com/guide/mac-help/use-the-preview-pane-mchl1e4644c2/mac)) | Multiple Resource Graph projections sharing one selection; path/breadcrumb orientation; contextual metadata inspector | Treating each visual projection as a different document or duplicating resource identity |
| Safari | Tabs reorder, move between windows, detach, merge, group, pin, and remain individually titled ([use tabs](https://support.apple.com/guide/safari/use-tabs-for-webpages-sfri11576/mac), [arrange tabs](https://support.apple.com/guide/safari/arrange-tabs-ibrwbb6e21e4/mac), [Tab Groups](https://support.apple.com/guide/safari/group-tabs-ibrwa2d73908/mac)) | One tab per opened target in a Pane Group; drag tab to reorder, another pane, or a new window later; tab title plus format/provider badge | Using tabs for Overview/Schema/Plans as if those were independent documents; hiding identity when tabs get narrow |
| Xcode | Stable navigator/editor/inspector/debug regions; the active editor drives navigator and inspector context; editor panes split right or below, focus/maximize independently, and accept a selected file ([project window](https://developer.apple.com/documentation/xcode/configuring-the-xcode-project-window), [navigator/inspector linkage](https://developer.apple.com/documentation/xcode/managing-files-and-folders-in-your-xcode-project)) | Selection-driven inspector; focused pane is the command target; explicit split-right/split-down and focus-pane action; plan/results shelf below | Letting every panel float or making all regions equally prominent |
| Instruments | A track viewer gives overview and selection in time; the selected track drives a detail view and an extended detail inspector; an inspection head coordinates related evidence ([Getting Started with Instruments](https://developer.apple.com/videos/play/wwdc2019/411/), [current CPU workflow](https://developer.apple.com/videos/play/wwdc2025/308/)) | A shared evidence selection linking plan node, metrics, scanned resources, and inspector; overview plus detail-on-selection | Pretending a timeline exists when an adapter exposes no temporal evidence; auto-linking panes without a visible linked-selection state |
| VS Code | Editor tabs live inside editor groups; groups split in any cardinal direction; views move among primary/secondary sidebars and panels; layouts have reset and keyboard commands ([Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout), [User interface](https://code.visualstudio.com/docs/editing/userinterface)) | Bounded dock tree; preview drop zones; move/copy/open-to-side; maximize/equalize/reset; keyboard layout commands | Unlimited simultaneous groups, titlebar clutter, or exposing every layout preference in the first demo |
| VS Code themes | Workbench, syntax, file-icon, and product-icon themes are distinct; OS light/dark and high-contrast changes can be followed automatically ([Themes](https://code.visualstudio.com/docs/configure/themes), [Theming API](https://code.visualstudio.com/api/extension-capabilities/theming)) | Typed theme contracts and live preview; separate structural, code, icon, and semantic evidence tokens | Arbitrary adapter CSS or a theme that can change evidence semantics and hit targets |
| DataGrip | Database Explorer projects provider/schema/table hierarchies; editor tabs and tool windows split, detach, maximize, save layouts, and reset; the Query Plan keeps Operation Tree, raw plan, and cost flame graphs as sibling representations ([Database Explorer](https://www.jetbrains.com/help/datagrip/database-explorer.html), [editor splits](https://www.jetbrains.com/help/datagrip/using-code-editor.html), [layouts](https://www.jetbrains.com/help/datagrip/tool-window-layouts.html), [Query Plan](https://www.jetbrains.com/help/datagrip/query-execution-plan.html)) | Adapter-owned navigator projections; raw/tree/graph representations of one plan artifact; default plus named layout presets later | A database-specific object taxonomy in the shell; deep nesting of outer document tabs, result tabs, plan tabs, and tool-window tabs |
| DBeaver | Execution plans have graph and simple table views, node selection reveals details, and metrics are explicitly engine-dependent ([Query execution plan](https://dbeaver.com/docs/dbeaver/Query-Execution-Plan/)); data-editor panels expose value, metadata, and result details ([Panels](https://dbeaver.com/docs/dbeaver/Panels/)) | Keep adapter-native plan attributes; pair overview visualization with exact details; use the inspector for the selected operator | A universal “heavy path” or red-cost rule when costs from different engines or plan stages are not comparable |

## Concrete interaction model

### Document Tabs

A Document Tab represents one resolved inspection target and its in-memory
document state. Its identity is not a filename: show a primary display name,
then a compact provider/format or revision discriminator when needed. Closing a
tab closes that document view; it must not imply deleting or disconnecting the
underlying resource.

The HIG's `TabView` guidance is for a small set of mutually exclusive,
closely-related panes and warns against more than six. Prisena's open-target
tabs are instead **document/editor tabs**, like Safari, Xcode, and AppKit
window tabs. They may overflow, reorder, move between Pane Groups, and
eventually detach
([Tab views](https://developer.apple.com/design/human-interface-guidelines/tab-views),
[AppKit window tab management](https://developer.apple.com/documentation/appkit/nswindow/tabbedwindows)).
Overview, Structure, Schema, Data, Plans, Results, and other adapter views are
view-module choices inside a document, not more Document Tabs.

### Resource Graph projections

The navigator shows top-level providers, open targets, and at most one child
level. A deep physical or logical hierarchy opens as a content projection:

- **Outline/table:** scan and sort many typed nodes.
- **Column browser:** walk a deep ownership or containment path.
- **Timeline:** inspect snapshots, commits, Runs, or observed events only when
  the adapter exposes real ordering.
- **Graph:** inspect sharing, references, and non-tree edges.
- **Inspector:** show attributes and evidence provenance of the selected node.

All projections use a stable `ResourceNodeId`, preserve the visible selection
path, and label the edge type (`contains`, `references`, `produced-by`,
`scanned-by`, and so on). Finder demonstrates that one object collection can
have several useful projections, and Apple specifically recommends a column
view for repeatedly navigating deep hierarchies
([Column views](https://developer.apple.com/design/human-interface-guidelines/column-views)).

### Panes and Comparison

The layout is a binary split tree whose leaves are Pane Groups. Each Pane Group
contains tabs and one active module. A drag can:

- reorder within the tab strip;
- move a document to another Pane Group;
- drop on a cardinal edge to create a split;
- Option-drag to duplicate a view of the same document where supported.

Each operation needs a visible preview, a command/menu equivalent, Undo, and a
Reset Layout action. Pane headers expose document, module, linked-selection
state, and a concise More menu. Minimum widths prevent dividers and content
from disappearing.

Comparison is a relationship between two or more pane views, not a new storage
format and not an implicit global mode. It declares:

- the participating document and revision identities;
- the comparison capability and key supplied by adapters;
- whether selection, scrolling, expansion, or time range is linked;
- which facts are source evidence and which deltas are derived by Prisena.

Never synchronize by row number or similarly fragile visual position. Linked
selection is opt-in and visibly indicated; when one side lacks a comparable
node, keep the other selection and state “no counterpart”.

### Plan viewing

Plan viewing should be a focused view module over one immutable plan artifact,
with two independent selectors:

1. **Stage:** logical, optimized logical, physical, terminal metrics, or
   adapter-specific stages.
2. **Representation:** authoritative text/raw, operation tree, graph, metrics
   table, or a cost/time visualization when the engine supplies meaningful
   numbers.

Selecting an operator updates one contextual inspector and may highlight
related scans/resources in another pane when both adapters expose the
relationship. Raw plan text remains available and labeled as authoritative.
Graph nodes and metrics must preserve stage, engine, revision, and observed
versus estimated provenance. A generic shell must not normalize unlike engine
costs into one universal red “bad” scale.

## Three proposed design demos

These are reaction artifacts, not implementation commitments. Layout changes
remain in memory and mock-backed data must remain visibly labeled.

### Demo A — Resource Workbench

Purpose: test whether a generic target and typed Resource Graph remain
understandable without Parquet-specific navigation.

At `1440 × 920`, show a 248-point leading navigator, a flexible central
document surface, and a roughly 300-point contextual inspector. Use a single
document strip over the center. Demonstrate two projections of the same nodes:
an outline/table and a deep column browser. Keep the toolbar limited to Open,
back/forward selection history, search, layout, and inspector.

At `1080 × 700`, hide the inspector by default, reduce the navigator to about
220 points, move low-frequency toolbar items into overflow, and preserve the
central table at a useful width. Revealing the inspector may reduce the center,
but must not replace it or silently change selection.

### Demo B — Comparison Dock

Purpose: test tabs-first opening, cardinal drop targets, and trustworthy
cross-document comparison.

At `1440 × 920`, start with three Document Tabs in one Pane Group. Drag one
tab to the right edge to form two near-equal panes. The navigator may remain at
224 points; the inspector is hidden until a comparison row is selected.
Demonstrate an explicit link-selection toggle, mismatched-node state, split
resize, pane maximize, equalize, join, and Reset Layout.

At `1080 × 700`, collapse the navigator and inspector by default so each
comparison pane keeps roughly half the window. Only two panes may remain
simultaneously visible; a third comparison participant stays as a tab. Provide
commands for Move to Left/Right Pane and Focus Next Pane so drag is never the
only route.

### Demo C — Plan Observatory

Purpose: test whether plan structure, raw evidence, metrics, and scanned
resources can share a selection without becoming a decorative graph.

At `1440 × 920`, devote the main surface to an operation tree or graph, use a
resizable bottom evidence shelf for raw text or a metrics table, and show the
selected operator in a 300-point inspector. Stage and Representation are
compact controls in the pane toolbar, not another row of document tabs. A
second pane can show the related Resource Graph projection.

At `1080 × 700`, use Focus mode: hide navigator and inspector, fill the center
with the active plan representation, and keep one resizable bottom shelf.
Operator details reopen through the inspector command. Collapse stage and
representation choices into labeled menus before removing any plan evidence.

## Demo review matrix

Capture all three demos at both target sizes in light and dark appearances
(twelve baseline captures), then perform functional checks with Increase
Contrast, Reduce Transparency, Reduce Motion, keyboard-only navigation, and
VoiceOver.

Every demo review should verify:

- no table, plan, or document identity is hidden by resize;
- every divider remains discoverable and every pane has a useful minimum size;
- the active window, pane, document, focus, and selection are visually
  distinguishable;
- drag previews state move/copy/split outcomes and every outcome has a command
  alternative;
- rows and custom controls provide at least Apple's 20-point macOS minimum hit
  target, with 28 points preferred;
- color is not the sole carrier of evidence state or comparison result;
- light, dark, increased-contrast, and opaque fallbacks preserve semantics;
- Plan graph, tree, raw text, and metrics identify their stage and provenance;
- browser/mock evidence is visibly marked and never presented as native
  inspection.

## Patterns to reject now

- A freeform infinite canvas as the default workspace.
- One universal storage tree that embeds providers, catalogs, tables, files,
  physical layout, and plans as if every edge meant containment.
- A tab for every navigation destination or plan representation.
- Glass or blur behind dense data tables, code, raw plans, or graph labels.
- Arbitrary adapter CSS, scripts, toolbar placement, or layout mutation under
  the name of theming.
- Automatic cross-pane synchronization without visible scope and identity.
- A plan graph that invents stable nodes, comparable costs, lineage, or
  “bottlenecks” the execution adapter did not provide.
- Persisted workspaces, layouts, or comparison sessions in the demos; those
  need their own product and security decision.

