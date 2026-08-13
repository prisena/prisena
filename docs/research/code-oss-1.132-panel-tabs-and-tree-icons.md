# Code-OSS 1.132 Modern UI Panel tabs and tree icons

- **Status:** implementation guidance for the Browser comments of 2026-08-09
- **Snapshot inspected:** read-only local Code-OSS tree at
  `/Users/xunixhuang/Source/github_project/vscode-1.132.0`; its
  `package.json` identifies `code-oss-dev` `1.132.0` and distro
  `b2ef7d83248f73d41b551318c4a079e0e3546c1c`
- **Source policy:** local upstream source plus Microsoft/VS Code first-party
  documentation only

## Recommendation summary

1. Make the Bottom Panel chrome one Modern UI 32 px title row: `Evidence | Results` on
   the left, active-View actions and overflow after the tabs, then
   `Maximize/Restore | Close` at the far right. Remove the second chrome row
   that merely repeats `Evidence` or `Results`; content may start immediately
   below the tab strip.
2. Register each Editor/Pane command in one action owner. A Tab-local action is
   limited to that Tab's lifecycle, such as Close. `Open Latest to Right` is a
   Pane/Editor-group action and should appear once in the trailing group
   toolbar or its overflow, never once beside the Tab and again beside the
   group.
3. Give every Explorer and Outline row an icon selected by stable node kind,
   not by nesting depth or label parsing. Give node *categories* adaptive
   colors, but keep selection, focus, error, warning, success, evidence, and
   coverage colors separate. Color must supplement the icon and label, not be
   the only distinction.

