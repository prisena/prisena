# Reusing VS Code workbench and Tab behavior in Prisena

Status: historical research snapshot plus graduated dnd-kit adapter, 2026-08-05.
The Preview/Pin and route-as-Page identity models studied below are retained as
design evidence. [ADR-0018](../decisions/0018-bind-tabs-to-files-and-runs.md)
supersedes both with stable File Tabs and immutable successful Run Tabs; it
retains the narrow reducer-first drag adapter.

## Decision summary

Prisena should **learn VS Code's Tab behavior, but not depend on the VS Code
Workbench implementation**.

The recommended path is:

1. Keep Tab identity independent from the renderer. The production Workbench
   binds one File Tab to a revision-bound Inspection Session and one Run Tab to
   an immutable successful Run snapshot. File depth and Query mutate the File
   Tab Route in place; Summary, Plans, Results, and Arrow mutate the Run Tab
   Route in place.
2. Use a small Prisena-owned `WorkspaceTabDnd` adapter around dnd-kit for Tab
   reorder, movement between the two allowed Panes, drag feedback, and pointer
   input. Keep keyboard Tab navigation and reorder reducer-owned until dnd-kit
   keyboard behavior passes the same React and native-WKWebView gates. The
   reducer remains the only owner of final Tab/Pane state.
3. Keep Dockview as a time-boxed comparison spike. It has the most complete
   ready-made IDE interaction, including groups, insertion feedback, docking,
   focus behavior, and announcements, but it also has its own mutable layout
   model. It is acceptable only if a controlled adapter can prevent its user
   mutation, dispatch one reducer action, and reconcile from reducer state.
4. Reuse `@vscode/codicons` for appropriate product icons, subject to its
   license notices. Consider `monaco-editor` later for the SQL editing surface.
   Neither package supplies Workbench Tabs.
5. Use Allotment only if the current resize sash needs replacement. It is
   derived from VS Code's split-view code, but it does not implement Tabs or
   cross-Pane drag and drop.

This revises the broad recommendation in
[the earlier UI-library survey](existing-ui-library-options.md). That survey
was written before the current reducer became the explicit owner of Pane-local
Tab order, activation, and the two-Pane Split Tree. Under the current
invariant, importing a second complete layout model is a larger cost than it
first appeared.

## The state boundary comes before the library

The implemented reducer in
[`src/workbench/inspectorWorkspaceState.ts`](../../src/workbench/inspectorWorkspaceState.ts)
already owns:

- Pane-local Tab order and activation;
- moving an existing Tab within or between Panes;
- creating the second column and contracting an empty Pane;
- the two-visible-Pane limit; and
- the split ratio.

The current `tab/move` and `tab/move-to-new-column` transitions are deliberately
layout-only. They perform no native read and must remain separate from dragging
an Explorer entry, which explicitly creates a fresh Inspection Session. This
is also required by
[ADR-0014](../decisions/0014-use-workspace-roots-and-tab-local-navigation.md).

### Historical Page-model proposal — superseded by ADR-0018

The B prototype introduced a different ownership model: Tabs represented open
Pages, not Sessions. The following proposal records that experiment and is not
the current production contract:

```ts
interface PageTabState {
  id: PageTabId;
  sessionId: string;
  route: InspectionRoute;
  persistence: "preview" | "pinned";
  viewStateKey: string;
}

interface PaneState {
  id: PaneId;
  tabIds: PageTabId[];
  activeTabId: PageTabId | null;
  previewTabId: PageTabId | null;
}
```

The exact public contract needs its own product decision, but the ownership
rules should be explicit:

- one Pane has at most one Preview Page;
- a single-click navigation may replace that Pane's Preview Page;
- double-click, an explicit Pin command, or dragging a Preview Page pins it;
- a Pinned Page is not replaced by later preview navigation;
- two Pages may reference one Inspection Session while retaining independent
  routes and view state;
- closing a Page releases no native Session while another Page still refers to
  it;
- closing the final Page reference releases the native Session according to
  a new two-phase close contract; and
- moving an existing Page between Panes changes no Session, Revision, evidence,
  or native resource identity.

At the time of this study, `App.tsx` closed the native Session before it
dispatched `tab/close`. That ordering could not be carried over once several Pages referenced one
Session. The Page-model decision must define how the reducer first identifies
and removes the final reference, how native release is then requested, and how
a native close failure is represented without resurrecting invalid Page state.

