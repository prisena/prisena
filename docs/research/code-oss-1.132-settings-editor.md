# Code-OSS 1.132 Settings editor: information architecture, interaction, and registration

- **Status:** research for issue #191; input to a later Settings design ticket
- **Snapshot inspected:** read-only local Code-OSS tree at
  `/Users/qiwei.huang/Source/vscode-1.132.0`; its `package.json` identifies
  `code-oss-dev` `1.132.0` and distro
  `b2ef7d83248f73d41b551318c4a079e0e3546c1c`, matching the pinned reference in
  [docs/UPSTREAM_VSCODE.md](../UPSTREAM_VSCODE.md). Byte identity with the
  `1.132.0` tag was verified by hashing: the local
  `styleOverrides/browser/media/tabs.css` reproduces the manifest's recorded
  SHA-256 exactly, and `settingsEditor2.css` was spot-checked against
  `https://raw.githubusercontent.com/microsoft/vscode/1.132.0/...` with an
  identical SHA-256
- **Source policy:** local pinned upstream source only; every claim cites an
  exact path at tag `1.132.0`. Reuse boundaries follow
  [ADR-0032](../decisions/0032-reuse-bounded-code-oss-visual-primitives.md):
  values and geometry may be adapted; List/Tree widgets, services, and runtime
  are excluded

## Recommendation summary

1. Adopt the upstream two-region shape: one header (search input with filter
   chips and result count, then a scope row) above a two-pane body whose left
   pane is a category table of contents and whose right pane is one flat,
   scrolling list of setting rows grouped under headings. In this pinned 1.132
   snapshot the TOC is a **category filter**, not a scroll-follower: selecting
   a TOC entry filters the list to that category and resets scroll; the old
   scroll-position→TOC synchronization no longer exists here.
2. Adapt the declarative registration schema — key, type, default,
   description/markdownDescription, enum + enumDescriptions + enumItemLabels,
   order, tags, restricted, scope, editPresentation — as Prisena's own settings
   registration contract, so the GUI and the JSON document render from one
   source of truth. Do not import the registry implementation.
3. Reuse the bounded geometry: 1400px centered max width, 24px side padding,
   22px TOC rows, 12/14/18px row padding, the 2px modified gutter bar, 18px
   checkbox, 200/320/420px control widths, and 100/200/500/700px split-view
   constants. The virtualized tree, suggest-driven search input, SplitView,
   and context-view stack are excluded runtime and must be re-imagined in
   React.

## 1. Editor structure and layout constants

`SettingsEditor2` (`src/vs/workbench/contrib/preferences/browser/settingsEditor2.ts`)
builds `.settings-editor` from `createHeader` and `createBody` (lines
471–494).
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsEditor2.ts)

- Header (`createHeader`, lines 787–899): `.search-container` holds a
  `SuggestEnabledInputWithHistory` search box plus a right-aligned widget strip
  containing the result-count badge, a clear-input action, and the filter
  dropdown; below it, `.settings-header-controls` holds the
  `SettingsTargetsWidget` scope tabs and optional Settings Sync controls
  (`SyncControls`, lines 2262–2338: a "Backup and Sync Settings" button or a
  "Last synced: …" label).
- Body (`createBody`, lines 1033–1095): a horizontal `SplitView` with the TOC
  view at minimum `TOC_MIN_WIDTH = 100` and the settings view at minimum
  `EDITOR_MIN_WIDTH = 500`; sash double-click resets the TOC to
  `TOC_RESET_WIDTH = 200`; the chosen width persists under the
  `settingsEditor2.splitViewWidth` profile-storage key (lines 1063, 1089–1092).
  Below `NARROW_TOTAL_WIDTH = 700` total, the editor drops the TOC entirely and
  adds a `narrow-width` class (lines 117–121, 620, 2228–2243).
- Debounce values (lines 113–116): search input 200ms; setting writes 200ms
  for discrete controls (enum/bool/lists/objects) and 1000ms for typed
  text/number input (`shouldSettingUpdateFast`, lines 155–168); configuration
  schema refresh 500ms. `minimumHeight` is 180 (line 438).
