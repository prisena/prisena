# Existing UI library options for the Prisena workbench

Status: superseded research snapshot, 2026-07-30. This note records the earlier
survey and no longer describes the implemented dependency choice.

Update: the later
[VS Code workbench and Tab reuse study](vscode-workbench-tab-reuse.md)
re-evaluates Dockview after the reducer became the explicit owner of Pane-local
Tab order and the two-Pane Split Tree. ADR-0016/ADR-0017 briefly explored
uniform Page Tabs; [ADR-0018](../decisions/0018-bind-tabs-to-files-and-runs.md)
supersedes that identity model with File and immutable Run Tabs while retaining
the narrower reducer-first `@dnd-kit/react` / `@dnd-kit/dom` adapter. Use the
later study plus ADR-0018 rather than this survey's original Dockview-first
recommendation.

## Original recommendation — superseded

Use a deliberately small stack:

1. **Adopt `dockview-react` behind a Prisena-owned workspace-layout adapter.**
   Enable tab groups, resizing, and in-window docking first. Keep popout windows
   and free-floating panels disabled until Prisena defines a native multi-window
   contract.
2. **Adopt `react-aria-components` incrementally for interactive primitives.**
   Start with menus, popovers, tooltips, selects, dialogs, and the source tree;
   keep Prisena's semantic CSS tokens and appearance provider.
3. **Adopt `@tanstack/react-virtual` only inside the existing bounded evidence
   surfaces.** Replace the duplicated windowing calculations in
   `VirtualTable` and `VirtualLines`; do not add a second table/grid system.
4. **Defer `@xyflow/react` until the backend exposes a structured plan graph.**
   The current logical, physical, and terminal-metrics plan text remains the
   authoritative evidence. A graph must be labeled as a derived view.
5. **Treat native glass as a separate macOS integration spike.** Tauri's built-in
   window effects provide real AppKit materials. `window-vibrancy` 0.8 can apply
   a real `NSGlassEffectView` on macOS 26+, but its transparent-window and
   `macOSPrivateApi` requirements need an explicit security and packaging review.

This Dockview-first recommendation was not adopted. Implemented Tab management
keeps Prisena's reducer and Split Tree as the durable model and uses dnd-kit
only for transient pointer drag mechanics. React Aria, TanStack
Virtual, XYFlow, and `window-vibrancy` remain unevaluated or deferred for their
separate use cases.

## Original decision matrix — superseded

