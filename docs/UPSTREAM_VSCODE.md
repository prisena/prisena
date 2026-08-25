# VS Code 1.132 upstream reuse manifest

This manifest records the bounded Code-OSS material used to implement
[ADR-0032](decisions/0032-reuse-bounded-code-oss-visual-primitives.md) and the
Breadcrumb refinement in
[ADR-0035](decisions/0035-refine-tool-regions-and-active-context-projections.md). The
canonical reference is Code-OSS `1.132.0`, distribution revision
`b2ef7d83248f73d41b551318c4a079e0e3546c1c`, licensed under MIT. Local checkout
locations are intentionally not part of the repository contract.

"Adapted" means that selected values or small presentation rules were manually
translated into Prisena-owned tokens/selectors. It never means that the whole
upstream file or its runtime architecture is vendored.

## Active inputs

| Upstream input | SHA-256 | Prisena seam | Relationship |
| --- | --- | --- | --- |
| [`extensions/theme-defaults/themes/2026-light.json`](https://github.com/microsoft/vscode/blob/1.132.0/extensions/theme-defaults/themes/2026-light.json) | `0d56ba50cd96c930a66b077bef76b891e5b342b85671301a26833241a2d76240` | role tokens in `src/styles.css` | Selected neutral surface, border, hover, selection, Command Center, and focus values adapted; no parser copied |
| [`extensions/theme-defaults/themes/2026-dark.json`](https://github.com/microsoft/vscode/blob/1.132.0/extensions/theme-defaults/themes/2026-dark.json) | `9e6c0360f08bba15516626ed7938e114689cba598fd4b319c12e061740a5e764` | role tokens in `src/styles.css` | Same bounded mapping as Light |
| [`src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/titlebar/media/titlebarpart.css) | `8ffe6921a1c36709db7ed7f5eb705782f55e90acdc780c7722030b0f9e6d6fc5` | `AppChrome` and Command Center CSS | Left/center/right proportions, 22px trigger, `38vw`/600px upper bound, ellipsis, and drag/no-drag are adapted; selector tree is not copied |
| [`src/vs/platform/quickinput/browser/media/quickInput.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/platform/quickinput/browser/media/quickInput.css) | `2ac8d90f74676285c8aa8ec0b7efb97a61479130889699f5a0be76d0e70b7d08` | bounded Quick Access/structure-picker CSS | Overlay width, viewport positioning, compact header, and open/close motion are reference rules only; Quick Input services are not imported |
| [`src/vs/base/browser/ui/list/list.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/base/browser/ui/list/list.css) | `7221839be4fa74bd8a1f2f0511a7d73affda39ab9a8994fe70e927ce5255cb8e` | Explorer and picker row CSS | Neutral hover/selection/focus and ellipsis rules are adapted; List widget implementation is excluded |
| [`src/vs/base/browser/ui/tree/media/tree.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/base/browser/ui/tree/media/tree.css) | `1c39fca16b94a9ab9745e2cafe59a62b395ec87ef611e655e486bc07f9af880d` | Explorer and Tab Outline CSS, settings section headings | Twistie/indent-guide geometry is adapted, and the sticky-row relationship — a stuck heading paints the surface so rows never show through — is reproduced with CSS `position: sticky`; the Tree widget and its sticky-scroll controller are excluded |
| [`src/vs/workbench/browser/parts/editor/media/modalEditorPart.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/media/modalEditorPart.css) | `db90e6479ab1c14b8377915b33685cee7f3bc7ca3a6f1d64d1a5e687dc9d6dc5` | settings modal block and window chrome in `src/styles/settings.css` | The fixed full-viewport block with its 50% black scrim, the 8px radius with 1px border and clipped overflow, and the 32px header at `0 8px 0 10px` with a 12px/500 title and 4px action gap are adapted; the sidebar, navigation cluster, and compact-header variant are excluded |
| [`src/vs/workbench/browser/parts/editor/modalEditorPart.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/modalEditorPart.ts) | `b2818f5b35f7a59a87fd19a9d037008605ddbd0a2d8e870b9701ea08065c29b4` | settings window geometry | The default 80%-of-container size clamped to 1400x900 and floored at 400x300, both-axis centring, the 16px maximized gutter, and double-clicking the header to toggle maximize are adapted as CSS and one boolean; the resizable element, sashes, drag-positioning, sidebar clamping, and editor-part services are excluded |
| [`src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css) | `12f1931b831e4f8264ec27474a62cf164d34cebc07b5d852d750c203b0c70b67` | `src/styles/settings.css` | The 1400px centered column, the 11px/3px header offsets, the search container that positions its count and filter widgets against the field's inner right edge, the 24px content inset applied before each row's own 12/14/18px padding, 1.4 line-height rows, 22px TOC rows at full foreground under 0.9 opacity whose selected state is weight alone rather than a resting box, search-only TOC counts, the 6px/2px modified gutter bar at left 5px and top 15px, the −1px description offset and 9px control gap, the italic soft-filled indicator badge at `0 4px 2px` and 4px radius, the boolean row whose 18px checkbox heads its own description line with a 9px gap instead of a captioned value row, and 200/320px control widths are adapted. The group-title ramp is adapted at its 26px first step, the shape upstream's "Commonly Used" has: a top-level group whose rows sit directly beneath it. The ObjectTree, renderers, suggest input, scope tabs, and selector tree are excluded |
| [`src/vs/workbench/browser/parts/editor/media/breadcrumbscontrol.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/media/breadcrumbscontrol.css) | `c0dfef5c1e7c713392aa3bfd37e13b4c0b310bde89fcb2284d73cadbb1d967` | Structural Breadcrumb row in `PaneNavigation` | The 22px Workbench row and local focus/selection composition are adapted; editor services and selector tree are excluded |
| [`src/vs/base/browser/ui/breadcrumbs/breadcrumbsWidget.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/base/browser/ui/breadcrumbs/breadcrumbsWidget.css) | `d5c468a0862b32d45c4f2e49059efa0bb018385a81503bb1434c78afd359dfe9` | Structural Breadcrumb items in `PaneNavigation` | Icon/chevron slots, truncation, final-separator suppression, and underline state are adapted; the Breadcrumbs widget is excluded |
| [`src/vs/workbench/browser/parts/editor/media/editortitlecontrol.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/media/editortitlecontrol.css) | `02277134b1fd67fb22381c3d67c0131736b67693c3c87dca37ea84f40aa5aff8` | Editor Tab/Breadcrumb stack in `PaneNavigation` | The compact title-control stack relationship is reference geometry only; editor title controls are excluded |
| [`src/vs/workbench/contrib/styleOverrides/browser/media/tabs.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/styleOverrides/browser/media/tabs.css) | `eb9bc8867ac154c29eabec10310fc1ec2a6f0e066c5f4d830c669d2ebb262707` | Editor Tab CSS in `PaneNavigation` | The 32px strip, 24px pill, 4px radius/gap, 13px semibold label, and neutral 16%/22% active plus 6%/8% hover fills are adapted; Editor Tabs runtime is excluded |
| [`src/vs/workbench/contrib/styleOverrides/browser/media/paneHeaders.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/styleOverrides/browser/media/paneHeaders.css) | `1d42bef81947d3bf725986a3be127ba4c583e282a547efffd8a6e9c4f8322f79` | `WorkbenchDockHost` Tool View headers | The 28px header, 4px radius, inset separator, rest surface, and hover treatment are adapted; PaneView is excluded |
| [`src/vs/workbench/contrib/styleOverrides/browser/media/fontRamp.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/styleOverrides/browser/media/fontRamp.css) | `c91c953e89a2cb25ccbf3e7e5100965c29eddfd0bac9f83fd493517ef36f1b8c` | Workbench typography tokens and Tab/Tool headers | The 13px Body 1, 12px Label 1, 11px secondary, and 600 section/Tab weights are adapted; global selector tree is excluded |
| [`src/vs/workbench/browser/actions/layoutActions.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/actions/layoutActions.ts) | `877d97b6683ff5e5de4f6f0a7d41ebc5790b528d4a6edfd6169c928a5da248f0` | `WorkbenchLayoutControls` | The bounded Visibility and four-option normal Panel Alignment grouping is adapted; Quick Input, command registration, Context Keys, Modes, and unsupported options are excluded. ADR-0046 deliberately excludes the upstream Center-only top/bottom maximize precondition |
| [`src/vs/workbench/browser/layout.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/layout.ts) | `2cf445558bc3f88bf924d904d5f1ef725449e5c26ca19dd65fad47149baad32a` | `panel.align` transition and `WorkbenchDockHost` grid adapter | The normal Left/Center/Right/Justify Sidebar relationships and side-to-bottom behavior are adapted; the Workbench Grid service is excluded. ADR-0046's all-Alignment, full-content Bottom Panel maximize is a deliberate Prisena rule and does not reuse Code-OSS's Center-only gate |
| [`src/vs/workbench/services/layout/browser/layoutService.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/services/layout/browser/layoutService.ts) | `432570281a090c7fd84b8c1fa3de9a72a5fd057eedd8d453772ebf96c6e7d60f` | `WorkbenchPanelAlignment` | The closed four-value vocabulary is adapted; no Workbench layout service is imported |
| [`src/vs/workbench/services/layout/test/browser/layoutService.test.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/services/layout/test/browser/layoutService.test.ts) | `250b8913c517ff3b815c1583c13176b1298c5765bc7fc899fd2123a845babfe9` | pure layout and Browser geometry tests | The asserted Sidebar sibling/full-height relationships are translated into Prisena's named-grid acceptance contract; no upstream tests are copied |
| [`src/vs/workbench/services/editor/common/editorGroupsService.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/services/editor/common/editorGroupsService.ts) | `62331c095c0b293139b6ca154521fcfa41061d17231f640473018d049522d5bb` | `WorkspaceSplitDirection` in `src/types.ts` | The closed up/down/left/right direction grammar is adapted; no Editor Groups service is imported |
| [`src/vs/workbench/browser/parts/editor/editorDropTarget.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/editorDropTarget.ts) | `5a66621a3bdbac74c8f18ec67bf130cf4240bf38333f54b5d36f8a00a23a4665` | `WorkspaceTabDnd` and Pane split-target CSS | Ten-percent edge intent, half-Pane preview, and sole-Tab self-split rejection are adapted; transfer and Editor Part implementations are excluded |
| [`src/vs/workbench/browser/parts/editor/media/editordroptarget.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/media/editordroptarget.css) | `efcd93f378da2ac0276719cac724e99ce6b3c7cc492fd591ba48cb245a304f30` | Pane split-target CSS | Pointer-transparent indicator and short geometry transition are adapted into Prisena selectors; the upstream selector tree is not copied |

## Packaged dependency

| Package artifact | SHA-256 | Prisena seam | License |
| --- | --- | --- | --- |
| `@vscode/codicons@0.0.46-28/dist/codicon.css` | `778787601032d7a7e5b570b99dd0ff854ab9ff4b7e228983fb04649d2bd0e6b7` | `src/main.tsx` import plus `WorkbenchIcon` adapter | Package code notice: MIT; icon font/artwork: CC BY 4.0 |
| `@vscode/codicons@0.0.46-28/dist/codicon.ttf` | `edea3ecb23ff950de753d47676a6b758a7dfa6bdbc9d201dfc57d9946174cf7d` | emitted by Vite through the CSS import | CC BY 4.0 |

The exact package version is pinned in `package.json` and `bun.lock`.
[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) carries the attribution.

## Explicit exclusions

Prisena does not vendor or import Code-OSS Workbench TypeScript, internal
dependency injection, context-key/menu/theme/keybinding services, Quick Input,
Editor Group implementations, internal editor code, List/Tree/Table/SplitView components,
generated Codicon registries, Microsoft product logos, or Seti icons. Existing
React semantics, reducer actions, typed Routes, native pickers, i18n, and ARIA
remain authoritative.

## Upgrade procedure

1. Pin a new upstream tag/revision and recompute every active SHA-256.
2. Diff only the named inputs; do not copy new transitive UI modules to make a
   changed selector compile.
3. Review licenses and update the focused third-party notice.
4. Update local adapters and semantic tokens, preserving Prisena evidence and
   ownership boundaries.
5. Run the full frontend build/tests and the native light/dark/system visual and
   keyboard acceptance matrix before changing the pinned version.