- Layout math (lines 606–621, 2214–2226): header inner width is container
  minus `24 * 2` side padding; the search input lays out at 20px height; the
  split-view height is `total − (72 + 11 + 14)` (header height + editor top
  margin + split-view top margin).

`media/settingsEditor2.css` pins the same geometry: editor and header
`max-width: 1400px` centered (lines 10–15, 22–31), header `margin-top: 11px`
with 24px side padding, split view `margin-top: 14px` (lines 172–174), and
every row's `.monaco-tl-contents` capped at `min(100%, 1400px)` with 24px side
padding (lines 378–386).
[Upstream CSS](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css)

## 2. TOC ↔ flat list relationship

### One data model, two projections

`settingsLayout.ts` declares the grouping as pure data: `ITOCEntry<string>`
nodes with `id`, `label`, optional `order`/`hide`, child entries, and
`settings` glob patterns such as `editor.font*` (lines 22–29, 70–444). A
separate `COMMONLY_USED_SETTINGS` list of exact keys (lines 31–45) becomes the
synthetic first category via `getCommonlyUsedData` (lines 47–68).
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsLayout.ts)

`resolveSettingsTree` (`settingsTree.ts`, lines 467–473, 566–597) matches the
flat registered-setting set against those patterns, first-match-wins in
document order, and returns leftovers so unplaced settings are logged
(`settingsEditor2.ts`, lines 1471–1480). Patterns compile to anchored
case-insensitive regexes with `*` → `.*` (`settingsTree.ts`, lines 682–699).
Within one category, settings sort preview/experimental last, then by
registered `order`, then alphabetically (`sortSettings`, lines 603–627).
Extension settings become a generated `Extensions` branch grouped per
extension with per-group `order` (`createTocTreeForExtensionSettings`, lines
480–564).
[Upstream file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsTree.ts)

The resolved `ITOCEntry<ISetting>` tree feeds both widgets: `SettingsTreeModel`
renders groups and settings as one flat list (group headings are rows), and
`TOCTreeModel` renders only the group skeleton (`settingsEditor2.ts`
`refreshModels`, lines 1441–1446; `tocTree.ts` `createTOCIterator`, lines
158–173).
[TOC file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/tocTree.ts)

### Category filter, not scroll-sync, in this snapshot

Selecting a TOC row assigns `viewState.categoryFilter` and force-renders the
settings tree, which then shows only that category's rows and resets
`scrollTop` to 0 (`settingsEditor2.ts`, lines 1126–1143). The tree filter
implements it: settings not contained in the category are hidden, and group
headings survive only if they are the category, an ancestor, or a descendant
(`SettingsTreeFilter`, `settingsTree.ts`, lines 2434–2528). On first load the
editor selects the first category (Commonly Used) and collapses the TOC
(`settingsEditor2.ts`, lines 1671–1684).

The historical behavior in which scrolling the settings list moved the TOC
selection is absent from this snapshot: `updateTreeScrollSync` survives in
name only and merely cancels open suggest widgets (lines 1289–1291); the
`onDidScroll` handler tracks `scrollTop` and calls it (lines 1217–1229).
Cross-setting links (`#editor.fontSize#` markdown) clear the category focus
when the target lives in another category, then reveal the target row (lines
938–1002).

### Counts

Each `SettingsTreeGroupElement` carries a `count`; `TOCTreeModel.update`
recomputes it as own-settings matching the active search result, scope, tag,
feature, extension, and id filters, plus child-group counts (`tocTree.ts`,
lines 62–100). The renderer appends ` (N)` in `.settings-toc-count`
(lines 126–141), and CSS shows the count only while the editor has the
`search-mode` class (`settingsEditor2.css`, lines 319–328; class toggled in
`settingsEditor2.ts`, line 455). During search with the default
`workbench.settings.settingsSearchTocBehavior: "filter"`, the TOC expands and
groups with zero matches disappear; the `"hide"` value hides the whole TOC
pane instead (`settingsEditor2.ts`, lines 1858–1869, 1929–1936;
registration with both enum descriptions in
`src/vs/workbench/contrib/preferences/common/preferencesContribution.ts`,
lines 118–129).
[Contribution file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/common/preferencesContribution.ts)

### TOC presentation