This matches the official description of the Panel's upper-right maximize
control and movable position, and of view/panel toolbars living at the top
right. [VS Code Custom Layout](https://code.visualstudio.com/docs/configure/custom-layout#_panel)

### Mapping to the six Browser comments

| Comment | Recommended change | Boundary |
| --- | --- | --- |
| 1. Bottom Panel has two title layers | Keep only the 32 px Modern UI composite-tab/action strip; suppress the active Tool View's repeated `Evidence`/`Results` frame header in this tabbed region | A real content heading is still allowed when it names evidence or scope rather than the selected tab |
| 2. Two editor buttons look duplicated | Keep one visible refresh action and one visible Pane split/move action; place `Open Latest to Right` in `…` (or an accessible alternative command) | One command ID has one action owner and one projection |
| 3. Outline needs icons and colors | Add an explicit typed icon/tone to every address node; map type to a Codicon/local format glyph and a small semantic palette | Indentation/disclosure conveys depth; hue does not encode depth |
| 4. Explorer needs the same treatment | Map typed Root/folder/Parquet/Paimon entries through one resource-icon adapter used consistently across Explorer, Tabs, breadcrumbs, and cards | Do not copy Seti assets just to obtain its colors |
| 5. Results needs clearer provenance | Put one compact provenance line in the Tool content: result mode (`Current data` or successful `Run`), target, Run ID when applicable, Revision, and route/scope | This is content metadata, not a second tab/title row; do not invent timestamps or evidence |
| 6. Panel needs full-screen and close | Add `Maximize/Restore` followed by `Close/Hide` at the far right of the same strip; restore the previous requested size | Closing hides the Tool region and retains its Tool placement/evidence |

## 1. Bottom Panel is one title strip

### Upstream structure

Core `PanelPart` opts into a title and `MenuId.PanelTitle`, always shows its
composite bar, and places that bar at `CompositeBarPosition.TITLE`:

- `src/vs/workbench/browser/parts/panel/panelPart.ts` — `PanelPart`, constructor
  lines 36–119; `shouldShowCompositeBar` and `getCompositeBarPosition`, lines
  214–220. [Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/panel/panelPart.ts)
- `src/vs/workbench/browser/parts/compositePart.ts` — `createTitleArea`, lines
  405–435, creates one `.composite.title` with `.title-label` and
  `.title-actions`; `collectCompositeActions`, lines 347–363, puts the active
  composite's primary and secondary actions into that toolbar.
  [Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/compositePart.ts)
- `src/vs/workbench/browser/parts/paneCompositePart.ts` —
  `AbstractPaneCompositePart.createTitleArea`, lines 335–369, appends the
  `.global-actions` toolbar to the same title element; `updateCompositeBar`,
  lines 385–446, prepends `.composite-bar-container` into that same element.
  [Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/paneCompositePart.ts)

The effective structure is therefore:

```text
.composite.title
├─ .composite-bar-container   Evidence | Results
├─ .title-label               hidden while the composite bar is present
├─ .title-actions             active Evidence/Results View actions + overflow
└─ .global-actions            Maximize/Restore | Close
.content
```

The base CSS makes this a single 35 px flex row and explicitly hides the
otherwise duplicated title label when a composite bar is present. In the 1.132
Modern UI `.style-override` used as Prisena's reference, that same row is
reduced to **32 px**; the layout code switches to the matching 32 px constant:

- `src/vs/workbench/browser/media/part.css` — `.part > .title`, lines 25–48.
  [Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/media/part.css)
- `src/vs/workbench/browser/parts/media/paneCompositePart.css` — hidden
  `.title-label`, lines 27–29; flex composite bar, lines 49–52; 35 px icon row
  and 11 px label treatment, lines 68–87.
  [Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/media/paneCompositePart.css)
- `src/vs/workbench/browser/part.ts` — base `TITLE_HEIGHT = 35`, Modern UI
  `TITLE_HEIGHT_STYLE_OVERRIDE = 32`, and the `.style-override` layout branch,
  lines 219–239.
  [Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/part.ts)
- `src/vs/workbench/contrib/styleOverrides/browser/media/padding.css` —
  `.style-override.monaco-workbench .part > .title { height: 32px; }`, lines
  47–65.
  [Upstream CSS](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/styleOverrides/browser/media/padding.css)
- `src/vs/workbench/contrib/styleOverrides/browser/media/tabs.css` — Modern UI
  pane tabs use normal-case body text, a semibold label, rounded active/hover
  surfaces, and a 24 px label line inside that 32 px title row, lines 349–382
  and 620–624.
  [Upstream CSS](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/styleOverrides/browser/media/tabs.css)

Thus a second line that says only `Evidence …` or `Results …` is not the
upstream Panel pattern. Keep a content header only when it contributes real
provenance or scope, not to restate which tab is selected.

### Maximize/Restore and Close

`src/vs/workbench/browser/parts/panel/panelActions.ts` registers themeable
`panel-maximize` and `panel-close` icons, then adds exactly two global actions
to `MenuId.PanelTitle`:

| Order | Command | State |
| --- | --- | --- |
| 1 | `workbench.action.toggleMaximizedPanel` | `PanelMaximizedContext` changes the tooltip to **Restore Panel** |
| 2 | `workbench.action.togglePanel` | hides the Panel |

See `panelActions.ts` lines 25–26, 74–82, and 275–318.
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/panel/panelActions.ts)

Maximization is stateful rather than a CSS-only enlargement:
`WorkbenchLayout.toggleMaximizedPanel` saves the previous width/height, hides
the Editor, then restores both Editor visibility and the saved dimension on
the next toggle (`src/vs/workbench/browser/layout.ts`, lines 2226–2257).
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/layout.ts)
For top/bottom Panels, core Code-OSS enables maximization only with center
alignment; left/right Panels are supported. The orientation-specific CSS also
rotates maximize/restore glyphs for left, right, and top positions
(`src/vs/workbench/browser/parts/panel/media/panelpart.css`, lines 78–100).
[Upstream CSS](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/panel/media/panelpart.css)