No UI library supplied these rules. Dockview calls the visual unit a panel,
dnd-kit calls it a draggable item, and FlexLayout calls it a tab node; none can
decide when Prisena should reuse a Page, pin it, or close its revision-bound
native Session.

## What can be reused from VS Code

### Use VS Code as the behavioral specification

The public VS Code documentation is a useful interaction specification:

- with VS Code's default Preview setting enabled, a single Explorer click opens
  a reusable Preview Tab;
- the Preview title is italic;
- editing or double-clicking dedicates the Tab;
- Tabs can be reordered and moved between editor groups;
- Pinned Tabs remain before ordinary Tabs and stay visible; and
- editor groups may be resized and accept edge drops.

These behaviors are documented in the official
[VS Code user-interface guide](https://code.visualstudio.com/docs/editing/userinterface)
and [custom-layout guide](https://code.visualstudio.com/docs/configure/custom-layout).
The public `Tab` API also distinguishes active, dirty, pinned, and preview
states, and describes a Tab as the graphical representation rather than the
backing editor itself. That separation remains a useful model for graphical
File/Run Tabs over Prisena Sessions and Run snapshots.
[VS Code Tab API](https://code.visualstudio.com/api/references/vscode-api#Tab)

Prisena should also borrow the semantic theme concepts rather than copy a skin:
`tab.dragAndDropBorder`, `editorGroup.dropBackground`,
`editorGroupHeader.tabsBorder`, and `tab.lastPinnedBorder` describe roles that
can map cleanly to Prisena-owned CSS tokens.
[VS Code theme colors](https://code.visualstudio.com/api/references/theme-color#editor-groups-tabs)

### Do not import the Code-OSS Workbench as a library

The Code-OSS repository is MIT-licensed, but the Workbench is an application
layer, not a versioned embeddable component package. Microsoft's own source
organization describes `vs/workbench` as the host for Monaco, notebooks,
custom editors, Explorer, Status Bar, menus, desktop Electron services, and Web
services. Workbench contributions use an internal mechanism rather than the
stable extension API.
[VS Code source organization](https://github.com/microsoft/vscode/wiki/source-code-organization)

The current `MultiEditorTabsControl` makes the coupling concrete: the file has
2,654 physical lines (2,195 LOC) and is about 105 KiB. It imports VS Code
action bars, resource labels, scrollbars, menus, keybindings, context keys,
theming, editor/group services, host services, path services, touch gestures,
drag-transfer types, and the instantiation service. Copying that class would
amount to maintaining a private Workbench fork, not adding a Tab component.
[VS Code `MultiEditorTabsControl`](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts)

The stable extension API is not an escape hatch. Extensions cannot access or
style the VS Code DOM, and a fully custom extension UI is still implemented as
a Webview using HTML, CSS, and JavaScript. Embedding Prisena as an extension
would therefore replace the product shell without eliminating its UI work.
[Extension capabilities and restrictions](https://code.visualstudio.com/api/extension-capabilities/overview)

### Directly reusable pieces

| Asset | What it supplies | Decision |
| --- | --- | --- |
| [`@vscode/codicons`](https://github.com/microsoft/vscode-codicons) | The official VS Code product-icon font and SVG sprite. | **Reusable.** Prefer the maintained scoped package, retain required license/attribution notices, and do not use Microsoft names or marks in a way that implies sponsorship. |
| [`monaco-editor`](https://github.com/microsoft/monaco-editor) | The versioned standalone code-editor API generated from VS Code sources. Only `monaco.d.ts` is the supported API; other internals are private. | **Useful later for SQL editing**, not for Tabs, Pane layout, Explorer, or Workbench lifecycle. |
| [`@codingame/monaco-vscode-api`](https://github.com/CodinGame/monaco-vscode-api) | Third-party VS Code service overrides around Monaco, extension hosts, virtual filesystems, themes, quick access, and other IDE services. | **Do not use for Tab management.** It is designed for embedding broad VS Code services, can initialize only once, cannot normally unload them, and introduces far more runtime and CSS coupling than Prisena needs. |
| [`@vscode/webview-ui-toolkit`](https://github.com/microsoft/vscode-webview-ui-toolkit) | Former VS Code-styled Web Components for extension Webviews. | **Reject.** Microsoft deprecated it and archived the repository in January 2025. It did not provide editor-group Tabs in any case. |

## Candidate library fit

| Candidate and snapshot | Strength | State-ownership fit | Verdict |
| --- | --- | --- | --- |
| [dnd-kit](https://github.com/clauderic/dnd-kit): new React package 0.5.0, MIT, React 18/19; established `@dnd-kit/core` is 6.3.1. | Modular pointer, touch, pen, and keyboard sensors; sortable/multi-container primitives; collision detection; drag overlays; ARIA attributes and live-region support. | It owns transient drag mechanics and performs temporary optimistic DOM movement. Final order and Pane membership can still be committed by one reducer action, provided the adapter supplies correct `initialIndex`/`index` values and rejects illegal targets. | **Recommended production direction behind a Prisena adapter.** It leaves the VS Code-like Page lifecycle, Tab markup, overflow, and visuals to Prisena. |
| [Dockview React 7.0.4](https://www.npmjs.com/package/dockview-react), MIT, React/React DOM `>=16.8` including React 19. | The most complete ready-made IDE surface: Tabs, groups, reorder, docking, resize, overlays, serialization, custom Tab renderers, touch support, focus management, and v7 accessibility announcements. | All layout mutations normally go through `DockviewApi`; Dockview therefore has its own layout truth. v7 provides `onWillDrop`, `preventDefault`, before/after mutation events, and user/API origins, which make a controlled adapter testable but not automatically correct. | **Time-boxed comparison spike only.** Adopt only if every user mutation can be translated into reducer actions without mirrored durable state or feedback loops. Disable floating, popout, arbitrary groups, and third-Pane drops. |
| [FlexLayout React 0.10.1](https://raw.githubusercontent.com/caplin/FlexLayout/master/package.json), MIT, React/React DOM 18 or 19. | Mature React Tabsets, docking, Pinned Tabs, overflow, splitters, keyboard operation, and accessibility. | Its required mutable `Model` tree duplicates Prisena's Split Tree and Tab order even more explicitly. | **Fallback reference, not a dependency alongside Dockview.** It offers no ownership advantage over Dockview. |
| [Allotment 1.20.5](https://www.npmjs.com/package/allotment), MIT, browser-only React component. Its exact React 19 peer range must be confirmed in the locked install spike. | React split panes derived from VS Code's split-view implementation, with min/max sizes, snapping, sash callbacks, and CSS variables. | Narrow enough to coexist with reducer-owned Pane membership, but it solves only resize. | **Optional sash replacement.** It does not reduce Tab lifecycle or DnD work. |
| [React Aria Components 1.19.0](https://www.npmjs.com/package/react-aria-components), Apache-2.0, compatible with the repository's React 19 line. | Controlled accessible Tab selection and general interaction primitives. Its collection DnD support is aimed primarily at list/tree/table collections. | Good for ARIA/focus primitives, but not an IDE docking engine. Combining its DnD with dnd-kit would create two drag systems. | **Use selectively, not as the Tab-docking implementation.** Keep one DnD engine. |
| Native HTML Drag and Drop: platform API, no package or license addition. | Already used by the current prototype. | Reducer-compatible, but drag images, smooth transforms, touch/pen behavior, keyboard parity, and WKWebView consistency remain application work. | **Replace for production-quality Tab DnD.** It is still useful for external Explorer/file transfers where native drag data is required. |

### dnd-kit version note

dnd-kit is currently transitioning from the established `@dnd-kit/core` and
`@dnd-kit/sortable` packages to the new `@dnd-kit/react` family. The official
migration guide maps the old providers, hooks, sensors, and sortable helpers to
the new API. At this snapshot the new React package is still version `0.5.0`,
although it explicitly supports React 18 and 19.
[Migration guide](https://dndkit.com/react/guides/migration/),
[`@dnd-kit/react` manifest](https://raw.githubusercontent.com/clauderic/dnd-kit/main/packages/react/package.json)

The PoC should use the current package family, pin the exact versions, and keep
all package-specific types inside `WorkspaceTabDnd`. If the pre-1.0 API moves
again, the reducer, Page model, and Tab presentation should not change.

The adapter must also treat dnd-kit's optimistic movement as presentation
only. It should render from projected reducer order after drop, pass stable
indexes on every render, and cancel rather than previewing a third Pane or any
other reducer-invalid destination.

## Proposed adapter boundary

The library should report intent; the reducer should decide the result:

```text
pointer / touch / keyboard gesture
              │
              ▼
       WorkspaceTabDnd
   hit testing + temporary overlay
              │
              ▼
  one typed reducer intent on drop
  reorder | move-pane | create-second-pane
              │
              ▼
     reducer validates invariants
              │
              ▼
    projected Pane/Tab state renders
```

The adapter may own only ephemeral values such as the dragged Tab ID, current
collision target, and overlay geometry. It must not own a persisted Tab array,
active Tab, Pane tree, Session lifetime, route, Run snapshot, or evidence.

The drop contract should be domain-shaped rather than library-shaped, for
example:

```ts
type WorkspaceTabDropIntent =
  | { type: "reorder"; tabId: string; paneId: PaneId; index: number }
  | { type: "move"; tabId: string; paneId: PaneId; index: number }
  | { type: "create-second-pane"; tabId: string; side: "left" | "right" };
```

Reducer validation remains authoritative for the two-Pane limit, empty-Pane
contraction, active Tab selection, close guards, final-reference cleanup, and
stale identities. Existing Tab moves must never call `inspectorApi`.

## Historical Preview/Pin interaction candidates — rejected by ADR-0018

The first production behavior should stay narrower than current VS Code:

- one horizontal Tab row per Pane;
- Pinned Pages before the single Preview Page;
- Preview title in italics and a clear separator from Pinned Pages;
- active Page revealed when overflowed;
- horizontal wheel/trackpad scrolling and an overflow menu;
- stable Tab width while repeatedly closing Tabs, so the close target does not
  jump under the pointer;
- an insertion line between Tabs for reorder;
- a half-Pane overlay only when creating the second Pane;
- no floating groups, popout windows, arbitrary grids, multi-select Tab moves,
  wrapped Tab rows, or more than two visible Panes;
- dragging a Preview Page promotes it to Pinned before it moves;
- Escape cancels without state mutation;
- keyboard drag/drop has parity with pointer drop targets and announces the
  result; and
- focus returns to the moved/active Tab or the next valid Tab after close.

The B prototype's visibly separated Preview slot is a deliberate Prisena
variation. VS Code normally represents Preview status mainly through italic
text and replacement behavior, so the separate slot should remain a product
choice rather than be described as copied VS Code behavior.

## Historical recommended PoCs

### PoC 1: reducer-first dnd-kit path

Build this in the throwaway Tab-management prototype before touching the
production Workbench:

1. Extract a pure Page manager implementing Preview, Pin, close, reorder, and
   two-Pane move transitions.
2. Render variant B from projected Page state.
3. Add dnd-kit in one `WorkspaceTabDnd` module.
4. Support reorder within a Pane, move to the other Pane, and create the second
   Pane from a left/right edge target.
5. Add pointer and keyboard scenarios; keep the prototype scenario toolbar
   outside the simulated product frame.
6. Instrument native-adapter calls and prove that an existing Page move causes
   zero calls.
7. Run the interaction inside the real macOS Tauri WKWebView, not only in the
   Browser Mock.

### PoC 1 result and production graduation

Variant B supplied the first reducer-first spike. ADR-0016 initially graduated
the same narrow drag boundary into the production Workbench; ADR-0018 later
replaced its Page identity model without replacing that boundary:

- `pageTabPrototypeState.ts` owns Page definitions, Preview replacement, Pin
  promotion, close, Pane-local order, cross-Pane movement, the two-Pane limit,
  and empty-Pane contraction as pure transitions;
- production `WorkspaceTabDnd.tsx` is the only dnd-kit-dependent module and
  translates a completed pointer operation into one reducer action;
- pointer tests passed for same-Pane reorder, right-edge Pane creation,
  cross-Pane movement, Preview-to-Pinned promotion, and source-Pane contraction;
- standard Tab arrow navigation remains intact, and
  `Alt+Shift+ArrowLeft/ArrowRight` performs reducer-owned keyboard reorder while
  retaining focus; and
- the production Browser Mock was visually checked at `1440 x 920` and `1080 x 700` in
  light and dark modes. The 42-pixel Tab bar contains a 24-pixel Structural
  Breadcrumb below it in each Pane.

The spike also exposed two integration details that must not be hidden:

1. With `@dnd-kit/react` `0.5.0`, the optimistic Sortable source can remain the
   reported collision target over overlapping Pane and edge targets. The
   adapter therefore resolves the final pointer coordinate against only its
   declared Tab, Pane-content, and new-Pane edge surfaces before dispatch. This
   is transient hit testing, not a second durable layout model.
2. Dynamically disabling edge droppables during an active keyboard drag caused
   React 19 insertion-effect and DOM-removal errors in this spike. That path was
   removed. The prototype configures dnd-kit for pointer input only and keeps
   keyboard reorder explicit and reducer-owned. It does not yet satisfy the
   future screen-reader announcement-parity gate for keyboard docking.
3. The default `PointerSensor` activates immediately when its mouse target is
   the drag handle, which can consume an ordinary Tab click. The adapter
   configures dnd-kit's `Distance` activation constraint at five pixels so a
   click activates while a deliberate movement starts drag. This threshold
   remains a parameter to recheck with trackpads and WKWebView.

The exact `@dnd-kit/react` and `@dnd-kit/dom` `0.5.0` packages are now pinned
production Workbench dependencies behind `WorkspaceTabDnd`. Reducer unit tests
cover in-place File/Run Route changes, immutable Run snapshots,
final-reference cleanup, reorder, and cross-Pane movement. Escape/cancel
coverage, trackpad/touch checks, heavy-view
mount retention, richer screen-reader announcements, and the real Tauri
WKWebView smoke test remain open. A later dependency upgrade should compare a
newer `@dnd-kit/react` release and the established `@dnd-kit/core` 6.x family
against the observed React 19 and collision behaviors above.

### PoC 2: controlled Dockview comparison

Use the same Page fixtures and reducer, but give Dockview only stable Page and
Pane IDs. Intercept drops before Dockview applies them, dispatch the same typed
intent, and reconcile through API-originated mutations. Reject Dockview if any
of the following is true:

- user and reducer state are both durable sources of Tab order;
- restoring a layout requires serializing routes, Sessions, paths, or evidence
  into Dockview JSON;
- preventing third-Pane, floating, or popout drops produces inconsistent
  overlays or focus;
- reducer reconciliation visibly flickers or loses mounted inspection state;
- keyboard docking cannot be restricted to Prisena's valid targets; or
- the adapter is larger or more fragile than the dnd-kit implementation.

The Tauri smoke test should exercise Dockview's default/native strategy and
`dndStrategy: "pointer"` explicitly. Prefer neither until WKWebView Tab reorder,
edge targeting, drag cancellation, scrolling, and focus are verified.

## Acceptance gates

Whichever path wins must pass all of these before production integration:

- reducer tests for File/Run Tab creation, in-place Route changes, immutable Run
  snapshots, reorder, cross-Pane move, empty-Pane contraction, and final Session
  release;
- no native reread or Session recreation when an existing Tab moves;
- Explorer-entry drag remains the explicit fresh-read path;
- at most two visible Panes and no hidden third group in library state;
- mouse, trackpad, keyboard, touch/pen where supported, Escape cancellation,
  visible focus, and screen-reader announcements;
- active-Tab reveal, overflow, insertion feedback, edge-drop feedback, and
  stable close targets;
- no full inspection tree rerender on every pointer move;
- heavy Plan Map, raw evidence, and virtualized tables retain their mounted
  state while a Tab is dragged;
- native Tauri/WKWebView behavior matches the Browser Mock for reorder,
  cross-Pane drop, cancellation, auto-scroll, and focus;
- light, dark, and system appearance at `1440 x 920` and `1080 x 700`; and
- a production bundle and license review with exact dependency versions pinned
  in `bun.lock`.

## Final recommendation

There is useful existing work, but it is not a single "VS Code Tab package."
The best combination for Prisena is:

- **VS Code documentation and Code-OSS source as the behavior/reference model;**
- **Codicons as the directly reusable visual asset;**
- **dnd-kit as the narrow interaction engine;**
- **the Prisena reducer as the sole Tab/Pane/Session authority;** and
- **Dockview as a short comparison spike, not the default architecture.**

The reducer-first dnd-kit adapter derived from variant B now runs in the
production Workbench with File and Run Tabs, while a direct Code-OSS Workbench
dependency remains rejected. The
next acceptance decision is whether this narrow pointer adapter survives the
real Tauri/WKWebView, trackpad, cancel, and announcement-parity gates; Browser
Mock success alone is not native verification.

If Monaco is evaluated separately for Query editing, it should be lazy-loaded
only on the Query route. That spike must include Worker startup, CSP, package
size, model disposal, and native WKWebView checks; Monaco should not be pulled
into the initial Tab-management PoC.