TOC rows are 22px (`TOCTreeDelegate.getHeight`, `tocTree.ts`, lines 148–156;
`line-height: 22px` with ellipsis in `settingsEditor2.css`, lines 312–317).
The TOC tree collapses by default, hides twisties of childless entries, and
draws no indent guides (`tocTree.ts`, lines 220–234). Its list styling is
deliberately neutral — selection and hover recolor the label using
`settings.headerForeground` hues rather than painting a selection background
(lines 248–265). The selected entry goes bold (`settingsEditor2.css`, lines
330–332). The TOC container floats over the editor background with
`position: absolute`, `z-index: 10`, `pointer-events: none` outside the list,
and the Modern UI `--vscode-shadow-sm` (lines 287–293); `narrow-width` hides
it (lines 299–301).

## 3. Search and filter grammar

`parseQuery` (`settingsTreeModels.ts`, lines 1192–1276) strips typed filters
out of the free-text query:

| Token | Meaning | Parse rule |
| --- | --- | --- |
| `@modified` | only settings configured in some scope | literal replace, adds tag `modified` (lines 1232–1235) |
| `@hasPolicy` | policy-managed settings | literal replace (lines 1237–1240) |
| `@stable` | excludes `preview` and `experimental` tags | literal replace to pseudo-tag `stable` (lines 1247–1251); special-cased in `matchesAllTags` (lines 425–438) |
| `@tag:x` or `@tag:"x"` | require tag `x` | regex `/(^|\s)@tag:("([^"]*)"|[^"]\S*)/g` (line 1201) |
| `@ext:id[,id]` | settings of an extension | regex, comma-splits values (lines 1202, 1216–1224) |
| `@feature:x` | settings of a `features/x` TOC group | regex (line 1203) |
| `@id:key[,key]` | exact ids; trailing `*` gives prefix match | regex (line 1204); wildcard handling in `matchesAnyId` (lines 528–549) |
| `@lang:x` | language override filter (first one wins) | regex, gated by `ENABLE_LANGUAGE_FILTER = true` (lines 1205, 1261–1263, 1273) |

[Models file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsTreeModels.ts)

The tag constants live in
`src/vs/workbench/contrib/preferences/common/preferences.ts`, lines 102–112
(`modified`, `ext:`, `feature:`, `id:`, `lang:`, `tag:`, `hasPolicy`,
`workspaceTrust`, `requireTrustedWorkspace`, `advanced`).
[Constants file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/common/preferences.ts)

Interaction model (`settingsEditor2.ts`):

- The search box completes filters on `@` and `:` triggers, offering the
  static `SUGGESTIONS` list plus dynamic language ids and installed extension
  ids (lines 123–153, 808–844). The funnel button opens a menu that appends
  the same tokens — Modified toggle; Extension ID/Feature/Tag/Language/Setting
  ID prompts; Online services and Organization policies toggles; mutually
  exclusive Stable/Preview/Experimental; Advanced
  (`settingsSearchMenu.ts`, lines 124–211).
  [Menu file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsSearchMenu.ts)
- Filter-only queries (no free text) build a "filter model": the full flat
  setting list wrapped as a fake search result, so the same tag/scope/id
  matching narrows it while TOC order is preserved (lines 1895–1938,
  1944–1972).
- Free-text queries run the local provider first, then a TF-IDF remote
  provider unless the local result was exact, then optionally AI providers
  (lines 1974–2031). Pasting a JSON fragment like `"editor.fontSize": ` is
  recognized and reduced to the key (lines 1849–1852, 1895–1896).
- Result counts render as "N Settings Found" in the header badge with an
  aria-status announcement; zero results hides the split view and shows a
  "No Settings Found" message with a Clear Filters link (lines 1036–1049,
  2149–2200).
- The rendered list orders matches by `SettingMatchType` relevance, then
  key-match score, then TOC order (`SearchResultModel.sortResults`,
  `settingsTreeModels.ts`, lines 1022–1059).