**Prisena mapping:** put `More | Maximize/Restore | Close` in the same Dock
header as the two tabs and preserve the requested normal Panel size through
Maximize/Restore. [ADR-0046](../decisions/0046-let-the-bottom-panel-use-the-viewport.md)
deliberately does not adopt the upstream Center-only gate: a bottom-positioned
Panel may maximize from Left, Center, Right, or Justify and temporarily replaces
the complete Workbench content surface while preserving requested peer-region
state. Close still dispatches the existing region-visibility intent; it must
not remove Evidence/Results or their evidence. The Center-only statement above
remains the pinned Code-OSS fact, not a description of Prisena's local rule.

## 2. Editor action ownership prevents duplicates

The multi-tab editor creates one `.tabs-and-actions-container`: a scrollable
`.tabs-container`, followed once by the group `.editor-actions` toolbar
(`src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts`, lines
182–223). Each individual `.tab` has a separate `.tab-actions` container, but
`redrawTab` populates it with only Unpin or Close, lines 895–946 and 1613–1646.
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/multiEditorTabsControl.ts)

Group actions are obtained once from `MenuId.EditorTitle` and split into
primary inline actions and secondary overflow actions. Layout actions have the
separate `MenuId.EditorTitleLayout` cluster and are shown only when non-empty;
the separator is shown only when both adjacent clusters have content
(`src/vs/workbench/browser/parts/editor/editorTabsControl.ts`, lines 192–210,
257–318, and 337–380).
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/editorTabsControl.ts)

The registration syntax reinforces that ownership. `appendEditorToolItem`
creates one primary `MenuId.EditorTitle` item, optionally gives it one `alt`
command, and uses mutually exclusive context-key expressions for the horizontal
and vertical split variants. In the 1.132 Sessions window, the same Split
command is deliberately moved from the `navigation` primary toolbar group to
the `4_split` overflow group rather than being rendered a second time
(`src/vs/workbench/browser/parts/editor/editor.contribution.ts`, lines
440–522).
[Upstream registration](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/editor/editor.contribution.ts)

Code-OSS also makes the Window title bar and Tab bar mutually exclusive owners
of Editor actions. `editorTabsControl.ts:192–194` enables Tab-bar actions only
for the default location with visible tabs; `titlebarPart.ts:887–893` enables
Window-title actions for an explicit title-bar location, or the default only
when tabs are hidden. The setting text says the same thing
(`src/vs/workbench/browser/workbench.contribution.ts`, lines 73–83).
[Title-bar source](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/parts/titlebar/titlebarPart.ts),
[setting source](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/browser/workbench.contribution.ts)

The 1.132 Sessions UI is even more explicit: `EditorTitleMenuBridgeContribution`
copies only extension-contributed items into its specialized title menu and
does not copy core actions (`src/vs/sessions/contrib/editor/browser/editor.contribution.ts`,
lines 459–504); its test asserts a core action is absent
(`src/vs/sessions/test/browser/editorTitleMenuBridge.test.ts`, lines 39–58).
[Bridge source](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/sessions/contrib/editor/browser/editor.contribution.ts),
[bridge test](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/sessions/test/browser/editorTitleMenuBridge.test.ts)

**Prisena mapping:** assign an action identity and one owner:

| Action | Owner | Placement |
| --- | --- | --- |
| Close current File/Run Tab | Tab | the Tab's own close affordance |
| Open Latest Revision | active File Tab/Pane | once in the Pane's trailing toolbar |
| Open Latest to Right | Pane/Editor group | `…` secondary action (or an `alt` gesture), with its full accessible label |
| Split/move whole group | Pane/Editor group | the sole visible split/move action in the trailing layout cluster |

Render from one projected action list keyed by command ID. Do not independently
render the same command from Tab metadata and Pane metadata. Keeping Open Latest
to Right in `…` leaves one visible split glyph for the true Pane split/move
operation and directly addresses the two identical-looking buttons in Browser
Comment 2. The secondary command must remain keyboard accessible and must not
depend on pointer-only Alt discovery.