| Area | Candidate and current evidence | Fit for Prisena | Decision |
| --- | --- | --- | --- |
| Dockable workspace | **Dockview React 7.0.4**, MIT. The package was released in July 2026, declares React/React DOM `>=16.8`, and provides tabs, groups, edge groups, resize, drag/drop, floating groups, serialization, and framework bindings. Version 7 added WAI-ARIA states, keyboard navigation/docking, live-region announcements, and separable feature modules. [npm package](https://www.npmjs.com/package/dockview-react), [core concepts](https://dockview.dev/docs/core/overview/), [accessibility](https://dockview.dev/docs/advanced/accessibility/), [v7 release](https://github.com/mathuo/dockview/releases/tag/v7.0.4) | Direct match for multiple source/run tabs and user-arranged comparison panes. CSS-variable themes can map to Prisena tokens rather than impose an IDE skin. Its imperative API and serialized layout must not become the owner of `InspectorData` or evidence. Browser popouts are not automatically a supported Tauri native-window feature. | **Adopt behind an adapter.** Start with dock, split, resize, tabs, keyboard navigation, and serialization of layout IDs only. |
| Dockable workspace | **FlexLayout React 0.10.1**, MIT, published July 2026. It explicitly supports React 18/19, persists a tree-shaped JSON model, and includes splitters, tabsets, borders, popouts, theming, ARIA roles, and keyboard operation. [package manifest](https://raw.githubusercontent.com/caplin/FlexLayout/master/package.json), [official package page](https://www.npmjs.com/package/flexlayout-react) | Strong model-first alternative and a useful fallback if Dockview's API ownership proves awkward. It overlaps almost completely with Dockview, so installing both would create two layout models and two drag systems. | **Fallback, not a second dependency.** Compare in a short spike only if Dockview fails state restoration or accessibility acceptance tests. |
| Split panes only | **Allotment 1.20.5**, MIT. It provides resizable horizontal/vertical panes, snapping, min/max sizes, and CSS-variable styling, but no document tabs or docking model. [official npm package](https://www.npmjs.com/package/allotment) | Appropriate for a fixed three-pane inspector, but Prisena needs tabs that can be moved into comparison groups. Combining Allotment with a separate tabs/drag library recreates a layout manager in application code. | **Do not adopt** if Dockview is selected. |
| Legacy layout manager | **Golden Layout 2.6.0**, MIT. Its npm package was last published about four years ago, and Golden Layout's own v2 documentation recommends FlexLayout for React applications. [official npm package](https://www.npmjs.com/package/golden-layout), [Golden Layout v2 guidance](https://golden-layout.github.io/golden-layout/version-2/) | Framework-neutral and capable, but a worse React-specific choice than either currently maintained Dockview or FlexLayout. | **Reject for new work.** |
| Accessible primitives | **React Aria Components 1.19.0**, Apache-2.0. It is unstyled, has per-component exports, declares React/React DOM 16.8 through 19 compatibility, and supplies behavior, adaptive input handling, accessibility, and internationalization while leaving visual design to the app. [package manifest](https://raw.githubusercontent.com/adobe/react-spectrum/main/packages/react-aria-components/package.json), [official overview](https://www.npmjs.com/package/react-aria-components), [styling model](https://react-spectrum.adobe.com/react-aria/getting-started.html) | Fits the existing semantic-token theme and typed i18n boundary. It can replace hand-built focus/menu/select/tree behavior without importing Adobe Spectrum styling. It does not provide macOS-native controls; it renders accessible DOM inside WKWebView. | **Adopt incrementally.** Do not rewrite static evidence views or use it as another theme system. |
| Accessible primitives | **Base UI 1.6.0**, MIT. It is unstyled, supports React 17+, and provides composable accessible controls. [official overview](https://base-ui.com/react/overview/about), [package manifest](https://raw.githubusercontent.com/mui/base-ui/master/packages/react/package.json), [releases](https://base-ui.com/react/overview/releases) | Credible lighter alternative for popups and controls, but React Aria also covers tree/table-oriented interaction and has an established internationalization layer. Combining both would duplicate focus, overlay, and state conventions. | **Fallback; do not combine with React Aria.** |
| Dense lists/tables | **TanStack Virtual 3.14.x**, MIT. The React adapter explicitly supports React 16.8 through 19 and provides headless fixed, variable, and dynamically measured virtualization without prescribing markup or CSS. [package manifest](https://raw.githubusercontent.com/TanStack/virtual/main/packages/react-virtual/package.json), [official overview](https://tanstack.com/virtual/latest), [virtualizer API](https://tanstack.com/virtual/latest/docs/api/virtualizer) | A narrow replacement for the manual start/end/overscan calculations already duplicated in `src/components/VirtualTable.tsx`. It preserves Prisena's bounded/paged transport and semantic styling. It does **not** supply table semantics, column behavior, or keyboard selection. | **Adopt narrowly in the evidence-list refactor.** Keep the current paging limits and add keyboard/table semantics separately. |
| Full data grid | **AG Grid Community**, MIT; Enterprise features use a commercial EULA. Current versions support React 19 and include sorting, filtering, pagination, ARIA, keyboard navigation, and row/column virtualization. [compatibility](https://www.ag-grid.com/react-data-grid/compatibility/), [Community versus Enterprise](https://www.ag-grid.com/react-data-grid/community-vs-enterprise/) | Much broader than the current read-only, count-bounded evidence tables, and it brings its own theme and data-grid model. It becomes attractive only if Prisena later commits to spreadsheet-like column operations. | **Defer.** Do not add for the current inspection prototype. |
| Plan DAG | **React Flow / `@xyflow/react` 12.11.2**, MIT, published July 2026. It supports React `>=17` and supplies pan/zoom, selection, keyboard interaction, custom nodes/edges, and optimized node rendering. It does not calculate a query-plan layout by itself. [package manifest](https://raw.githubusercontent.com/xyflow/xyflow/main/packages/react/package.json), [official package](https://www.npmjs.com/package/%40xyflow/react), [official site](https://reactflow.dev/) | A good renderer for a read-only, structured plan DAG. Using it to infer nodes from today's presentation text would make the presentation layer invent evidence and create unstable node identity. If required later, `@dagrejs/dagre` is a maintained MIT directed-layout option. [Dagre repository](https://github.com/dagrejs/dagre) | **Defer until a typed `PlanGraph` payload exists.** Keep text and metrics visible alongside any future graph. |
| macOS window material | **Tauri 2 built-in window effects** expose semantic macOS materials including `Sidebar`, `HeaderView`, `UnderWindowBackground`, and `UnderPageBackground`; setting an effect requires a transparent window. [Tauri effect enum](https://docs.rs/tauri/latest/tauri/window/enum.Effect.html), [`Window::set_effects`](https://docs.rs/tauri/latest/tauri/window/struct.Window.html#method.set_effects) | This is a real platform window effect, unlike CSS `backdrop-filter`, but it applies at the native window/view layer; React tabs, buttons, and panels remain HTML. One WebView does not automatically become a hierarchy of native AppKit sidebars and toolbars. | **Use only for restrained structural material** after a native smoke test. Keep evidence surfaces opaque. |
| macOS Liquid Glass | **`window-vibrancy` 0.8.0**, dual Apache-2.0/MIT, released July 2026 by `tauri-apps`. On macOS 26+ it exposes `apply_liquid_glass`, backed by AppKit `NSGlassEffectView`, with radius, tint, opacity, and optional WebView-content reparenting. Its Tauri setup documents a transparent window and `macOSPrivateApi: true`. [crate documentation](https://docs.rs/crate/window-vibrancy/latest), [implementation](https://docs.rs/window-vibrancy/latest/src/window_vibrancy/lib.rs.html#260-280), [Apple `NSGlassEffectView`](https://developer.apple.com/documentation/appkit/nsglasseffectview) | This is real native Liquid Glass, not a CSS imitation. It is still not a native React component library, and wrapping/reparenting the WKWebView is a cross-stack lifecycle decision. Apple recommends using glass for top-level controls and warns that making content such as a table glass muddies hierarchy. [Apple guidance](https://developer.apple.com/videos/play/wwdc2025/219/) | **Prototype behind a macOS/version guard; do not make it a base dependency yet.** Require security, packaging, resize, focus, light/dark, Reduce Transparency, and minimum-window QA. |

## Original landing points — not adopted

### 1. Keep business state outside Dockview

`src/App.tsx` should continue to own `InspectorData`, `InspectorUiState`, and
`InspectorActions`. Add one presentation module, for example
`src/workspace/WorkspaceLayout.tsx`, that owns only:

- Dockview's API reference;
- panel/group IDs and active layout selection;
- serialization and restoration of layout topology; and
- mapping a registered panel kind to an existing Prisena component.

The serialized layout may contain stable IDs such as `source:<revision>` and
`run:<runId>`, but not paths, query results, Arrow summaries, plans, or other
inspection evidence. Restoring a layout must resolve those IDs through
Prisena-owned session state. This keeps Dockview replaceable and prevents its
JSON format from becoming a persistence/domain contract.

For the first integration, map existing presentation regions rather than
redesigning them:

| Dockview region | Existing Prisena content |
| --- | --- |
| fixed/edge navigation group | `SideNavigator` and source summary |
| central document groups | `SectionView`, one stable tab per source or Run |
| trailing inspector group | `DetailInspector` |
| bottom group | `QueryEditor` and plan/result evidence |

Initial behavior should permit tab reorder, split left/right/top/bottom, pane
resize, and maximize/restore. Disable popout windows and avoid free-floating
groups in the first version; those add window/focus semantics without helping
the core compare workflow.

### 2. Let Prisena own the visual language

Map Dockview variables such as background, tab, sash, focus, and drag-target
colors onto the tokens already controlled by `src/theme/index.tsx`. Do not ship
a Dockview theme as the product theme. React Aria components should likewise
receive Prisena classes and state selectors. The result should be a restrained
macOS workbench with one structural material layer, not nested translucent
cards.

React Aria is most useful first in `AppearanceMenu`, toolbar menus/tooltips,
the future hierarchical source navigator, and modal confirmation/error detail.
Plain text, plan evidence, and non-interactive table cells should stay plain
semantic HTML.

### 3. Replace virtualization mechanics without changing evidence contracts

Refactor `VirtualTable` and `VirtualLines` to share a thin wrapper around
`useVirtualizer`. Preserve the backend page sizes, the WebView's 500-row and
64-batch limits, the 4,096-character cell limit, and current horizontal scroll
behavior. TanStack Virtual determines which already-bounded rows mount; it is
not permission to transfer an unbounded dataset.

### 4. Gate the graph and native-material experiments

Before XYFlow, define a backend/frontend contract with stable node IDs, typed
operator kind, child edges, source evidence references, and explicit
“unavailable” states. The graph should be non-editable by default and always
offer the exact plan text and terminal metrics used to derive it.

Before native Liquid Glass, run a separate Tauri spike on a disposable branch.
Compare the built-in semantic window effect with `window-vibrancy` 0.8 on
macOS 26 and 27. Reject the experiment if it requires broadening capabilities,
breaks WebView focus/drag/resize, or cannot honor system accessibility settings.

## Historical acceptance test for choosing Dockview over FlexLayout

A one-screen spike is enough to make the final choice. It should prove all of
the following in both 1440×920 and 1080×700, light and dark:

- three source/run tabs can be reordered and two can be docked side by side;
- keyboard users can reach tabs, switch groups, dock, close, and restore focus;
- the layout round-trips without serializing evidence or losing React state;
- a 100-row metadata page and the plan text remain smooth while resizing;
- the existing semantic theme tokens style every tab, sash, focus ring, and
  drop target; and
- the native app opens files and runs a query with no change to command,
  evidence, paging, or read-only SQL contracts.

If Dockview fails any non-style criterion and FlexLayout passes the same test,
use FlexLayout instead. Do not maintain both.