Local matching (`src/vs/workbench/contrib/preferences/browser/preferencesSearch.ts`)
splits the query into words and matches them against the wordified key
(contiguous first, then non-contiguous fallbacks), the raw id as one
alphanumeric string, and — only when key matches were weak — description and
value text requiring every word to hit; whole-query equality with the key is
`ExactMatch` (lines 87–126, 173–310). The relevance lattice is the
`SettingMatchType` bitmask in
`src/vs/workbench/services/preferences/common/preferences.ts`, lines 137–153.
[Search file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/preferencesSearch.ts),
[services preferences file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/services/preferences/common/preferences.ts)

Search interacts with the TOC as described in section 2: `expandResults`
clears the category focus, expands all TOC entries, shows per-category counts,
and applies the `filter`/`hide` TOC behavior; clicking a TOC category during
search narrows results to that category.

## 4. Per-type controls

`SettingsTreeSettingElement.initSettingValueType`
(`settingsTreeModels.ts`, lines 232–280) derives one `SettingValueType` from
the registered JSON schema; `SettingsTreeDelegate.getTemplateId`
(`settingsTree.ts`, lines 2530–2606) maps it to a template:

| Schema shape | `SettingValueType` | Control | Source |
| --- | --- | --- | --- |
| `boolean` | `Boolean` | 18×18px checkbox left of the description; clicking the description toggles it | `SettingBoolRenderer`, `settingsTree.ts`, lines 2041–2136; checkbox metrics `settingsEditor2.css`, lines 653–661 |
| any `enum` with renderable primitive type | `Enum` | select box; options carry `enumItemLabels`, `enumDescriptions`, and a right-aligned "default" decorator on the default option; a synthetic blank default is prepended when the default is not in the enum | `SettingEnumRenderer`, lines 1870–1978; select 320px wide, 26px tall (`settingsEditor2.css`, lines 685–694) |
| `string` | `String` / `MultilineString` (via `editPresentation`) | input box, 420px; multiline grows to `MULTILINE_MAX_HEIGHT = 150` and re-reports row height | lines 1768–1868; widths `settingsEditor2.css`, lines 676–678 |
| `integer`/`number` (nullable variants via `[type, "null"]`) | `Integer`/`Number`/`Nullable*` | `type=number` input, min 200px, spin buttons suppressed; parse int/float, empty → null for nullables | `SettingNumberRenderer`, lines 1986–2039; CSS lines 543–556, 672–674 |
| `array` of string/enum/number/integer | `Array` | in-place list widget: rows with hover-revealed edit/remove actions, optional drag reorder, "Add Item" button, enum suggester for item values; writing the default array back resets to unconfigured | `SettingArrayRenderer`, lines 1321–1431 |
| `object` with fully simple-typed properties | `Object` / `BooleanObject` (all-boolean) | key/value grid widget (40%/60%) with add/edit/reset/remove per row, key and value suggesters from `objectProperties`/pattern/additional schemas; bool-objects render checkbox rows | `SettingObjectRenderer` and `SettingBoolObjectRenderer`, lines 1433–1662 |
| the six known exclude keys / `files.readonlyInclude` | `Exclude`/`Include` | glob-pattern list with `when` sibling values; deleting a default entry writes `false` override | lines 1664–1760; key lists `settingsTreeModels.ts`, lines 858–869 |
| everything else (freeform objects, mixed unions) | `Complex` / `ComplexObject` | "Edit in settings.json" link (`ComplexObject` also shows a read-only grid preview above the link) | `SettingComplexRenderer`, lines 1202–1319 |

Rows are dynamically sized: the virtual delegate estimates 42px for group
headings, 78px for booleans, 104px for other settings, then measures real
heights (`hasDynamicHeight`/`estimateHeight`, lines 2608–2618;
`supportDynamicHeights: true`, line 2684). Rows never collapse
(`NonCollapsibleObjectTreeModel`, lines 2621–2629). List/object widget rows
are 24px with 320px max-width inline inputs
(`media/settingsWidgets.css`, lines 79–87, 139–143, 201–207).
[Widgets CSS](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/media/settingsWidgets.css)

The "Edit in settings.json" escape hatch fires `onDidOpenSettings`, which
opens the JSON document for the active scope and reveals the key
(`settingsEditor2.ts`, lines 1178–1180, 1009–1031). Invalid configured values
(type errors) demote any row to the Complex template and show the validation
message (`settingsTree.ts`, lines 2542–2545; validation rendering lines
2355–2401; message geometry `settingsEditor2.css`, lines 518–545).