## 3. Explorer and Outline icon/color conventions

### Explorer: resource kind first, icon theme second

Code-OSS Explorer does not hard-code one Codicon or color for every extension.
`FilesRenderer.renderStat` passes a typed `FileKind.ROOT_FOLDER`,
`FileKind.FOLDER`, or `FileKind.FILE` plus the resource to `ResourceLabel`; the
active File Icon Theme then chooses the glyph and color
(`src/vs/workbench/contrib/files/browser/views/explorerViewer.ts`, lines
993–1020). `createFileIconThemableTreeContainerScope` responds to whether the
theme supplies file/folder icons or hides arrows
(`src/vs/workbench/contrib/files/browser/views/explorerView.ts`, lines
1016–1027).
[Explorer renderer](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/files/browser/views/explorerViewer.ts),
[Explorer theme scope](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/files/browser/views/explorerView.ts)

The official File Icon Theme contract has distinct associations for `file`,
`folder`, `folderExpanded`, `rootFolder`, `rootFolderExpanded`, filenames,
extensions, and language IDs, with light and high-contrast overrides.
[File Icon Theme guide](https://code.visualstudio.com/api/extension-guides/file-icon-theme)
The default Seti theme illustrates categorical format color rather than
selection/status color: CSV is green, JSON yellow, SQL uses a pink database
glyph, and unmatched files use a neutral glyph. It has no `parquet` mapping in
this 1.132 snapshot (`extensions/theme-seti/icons/vs-seti-icon-theme.json`,
notably lines 273–335, 1592, and 1901–1947).
[Seti source](https://github.com/microsoft/vscode/blob/1.132.0/extensions/theme-seti/icons/vs-seti-icon-theme.json)

Recommended Prisena Explorer mapping:

| Typed entry | Default icon | Category token | Notes |
| --- | --- | --- | --- |
| authorized Workspace Root | `root-folder` / `root-folder-opened` | `--icon-root` | retain `LOCAL` as text, not the only identifier |
| ordinary directory | `folder` / `folder-opened` | `--icon-folder` | disclosure chevron remains a separate control |
| `.parquet` / `.pq` candidate | Prisena `parquet` glyph, `file-binary` fallback | `--icon-parquet` | Codicons has no Parquet brand glyph |
| Paimon table candidate | Prisena `paimon` glyph, `database` or `table` fallback | `--icon-paimon` | retain `PAIMON` as text; table activation and disclosure stay separate |

Use the same icon mapping in Explorer rows, editor Tabs, breadcrumb items, and
source cards so format identity does not change by region. Open/active state
should still be conveyed by row selection and the existing open marker, not by
changing the format color.

### Outline: typed node kind maps to Codicon and semantic color token

The upstream Outline renderer adds a `codicon-colored` class and calls
`SymbolKinds.toIcon(element.symbol.kind)` for every symbol row when icons are
enabled (`src/vs/workbench/contrib/codeEditor/browser/outline/documentSymbolsTree.ts`,
`DocumentSymbolRenderer`, lines 191–235). `SymbolKinds` is an explicit mapping
from each `SymbolKind` to a Codicon, not a string-name heuristic
(`src/vs/editor/common/languages.ts`, lines 1670–1708).
[Outline renderer](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/codeEditor/browser/outline/documentSymbolsTree.ts),
[symbol mapping](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/editor/common/languages.ts)

Colors are separately themeable through `symbolIcon.*Foreground`. Code-OSS
uses a deliberately small palette: classes/enums/events are orange,
constructors/functions/methods purple, enum members/fields/interfaces/variables
blue, and many other kinds inherit the normal foreground. It does **not** assign
a new arbitrary hue for every depth (`src/vs/editor/contrib/symbolIcons/browser/symbolIcons.ts`,
lines 10–124, with selectors in adjacent `symbolIcons.css`).
[color registry](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/editor/contrib/symbolIcons/browser/symbolIcons.ts),
[color selectors](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/editor/contrib/symbolIcons/browser/symbolIcons.css)
Icons are on by default, while problem colors and badges are independent
settings (`src/vs/workbench/contrib/outline/browser/outline.contribution.ts`,
lines 24–80).
[Outline contribution](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/outline/browser/outline.contribution.ts)

Recommended projection for Prisena's existing `InspectionOutlineRow` kinds:

| Outline address kind | Default icon | Category token |
| --- | --- | --- |
| Parquet target / Paimon target | local `parquet` / `paimon` | `--icon-target` |
| Snapshot | `git-commit` | `--icon-snapshot` |
| Schema | `symbol-struct` | `--icon-schema` |
| Schema field | `symbol-field` | `--icon-field` |
| Row Groups collection / Row Group | `table` | `--icon-row-group` |
| Column Chunks collection / Column Chunk | `symbol-field` | `--icon-column-chunk` |
| Pages range / Page | `file-binary` | `--icon-page` |
| Manifests collection / Manifest | `list-unordered` | `--icon-manifest` |
| Paimon data file | `file-binary` | `--icon-data-file` |
| Query | `search` | `--icon-query` |
| Run / Summary / Plans / Results / Arrow | `run` / `list-tree` / `graph` / `table` / `symbol-array` | `--icon-run`, `--icon-plan`, `--icon-results`, `--icon-arrow` |
| bounded range or loading placeholder | `list-tree` / `loading` | inherited subdued foreground |

Make `nodeKind` (or an already resolved presentation `icon` and `tone`) an
explicit field of the Outline projection. Do not infer it in the React row from
IDs such as `row-group:` or from localized labels. Use adaptive light, dark,
and high-contrast token values. Keep error/warning badges and current selection
authoritative; categorical icon color must never look like success or warning
state, and selected rows must remain identifiable without color.

The shared `WorkbenchIcon` adapter is the right seam. Code-OSS itself says
product code should register UI-specific icons and use Codicons only as the
themeable defaults (`src/vs/base/common/codicons.ts`, lines 55–60).
[Upstream guidance](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/base/common/codicons.ts)

## License and product boundary

- Code-OSS source is MIT-licensed. If Prisena copies a substantial source or
  CSS portion, retain the Microsoft copyright and MIT permission notice; a
  behavioral reimplementation with Prisena-owned markup, state, and CSS is the
  cleaner boundary. [Code-OSS LICENSE](https://github.com/microsoft/vscode/blob/1.132.0/LICENSE.txt)
- The VS Code distribution is not the same licensing object as the Code-OSS
  repository; do not copy Microsoft-distribution assets or imply that Prisena
  is a Microsoft/VS Code product. [Microsoft's repository/distribution distinction](https://github.com/microsoft/vscode/wiki/Differences-between-the-repository-and-Visual-Studio-Code)
- Prisena's pinned `@vscode/codicons@0.0.46-28` package declares the icon
  font/assets under CC BY 4.0 and accompanying code under MIT (`LICENSE` and
  `LICENSE-CODE`). Preserve its attribution/license notices when distributing
  the glyphs, and indicate modifications if glyphs are changed. The exact
  copied artifact hashes and local usage seam are already recorded in
  `docs/UPSTREAM_VSCODE.md`, with distribution notices in
  `THIRD_PARTY_NOTICES.md`.
  [Codicons repository and legal notices](https://github.com/microsoft/vscode-codicons)
- Do not copy the Seti WOFF/JSON merely to get its colors. The local
  `extensions/theme-seti/ThirdPartyNotices.txt` identifies Seti UI material and
  its MIT notice. The useful idea here is the typed file-association model;
  Prisena can keep its existing Codicons dependency plus local Parquet/Paimon
  glyphs and semantic tokens.

This is an engineering license boundary, not legal advice.