Every row shares one common template: category + label title line (600
weight), indicator area, description, control, and an absolutely positioned
row toolbar at `left: -22px`, 22×22px, whose icon fades in on hover/focus
(`renderCommonTemplate`, `settingsTree.ts`, lines 926–976; CSS lines 255–285,
398–411, 482–487). Row hover and focused-row backgrounds come from
`settings.rowHoverBackground` / `settings.focusedRowBackground` with a
`settings.focusedRowBorder` outline (CSS lines 228–244).

## 5. Modified indicator, default presentation, and the gear menu

- **Modified gutter bar.** Each row template contains
  `.setting-item-modified-indicator`; the renderer toggles the `is-configured`
  class after `element.inspectSelf()` (`settingsTree.ts`, lines 942–945,
  1024). CSS shows a 2px `border-left` bar, 6px box, at `left: 5px`,
  `top: 15px`, `bottom: 18px` (23px for bool/list rows), colored
  `settings.modifiedItemIndicator`
  (`settingsEditor2.css`, lines 413–433). The color is registered with
  light/dark/HC values in
  `src/vs/workbench/contrib/preferences/common/settingsEditorColorRegistry.ts`,
  lines 14–19; the hover explains "The setting has been configured in the
  current scope."
  [Color registry](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/common/settingsEditorColorRegistry.ts)
- **Default presentation.** An unconfigured row renders the default value in
  the live control (`value = scopeValue ?? defaultValue`,
  `settingsTreeModels.ts`, lines 121–134, 300–410); there is no dimmed
  "default shading" of whole rows. Defaults are annotated inside controls
  instead: the enum dropdown's "default" decorator (`settingsTree.ts`, line
  1953), and object/list rows track `removable`/`resetable`/`source` per entry
  so default-sourced rows reset rather than delete (lines 168–299).
  Deprecated settings render only when configured, with an error-colored
  deprecation message (`settingsTreeModels.ts`, lines 666–679;
  CSS lines 493–508).
- **Row toolbar (gear) menu.** Fixed actions for every setting: Reset Setting
  (fires an `undefined`-value change with `manualReset`), then Copy Setting
  ID / Copy Setting as JSON / Copy Setting as URL
  (`SettingTreeRenderers`, `settingsTree.ts`, lines 2228–2246, action classes
  2742–2802). Conditional actions per setting: Apply Setting to all Profiles
  (non-application scope, user target) and Sync This Setting (a checked
  toggle writing `settingsSync.ignoredSettings`) when sync is enabled and the
  setting allows it (lines 2286–2298, 2804–2888).
- **Title indicators** (`settingsEditorSettingIndicators.ts`): isolated
  badges for Preview/Experimental and Advanced, plus parenthesized indicators
  for workspace trust ("Requires workspace trust"), scope overrides
  ("Also modified in: …"/"Modified elsewhere", clickable to switch scope or
  apply a language filter), sync-ignored ("Not synced"), and changed default
  ("Default value changed") (lines 30–101, 402–434).
  [Indicators file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsEditorSettingIndicators.ts)
- **Write path.** Control changes debounce into
  `IConfigurationService.updateValue` for the active target; writing a value
  equal to the default in user scope becomes a reset (value `undefined`), so
  the JSON document never accumulates redundant keys
  (`settingsEditor2.ts`, lines 1274–1333). While a control is focused the row
  is not re-rendered; only the modified bar class updates, and a full refresh
  is scheduled for blur (lines 1712–1747, 1795–1806).

## 6. Scope model and the Prisena translation

Upstream renders one editor per scope selected in the header tabs:
`SettingsTarget = APPLICATION | USER_LOCAL | USER_REMOTE | WORKSPACE | folder URI`
(`src/vs/workbench/contrib/preferences/browser/preferencesWidgets.ts`, lines
213–298; tab labels User / Remote / Workspace / per-folder).
[Widgets file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/preferencesWidgets.ts)
Each registered setting declares a `ConfigurationScope`
(APPLICATION, MACHINE, APPLICATION_MACHINE, WINDOW, RESOURCE,
LANGUAGE_OVERRIDABLE, MACHINE_OVERRIDABLE — `configurationRegistry.ts`, lines
134–163), and visibility per target is a fixed scope-list membership test
(`matchesScope`, `settingsTreeModels.ts`, lines 445–475; the lists in
`src/vs/workbench/services/configuration/common/configuration.ts`, lines
28–34).
[Scope lists](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/services/configuration/common/configuration.ts)
Values resolve through layered inspection — default, application, user-local,
user-remote, workspace, folder, plus policy values that win over everything
and disable the control, and per-language overrides (`inspectSetting`,
`settingsTreeModels.ts`, lines 733–774; policy handling lines 352–357 and
read-only rendering e.g. lines 1809, 1959, 2113–2115).

**What survives in a single-user macOS app with one settings document:** the
default-vs-configured distinction (the entire modified/reset model), the
reset-on-default write rule, the modified gutter bar, `@modified` filtering,
and the per-setting metadata grammar. **What collapses:** the scope tabs, the
scope-membership filter, "Also modified in" scope indicators, policy locking,
profile actions, remote targets, workspace-trust restriction, sync-ignore, and
language overrides all assume multiple configuration layers or multi-machine
services Prisena does not have. A Prisena adaptation keeps exactly two layers
(registered default, one user document), which reduces the header to search
plus optional filter chips and reduces the gear menu to Reset / Copy id /
Copy as JSON.

## 7. Registration model and GUI/JSON consistency

Settings are contributed declaratively to a singleton registry
(`src/vs/platform/configuration/common/configurationRegistry.ts`):
`registerConfiguration(IConfigurationNode)` takes a node with `id`, `title`,
`order`, and a `properties` dictionary of `IConfigurationPropertySchema`
(lines 35–132, 278–289).
[Registry file](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/platform/configuration/common/configurationRegistry.ts)
The property schema extends JSON Schema (`IJSONSchema`, so `type`, `default`,
`description`/`markdownDescription`, `enum`, `enumDescriptions` are inherited)
with editor-facing metadata: `scope`, `restricted`, `included`, `tags`,
`ignoreSync`/`disallowSyncIgnore`, `enumItemLabels`, `keywords` (search-only
terms), `editPresentation` (`multilineText`/`singlelineText`, lines 19–22),
`order` within the category, `policy`/`policyReference`, `experiment`, and the
1.132 `agentsWindow` override block (lines 166–271). Unset scope defaults to
`WINDOW` (lines 726–727, 753).

Consistency between GUI and JSON is structural, not synchronized by hand:

- The same registration drives the settings editor model
  (`Settings2EditorModel` reads the registry's groups; `settingsEditor2.ts`
  lines 1448–1468) and the JSON authoring experience — every registered
  property is folded into the JSON-schema contribution used for completion
  and validation in `settings.json` (`registerJSONConfiguration` and the
  per-scope `allSettings`/`applicationSettings`/… schema buckets,
  `configurationRegistry.ts`, lines 337–346 and 860+).
- Display names are derived, not duplicated: `settingKeyToDisplayFormat`
  wordifies `editor.formatOnPaste` into category "Editor" and label
  "Format On Paste", honoring known acronyms and term mappings
  (`settingsTreeModels.ts`, lines 780–850;
  `wordifyKey` in `contrib/preferences/common/preferences.ts`, lines
  218–262).
- Description markdown may reference other settings as `` `#other.key#` ``,
  which the renderer rewrites into in-editor navigation links
  (`fixSettingLinks` and the click handler, `settingsTree.ts`, lines
  1092–1119, 2416–2425).
- Registry changes fire `onDidUpdateConfiguration`/`onDidSchemaChange`, and
  the editor re-resolves its tree after a 500ms delay (`settingsEditor2.ts`,
  lines 308–319, 508–513).

The settings editor's own options are registered the same way — e.g.
`workbench.settings.settingsSearchTocBehavior` with `enum: ['hide','filter']`,
`enumDescriptions`, `default: 'filter'`
(`preferencesContribution.ts`, lines 107–131) — a compact, copyable example of
the whole grammar.

## 8. Behaviors that depend on excluded runtime

Honest boundary notes for the later design ticket; each item names the
excluded dependency under ADR-0032:

1. **Virtualized dynamic-height list.** Both panes are
   `WorkbenchObjectTree` instances over the excluded List/Tree stack, with
   `CachedListVirtualDelegate` height estimation/measurement and template
   recycling (`settingsTree.ts`, lines 2530–2740; `tocTree.ts`, lines
   207–267). Prisena must re-imagine rendering (its settings count is orders
   of magnitude smaller than VS Code's ~1000+, so a plain scrolling React list
   with CSS anchors is sufficient); the row heights become styling targets,
   not virtualization inputs.
2. **Suggest-driven search input.** `SuggestEnabledInputWithHistory` embeds a
   Monaco code editor and its SuggestController for `@`-completions
   (`settingsEditor2.ts`, lines 808–844). Re-imagine as a plain input plus a
   Prisena-owned filter-chip menu.
3. **SplitView/Sash** for the TOC divider (lines 1059–1094) — excluded;
   Prisena already owns split machinery.
4. **ContextView/ToolBar/Hover services** back the gear menu, select dropdown,
   and indicator hovers (`settingsTree.ts`, lines 996–1007, 1883–1885;
   `settingsEditorSettingIndicators.ts` throughout) — replace with native
   menus/tooltips or existing Prisena primitives.
5. **Configuration service inspection** (five-layer `inspect`, policy,
   language overrides) and **search providers** (remote TF-IDF, embeddings,
   LLM ranking, telemetry) are services; only the local word-matching rules
   (section 3) are worth adapting as an algorithmic reference.

## 9. Proposed manifest-input candidates

Value/geometry sources only, matching the
[docs/UPSTREAM_VSCODE.md](../UPSTREAM_VSCODE.md) table format. Hashes are
SHA-256 of the raw file bytes at tag `1.132.0` (local checkout, spot-verified
against `raw.githubusercontent.com`). No List/Tree widget code, services, or
runtime would be vendored; TS files are listed as sources of closed
vocabularies and constants only, following the existing `layoutActions.ts` /
`layoutService.ts` precedent.

| Upstream input | SHA-256 | Prospective Prisena seam | Bounded relationship |
| --- | --- | --- | --- |
| [`src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/media/settingsEditor2.css) | `12f1931b831e4f8264ec27474a62cf164d34cebc07b5d852d750c203b0c70b67` | Settings surface CSS | 1400px centered column, 24px gutters, 11/3/14px header stack, 22px TOC rows with search-only counts, row hover/focus states, 12/14/18px row padding, 2px modified gutter bar geometry, 18px checkbox, 200/320/420px control widths, 26/22/18px group-title ramp; selector tree not copied |
| [`src/vs/workbench/contrib/preferences/browser/media/settingsWidgets.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/media/settingsWidgets.css) | `b58e90f2df23eb053a259b059df980481a25dbba1fd7f1a7f7473f2c3cc69a86` | list/object edit-in-place CSS | 24px value rows, 40%/60% key/value split, 320px inline inputs, hover-revealed row actions, alternate-row wash; widget implementation excluded |
| [`src/vs/workbench/contrib/preferences/browser/settingsLayout.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsLayout.ts) | `7d6f683b16cb7a2ba5fdd62294e75ff15a0acc5673e69d7b1bf6b6ffd60c8776` | Prisena settings category data | the `ITOCEntry` grouping grammar (id/label/order/settings patterns/hide) and the Commonly Used convention are adapted as a data shape; VS Code's actual category content is not copied |
| [`src/vs/workbench/contrib/preferences/browser/settingsEditor2.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsEditor2.ts) | `620aaee3fec87b7de36115f73b7c73bbb89bbb7181bee4c5e05f022a7ca0fc92` | Settings layout/interaction constants | 100/200/500/700px TOC-and-editor split constants, 200/1000/500ms debounce tiers, 180px minimum height, reset-on-default write rule, TOC-as-category-filter relationship; the EditorPane, services, and search orchestration are excluded |
| [`src/vs/workbench/contrib/preferences/browser/settingsTree.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsTree.ts) | `7c8f59bf7827bfd5904cefdfe141c817d49c3719ad71df92250ecc3788278374` | per-type control mapping and row-action vocabulary | the SettingValueType→control mapping, 42/78/104px row estimates, and the Reset/Copy-ID/Copy-JSON gear-action set are adapted as closed vocabularies; renderers, ObjectTree, and toolbar runtime are excluded |
| [`src/vs/workbench/contrib/preferences/browser/settingsTreeModels.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/browser/settingsTreeModels.ts) | `309cc4eabb5b4cffb618509ef6eb6955c706c744f85ccb03b5e8555cd7185b59` | search-filter grammar and display-name derivation | the `@modified`/`@tag:`/`@id:`/`@ext:`/`@feature:` parse grammar, value-type derivation rules, and key wordification are adapted; models, services, and inspection are excluded |
| [`src/vs/workbench/services/preferences/common/preferences.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/services/preferences/common/preferences.ts) | `ab19f615b6f2bacd59bf3c361cd8afdc76b99ab1737ac27f002555253cadd70b` | Prisena setting-descriptor types | the closed `SettingValueType` vocabulary and the `SettingMatchType` relevance lattice are adapted; no preferences service is imported |
| [`src/vs/workbench/contrib/preferences/common/settingsEditorColorRegistry.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/preferences/common/settingsEditorColorRegistry.ts) | `4f78f7c9a8ca5743568a8e31eb1ee877681435835034294b19d1a8fb1ac72b96` | settings-surface role tokens | the modified-indicator, header, sash, row hover/focus, and control background/border values are adapted into Prisena tokens; the color registry service is excluded |
| [`src/vs/platform/configuration/common/configurationRegistry.ts`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/platform/configuration/common/configurationRegistry.ts) | `ca4d995cfd4193282db5ed9a7c0a634389442e622667d3f0979297cd631bb947` | Prisena settings registration schema | the declarative property grammar (type/default/description/enum/enumDescriptions/enumItemLabels/order/tags/restricted/scope/editPresentation) is adapted as Prisena's own registration contract; the registry implementation, JSON-schema wiring, and policy machinery are excluded per ADR-0032 |
| [`src/vs/workbench/contrib/styleOverrides/browser/media/roundedCorners.css`](https://github.com/microsoft/vscode/blob/1.132.0/src/vs/workbench/contrib/styleOverrides/browser/media/roundedCorners.css) | `c4e7c1850f8be9840517d8792cd48f5ede11a481e22816d034a80d76a3bd62b3` | Modern UI settings-row radius | only the `.setting-item-contents.settings-row-inner-container` medium-radius rule (lines 204–206) is adapted; the remaining override tree is out of scope |

Already-listed input whose seam would extend rather than duplicate:
`styleOverrides/browser/media/tabs.css`
(`eb9bc8867ac154c29eabec10310fc1ec2a6f0e066c5f4d830c669d2ebb262707`, active in
the manifest) also carries the Modern UI settings scope-tab pill — small
radius, `fontSize-body1`, semibold, `2px 8px` padding, 10% foreground wash on
the checked tab, underline removed (lines 586–605). If Prisena adopts a scope
row (or repurposes it as a filter row), that entry's "Prisena seam" column
should mention the settings switcher too.

## License and product boundary

- All cited sources are MIT-licensed Code-OSS repository files
  ([LICENSE](https://github.com/microsoft/vscode/blob/1.132.0/LICENSE.txt)).
  Adapting values/geometry into Prisena-owned selectors and types follows the
  existing ADR-0032 practice; copying substantial portions would require
  retaining the Microsoft copyright notice in
  [THIRD_PARTY_NOTICES.md](../../THIRD_PARTY_NOTICES.md).
- The registration-schema adaptation must remain a re-typed Prisena contract,
  not an import of `IConfigurationPropertySchema`, to respect the
  `src/vs/platform/**` exclusion.
- No Microsoft product branding, Settings gear artwork from the VS Code
  distribution, or generated registries are involved; Codicons used by
  indicators are already covered by the pinned `@vscode/codicons` package
  entry.

This is an engineering license boundary, not legal advice.
