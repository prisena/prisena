# Activity rail, side bar and tab selection alignment plan

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Done 2026-09-05. Phases 1 and 2 ran in parallel by one focused
  agent each; phase 3 (integration, smoke, records) ran after both reported.
  Gates: `bun run build` clean, 1334 frontend tests across 121 files (from
  1331), `git diff --check` clean; Browser Mock smoke at 1440×920 and
  1080×700 in light and dark. Native Window acceptance is the remaining
  owner step (§6.4). Owner ask (2026-09-05): design the navigation rail's look — above
  all its selected state — and the left side bar's look, aligned with the
  newest Code-OSS, `1.136.1`, checked out at
  `/Users/xunixhuang/Source/github_project/vscode-1.136.1`.
- **Reference:** Code-OSS `1.136.1`. Between `1.132.0` and `1.136.1` the
  Modern UI moved from `contrib/styleOverrides` (gated on
  `.style-override`) to `contrib/modernUI` (gated on `.modern-ui`,
  `.modern-ui-tabs`, `.modern-ui-compact`), gained `floatingPanels.css`'s
  rail-and-side-bar seam, and gained the `modernActivityBarItem.*`,
  `modernTab.*` and `modernEditorTab.*` colour ids whose defaults all chain
  to `list.inactiveSelectionBackground` and `list.hoverBackground`. Every
  number below was read from that tree; the file and rule are named so an
  agent never has to guess.
- **Relates to:** ADR-0029 (macOS-native chrome), ADR-0031 (VS Code 2026
  Workbench direction), ADR-0032 (bounded Code-OSS reuse), ADR-0034/0045
  (Tool Dock Layout), ADR-0094 (Command Center, Quick Access, Welcome).
  Introduces ADR-0095.
- **Does not change:** which Activities exist, what the Explorer projects,
  Tool Dock placement rules, Tab ownership, or any evidence. This plan is
  presentation and interaction grammar only.

## 1. What is wrong today

Read against 1.136.1 Modern UI (screenshot taken 2026-09-05 from the Browser
Mock at 1440×920, dark, folder open):

| Surface | Prisena today | Code-OSS 1.136.1 Modern UI |
| --- | --- | --- |
| Activity rail | A transparent 36px column on the backdrop, 6px from the side bar; 20px icons stacked without gaps | A bordered card (`surface.background`, `surface.border`, 8px outer corners) 44px wide — a 36px action column inside an 8px lane — joined flush to the side bar, whose facing edge drops its border and corners; 36px items with an 8px gap; 24px codicons |
| Rail selected item | A translucent neutral square (`rgba(255,255,255,.13)`), 6px radius | An opaque 32×32 square, 4px radius, filled with `list.inactiveSelectionBackground` (`#2C2D2E` / `#DADADA99`), icon in `list.inactiveSelectionForeground` (`#EDEDED` / `#202020`); hover is the same square in `list.hoverBackground`; resting icons in `activityBar.inactiveForeground` (`#8C8C8C` / `#606060`) |
| Side bar card | Correct surface, border and radius, but a 6px gap from the rail on every side | Left edge flush with the rail: no left border, square left corners, one connected surface |
| Explorer rows | 28px, full-bleed, square; the active source is accent-tinted with a 2px accent bar | 22px rows inset 4px from both edges, 4px radius; the selected row is the neutral `list.inactiveSelectionBackground` fill (active selection `#FFFFFF22` / `#00000025` only while the tree has focus); hover `list.hoverBackground`; a 1px `focusOutline` ring only for keyboard focus |
| Root header | 36px toggle with name, path and a badge | The folder is a 28px pane header: chevron, 12px/600 name, hover fill, 4px radius |
| Editor Tabs | 24px pills, active fill translucent `.13`, label 600 and 700 when active | 24px pills, `0 8px 0 6px` padding, 4px radius, label 13px regular, active fill `modernEditorTab.activeBackground` = `list.inactiveSelectionBackground`, inactive label at 50% foreground, hover `list.hoverBackground` |
| Tool tabs (Bottom Panel) | 24px pills, 12px, active 600 + translucent fill | 32px hit target carrying a 24px pill, `0 10px` padding, 13px regular, same active/hover fills |

## 2. Decisions fixed by this plan

1. **One selection fill.** 1.136.1 chains every Modern UI selected state —
   `modernActivityBarItem.activeBackground`, `modernTab.activeBackground`,
   `modernEditorTab.activeBackground` — to `list.inactiveSelectionBackground`,
   and every hover to `list.hoverBackground` (`theme.ts` lines 700–745; the
   2026 themes define neither `modernTab.*` nor `modernActivityBar*`). Prisena
   adopts the same chain through two tokens, `--list-inactive-selection-bg`
   and `--list-hover-bg`, so the rail, the Explorer, the editor Tabs and the
   Tool tabs select with one colour. Accent stays where ADR-0031 put it:
   focus, primary action, drag/drop.
2. **The rail is a card joined to the side bar.** `floatingPanels.css`
   (`.part.activitybar`, `.part.sidebar.left`): the rail is `36px + 8px`
   lane wide, bordered with `surface.border`, its outer corners 8px and its
   inner corners square; the side bar's left seam is transparent and its left
   corners square (`--modern-ui-floating-card-seam-left-color`). The gap
   between them is `FLOATING_PANEL_INNER_MARGIN = 0`. With the side bar
   hidden the rail regains all four corners.
3. **24px codicons in 36px items with an 8px gap** (`activitybarPart.ts`:
   `ICON_SIZE = 24`, `FLOATING_ACTION_HEIGHT = 36`, `FLOATING_ACTION_GAP = 8`,
   `FLOATING_LANE = 8`). The selected/hover box is `action height − 4` =
   32px, `cornerRadius-small` = 4px, offset 2px (`activityBar.css`).
4. **Explorer rows are 22px, inset and rounded.** `explorerviewlet.css`
   (22px), `padding.css` (`.monaco-list-row { left: 4px; right: 4px; width:
   auto }`), `roundedCorners.css` (rows `cornerRadius-small`). The accent bar
   and accent tint go; the selected row is the neutral fill; keyboard focus
   draws a 1px inset ring (`keyboardFocusOnly.css` drops it for pointer
   focus).
5. **The tree indent is upstream's 8px per level** (`workbench.tree.indent`
   default) with a 16px twistie box. Indent guides stay out: Prisena never
   drew them and upstream shows them only on hover.
6. **The root is a pane header.** 28px, chevron + 16px folder icon + 12px/600
   name, hover `list.hoverBackground`, 4px radius, the kind badge kept as
   product information, the path in the tooltip only.
7. **Regular-weight tab labels.** `tabs.css`: `font-weight: regular`,
   13px; the inactive label is `color-mix(foreground 50%, transparent)`.
   Prisena's 600/700 tab labels go.
8. **Focus colour is unchanged.** Upstream's `list.focusOutline` is its
   `focusBorder`; Prisena's is `--focus-ring`. The keyboard ring uses
   `--focus-ring` everywhere.
9. **Tokens carry the values.** Every new colour is a named token in
   `src/styles/tokens.css`, dark then light, with a comment naming its
   upstream colour id. No literal colour outside `tokens.css`.

## 3. Tokens (dark → light)

Add to `:root` and `[data-theme="light"]` in `src/styles/tokens.css` (the
2026 theme values are identical in 1.132 and 1.136.1 for these ids):

| Token | Dark | Light | Upstream |
| --- | --- | --- | --- |
| `--list-inactive-selection-bg` | `#2c2d2e` | `rgba(218, 218, 218, .6)` | `list.inactiveSelectionBackground` (`#DADADA99`); the default of `modernTab.activeBackground`, `modernEditorTab.activeBackground`, `modernActivityBarItem.activeBackground` |
| `--list-active-selection-bg` | `rgba(255, 255, 255, .13)` | `rgba(0, 0, 0, .15)` | `list.activeSelectionBackground` (`#FFFFFF22` / `#00000025`) |
| `--list-selection-fg` | `#ededed` | `#202020` | `list.activeSelectionForeground` = `list.inactiveSelectionForeground`; the default of `modernTab.activeForeground` and `modernActivityBarItem.activeForeground` |
| `--list-hover-bg` | `rgba(255, 255, 255, .08)` | `rgba(0, 0, 0, .08)` | `list.hoverBackground` (`#FFFFFF14` / `#00000014`); the default of `modernTab.hoverBackground` and `modernActivityBarItem.hoverBackground` |
| `--list-hover-fg` | `#bfbfbf` | `#202020` | `list.hoverForeground`; the default of `modernTab.hoverForeground` |
| `--activity-bar-fg` | `#bfbfbf` | `#202020` | `activityBar.foreground` |
| `--activity-bar-inactive-fg` | `#8c8c8c` | `#606060` | `activityBar.inactiveForeground` |
| `--activitybar-lane` | `8px` | `8px` | `activitybarPart.ts` `FLOATING_LANE`, `floatingPanels.css` `--modern-ui-activitybar-lane` |
| `--activitybar-item-gap` | `8px` | `8px` | `activitybarPart.ts` `FLOATING_ACTION_GAP`, published as `--activity-bar-action-gap` |

`--surface-tool` (`#191a1b` / `#fafafd`) already equals `surface.background`
in dark and `sideBar.background` in light (which `paneHeaders.css` makes the
side bar's fill), and `--card-border` already equals `surface.border`, so the
card colours need no new token. `--surface-hover-neutral` and
`--surface-selection-neutral` stay for the surfaces that already use them;
the new `--list-*` tokens are the named mapping for the navigation surfaces.

## 4. Phase 1 — Activity rail, editor Tabs, Tool tabs

One agent. Files it owns: `src/components/workbench/ActivityBar.tsx`,
`src/styles/workbench.css` (the `.workspace-shell` grid tracks, every
`.activity-bar*` rule, the `.workbench-dock-region` / `.workbench-activity-
sidebar` seam rules, the `.workbench-dock-hidden-target` / `.workbench-panel-
drop-target` offsets, the `.workbench-dock-tabs*` tab rules), the
`.workbench-tab*` rules in `src/styles/panes.css`, the §3 tokens in
`src/styles/tokens.css`, the `.app-chrome`/rail rules in the 1180px block of
`src/styles/layout-modes.css` if any reference the rail, and the Activity /
Tab / shell tests inside `tests/vscode-shell-visual-contract.test.ts` and
`tests/inspector-workbench-shell.test.tsx`. It does not touch
`src/styles/explorer.css`, `src/components/explorer/`, or the
`.workbench-tool-view*` rules.

### 4.1 The rail card and its seam (`workbench.css`)

From `floatingPanels.css` (`.part.activitybar`, `.part.activitybar.left`,
`.part.sidebar.left`, `.nosidebar .part.activitybar`, the action-item
padding at lines 331–340) and `activitybarPart.ts`:

- Tokens: `--activitybar-width: 36px` and `--activitybar-item-size: 36px`
  stay (tests pin them); `--activitybar-gap` becomes `0px` (the inner
  margin) and the shell's activity track becomes
  `calc(var(--activitybar-width) + var(--activitybar-lane))` = 44px in
  every `.workspace-shell` template. Every offset that added
  `var(--activitybar-width) + var(--activitybar-gap)` (hidden targets, panel
  drop targets) adds `var(--activitybar-lane)` instead.
- `.activity-bar { width: calc(var(--activitybar-width) +
  var(--activitybar-lane)); padding: 0; background: var(--surface-tool);
  border: 1px solid var(--card-border);
  border-radius: var(--card-radius) 0 0 var(--card-radius); }` — the outer
  corners round, the inner corners square, and the border kept on all four
  sides: the facing one is the single hairline seam the Primary card gives up
  (upstream `floatingPanels.css`: "The rail keeps a border on all four sides:
  the facing one is the seam the side bar gives up"). Corrected 2026-09-05
  after the owner's screenshot; the first cut had dropped the rail's right
  border and lost the line. The `.workspace-shell` keeps its
  `0 8px 2px 4px` padding, so the rail sits 4px from the window edge as
  upstream's outer margin does.
- `.workbench-dock-region.is-primarySidebar` and
  `.workbench-activity-sidebar` (both are the Primary Side Bar card): while
  the rail is visible, `border-left: 0; border-top-left-radius: 0;
  border-bottom-left-radius: 0;` — the upstream seam. Guard it with a shell
  class (`is-rail-joined` or the existing panel/alignment grammar) so that a
  card that does not sit beside the rail keeps its full frame, and give the
  rail all four corners (`border-radius: var(--card-radius)`) when no
  Primary card is beside it (upstream `.nosidebar .part.activitybar`). A
  bottom Panel that spans the Primary column (justify or left alignment)
  does not join the rail: it keeps upstream's 4px inter-card margin
  (`.part.panel { margin-left: 4px }`) with its own border and corners. The
  Secondary Side Bar is unchanged.
- `.activity-bar__views { padding-top: calc(var(--activitybar-lane) / 2 -
  1px); gap: var(--activitybar-item-gap); }` and
  `.activity-bar__global { padding-bottom: calc(var(--activitybar-lane) / 2 -
  1px); }` — the composite bar's `margin-top: lane / 2 − strokeThickness` and
  the global actions' matching bottom margin. Items are centred in the card
  (`align-items: center` on the flex columns), which is upstream's
  `translateX((lane − 2) / 2)`.

### 4.2 Items (`workbench.css`, `ActivityBar.tsx`)

From `activityBar.css` (Modern UI) and `activityaction.css`:

- `.activity-bar__item { width: var(--activitybar-width); height:
  var(--activitybar-item-size); color: var(--activity-bar-inactive-fg); }`
  `.activity-bar__item .codicon { font-size: 24px; width: 24px; }` (upstream
  `--activity-bar-icon-size: 24px`); the svg branch, if any rail icon ever
  takes it, `width: 24px; height: 24px`.
- `.activity-bar__item::before { inset: 2px; border-radius:
  var(--radius-control); }` — the 32px box at the 4px control step.
- Hover (not active): `color: var(--activity-bar-fg)` and
  `::before { background: var(--list-hover-bg); }`.
- Active: `color: var(--list-selection-fg)` and `::before { background:
  var(--list-inactive-selection-bg); }`. No left border indicator (upstream
  drops it), no accent.
- Keyboard focus stays the global `:focus-visible` ring; `title`/`aria`
  unchanged. `ActivityBar.tsx` changes only if a class is needed for the
  seam state; its keyboard model is untouched.

### 4.3 Editor Tabs (`panes.css`)

From `tabs.css` (`.modern-ui-tabs .tabs-container > .tab`, `.tab-fill`,
the fill rules at lines 260–312, the variable block at lines 18–50) and
`theme.ts` (`MODERN_EDITOR_TAB_*`):

- `.workbench-tab { height: 24px; margin: 0 4px 0 0; border-radius:
  var(--radius-control); }` stays; the inner button's padding becomes
  `0 8px 0 6px` with the close column outside it as today.
- Label: `.workbench-tab__name { font-size: 13px; font-weight: 400; }`;
  the rule `.workbench-tab.is-active .workbench-tab__name { font-weight:
  700; }` is deleted.
- Colour: resting `.workbench-tab { color: color-mix(in srgb,
  var(--text-primary) 50%, transparent); }` (upstream
  `--modern-ui-editor-tab-inactive-foreground`); hover `{ color:
  var(--list-hover-fg); background: var(--list-hover-bg); }`; active
  `{ color: var(--list-selection-fg); background:
  var(--list-inactive-selection-bg); }`; active + hover `{ background:
  var(--list-hover-bg); }` (upstream `activeHoverBackground` defaults to the
  hover fill). Format icon tints inside the Tab are unchanged.
- Drag, drop-target, error and duplicate affordances are unchanged.

### 4.4 Tool tabs (`workbench.css`)

From `tabs.css` lines 610–720 (pane composite pills):

- `.workbench-dock-tabs__tablist > button[role="tab"] { height: 24px;
  padding: 0 10px; border-radius: var(--radius-control); color:
  color-mix(in srgb, var(--text-primary) 50%, transparent); }` and its label
  `{ font-size: 13px; font-weight: 400; }` (the 600 active weight goes);
  hover `{ color: var(--list-hover-fg); background: var(--list-hover-bg); }`;
  active `{ color: var(--list-selection-fg); background:
  var(--list-inactive-selection-bg); }`. The 32px strip and its 4px gutters
  stay (upstream `spacing-size320` item with `border-block: 4px`).

### 4.5 Tests

- `vscode-shell-visual-contract.test.ts`: "pins the surveyed Modern UI Shell
  part metrics as tokens" — keep the 36px pins, change the `::before` pins to
  `var(--radius-control)` and `var(--list-inactive-selection-bg)`, and add
  the card (`background: var(--surface-tool)`, `border-radius:
  var(--card-radius) 0 0 var(--card-radius)`), the lane and gap tokens, the
  seam rule on the Primary card, and the 24px icon; the shell grid pins
  (`grid-template: "activity primary …"`) keep their area strings but the
  track expression changes — update them to the lane expression; "keeps
  active Pane and Tab framing neutral at rest": the active Tab must now use
  `var(--list-inactive-selection-bg)` and still no accent; the
  `.workbench-tab.is-active .workbench-tab__name { font-weight: 700; }`
  assertion becomes its negation; add pins for the 13px/400 label and the
  Tool tab fills. Keep the literal-radius and type-floor guards green.
- `inspector-workbench-shell.test.tsx`: `aria-label="Activity Bar"` and the
  tab roles are unchanged; add nothing unless markup changes.

## 5. Phase 2 — Explorer and the side bar's rows

One agent. Files it owns: `src/styles/explorer.css`,
`src/components/explorer/WorkspaceExplorer.tsx` (row-height constants, the
indent multiplier, any class the new states need), and the Explorer tests
inside `tests/vscode-shell-visual-contract.test.ts` and
`tests/inspector-workbench-shell.test.tsx`. It consumes the §3 tokens (the
phase-1 agent adds them; an undefined custom property merely falls back
until then) and does not touch `tokens.css`, `workbench.css`, `panes.css`,
or the `.workbench-tool-view*` rules.

From `explorerviewlet.css` (22px items), `tree.css` (16px twistie with a
6px right pad and a 3px glyph shift, `.monaco-tl-indent` at 16px), the
default `workbench.tree.indent` of 8px, `padding.css` (row inset 4px),
`roundedCorners.css` (row radius 4px), `listWidget.ts` lines 905–985 (the
selected / focused / hover style mapping), `keyboardFocusOnly.css`, and
`paneHeaders.css` (28px header, hover fill, 4px radius):

- Row heights: `EXPLORER_ENTRY_ROW_HEIGHT = 22`, `EXPLORER_STATE_ROW_HEIGHT
  = 22`; the error row keeps its multi-line height. The tree's page size
  derives from the constant, so nothing else changes.
- Row inset and shape: `.workspace-explorer-tree__row { left: 4px; right:
  4px; width: auto; }`; `.workspace-explorer-entry { border-left: 0;
  border-radius: var(--radius-control); }` and the same radius on
  `.workspace-explorer-table`.
- Row geometry: `grid-template-columns: 16px 16px minmax(0, 1fr) auto; gap:
  6px; padding: 0 4px 0 var(--explorer-indent, 0px);` with the twistie glyph
  drawn 14px in its 16px box (`tree.css` draws a 10px chevron shifted 3px);
  `--explorer-indent` becomes `depth × 8px` (`WorkspaceExplorer.tsx` line
  ~1495, keep the depth cap). The Paimon table row's disclosure column
  follows the same 16px + 6px rhythm.
- States: hover `{ color: var(--list-hover-fg); background:
  var(--list-hover-bg); }`; the active source
  (`.is-active-source` on entries and on `.workspace-explorer-table`)
  `{ color: var(--list-selection-fg); background:
  var(--list-inactive-selection-bg); box-shadow: none; }`, hover on it keeps
  the same fill (upstream `.selected:hover`); keyboard focus
  `:focus-visible { outline: 1px solid var(--focus-ring); outline-offset:
  -1px; }` on rows, disclosure and state rows (pointer focus draws nothing,
  which `:focus-visible` already gives). The `.workspace-explorer-table.is-
  active-source .workspace-explorer-entry` override keeps rows inside the
  table transparent so the table row paints once.
- Root header: `.workspace-explorer-root > header { min-height: 28px;
  margin: 0 4px; padding: 0 4px; border-radius: var(--radius-control); }`,
  hover `{ background: var(--list-hover-bg); }`; the toggle `{ min-height:
  28px; grid-template-columns: 16px 16px minmax(0, 1fr); gap: 6px; }`, the
  name `strong { font-size: 12px; font-weight: 600; }`, the path `small`
  hidden (the toggle's `title` already carries it), the kind badge kept at
  11px, the actions still hover-revealed. `.workspace-explorer__roots
  { padding: 6px 0 0 }` stays (the test pins it).
- The Explorer icons keep their format tints; the folder icon stays.
- Tests: rewrite the Explorer pins in `vscode-shell-visual-contract.test.ts`
  ("keeps Explorer hierarchy free of rasterized background guide lines" —
  the `padding: 0 7px 0 calc(8px + …)` and 24px table column pins move to
  the new geometry; "fills the complete active Paimon Explorer row" — the
  `var(--accent-soft)` / `inset 2px 0 var(--accent)` pins become the neutral
  fill with no box-shadow; "keeps Explorer row paint stable throughout
  pointer activation" — the `:active` and `:disabled` guards stay, the
  `outline-offset: -2px` pin becomes the 1px inset ring); update
  `inspector-workbench-shell.test.tsx` only if markup changes; add a pin
  that no Explorer rule references `--accent` or `--accent-soft`.

## 6. Phase 3 — integration, smoke, records (main agent)

1. `git diff --check`, `bun run build`, `bun run test:frontend`.
2. Browser Mock smoke at 1440×920 and 1080×700, light and dark: rail card
   joined to the side bar with the outer corners round and the seam flat;
   rail hover and active squares; the rail alone with the side bar hidden;
   Explorer with a folder open — 22px rows, hover, the active source as the
   neutral fill, a Paimon table row, keyboard focus ring via Tab/arrow keys;
   root header hover; editor Tabs active/hover; Bottom Panel Tool tabs;
   every Panel alignment; a clean console in a fresh tab.
3. Records: ADR-0095 status line, `docs/UPSTREAM_VSCODE.md` (added in phase
   0 with SHA-256), README appearance paragraph, ARCHITECTURE Tool Dock
   paragraph, `CHANGELOG.md`, this plan's status line.
4. Native acceptance stays an owner step.

### 6.1 What phase 3 changed beyond the two reports

- A closed-up rail (Primary Side Bar hidden) sat flush against the next
  card — two rounded edges touching at x=48. Upstream gives the card after
  a standalone rail the 4px leading margin every card owns
  (`FLOATING_PANEL_MARGIN`), so `.workspace-shell:not(.is-rail-joined)` now
  sets `--activitybar-gap: 4px`, the activity track and every rail-relative
  offset carry `+ var(--activitybar-gap)`, and the hidden-target hit zone
  moved with it. Joined, the gap stays 0.
- Two agent deviations accepted as upstream-faithful: the rail's hover fill
  is scoped `:not(.is-active)` (upstream `:not(.checked):hover`), and the
  Explorer's empty-state call to action keeps `--accent-soft` because it is
  a primary action, which ADR-0031 reserves accent for.
- The forced-colors block marks the selected Explorer row with
  `Highlight`/`HighlightText` now that the accent bar is gone.

## 7. Gates every phase runs before reporting

```bash
bun run build
bun run test:frontend
git diff --check
```

## 8. Phase 4 — editor Tab sizing (owner follow-up, 2026-09-05; ADR-0096)

- **Status:** Done 2026-09-05 with phase 5 below; gates `bun run build`,
  1341 frontend tests across 122 files, `git diff --check`; Browser Mock
  smoke at 1440×920 and 1080×700 in light and dark. Measured: the seeded
  Tabs went from 178px each to 256px and 154px (label width); six Tabs fit a
  614px strip without scrolling, nine reach the 80px floor and scroll; a
  vertical wheel scrolls an overflowing strip and is left alone otherwise;
  activating an off-screen Tab reveals it. One rule outside §8's list moved:
  the 680px compact-Pane override in `layout-modes.css` kept a fixed
  128px basis and a 142px cap that would have undone the shrink decision at
  the minimum Window; it keeps only its 64px floor now.

The owner then asked for the Tabs themselves: shorter Tabs and far less
sideways scrolling, aligned with 1.136.1. Read from
`multieditortabscontrol.css`, `multiEditorTabsControl.ts` and the Modern UI
`tabs.css`:

| Aspect | Prisena today | Code-OSS 1.136.1 Modern UI |
| --- | --- | --- |
| Tab width | `flex: 0 1 200px; min-width: 80px; max-width: 240px` — every Tab 200px wide however short its name | `tabSizing: fit` (default) is `width: auto; min-width: 0; flex: 0 0 auto` under Modern UI — a Tab is exactly as wide as its label; `tabSizing: shrink` is `min-width: 80px; flex-basis: 0; flex-grow: 1; max-width: fit-content` — as wide as its label while there is room, then every Tab shrinks evenly to 80px before the strip scrolls |
| Close button | A 22px grid column always reserved beside the label, sized into the Tab's grid | `tabActionReserveSpace` defaults to **true**: every Tab reserves the 28px action column as trailing padding (`padding-right: spacing-size280`), and the 24px action overlay sits absolutely inside it (`right: 0; margin: 0 2px`), shown on hover and on the active Tab; the label never slides under it (the gradient fade exists only for the opt-out) |
| Strip scrolling | Native scroll, scrollbar hidden, no wheel mapping, no reveal | A 3px horizontal scrollbar (`SCROLLBAR_SIZES.default`) in the 4px gutter below the pills, `ScrollbarVisibility.Auto`, `scrollYToX: true` so a vertical wheel scrolls the strip, and the active Tab is revealed on every layout |

### 8.1 Decisions

1. **Shrink semantics.** Prisena adopts upstream's `shrink` sizing rather
   than `fit`: the two render identically while the strip has room (every
   Tab at its label width, no 200px floor), and `shrink` is upstream's own
   answer to too much sideways scrolling — Tabs give up width evenly down
   to 80px before the strip scrolls. `.workbench-tab { flex: 1 1 0;
   min-width: 80px; max-width: fit-content; }`; the label keeps its
   ellipsis.
2. **Close overlay in a reserved column.** Upstream's default
   (`tabActionReserveSpace: true`) reserves the action column on every Tab
   as trailing padding: the label button gets `padding: 0 28px 0 6px`, and
   the close button becomes a 24px overlay absolutely positioned inside that
   padding (`top: 0; bottom: 0; right: 0; margin: 0 2px; width: 24px`,
   corners `var(--radius-control)`), hidden until hover, focus-within or
   active as today. No fade and no opaque action background are needed,
   because the label ends before the column; the error badge and the
   duplicate ordinal stay inside the label button and are never covered.
3. **No new colour tokens.** The overlay paints on the pill's own fill; the
   close button keeps its existing hover treatment.
4. **Strip scrollbar and wheel.** The strip spans the bar's 32px with
   `padding: 4px 0`, so its 3px WebKit scrollbar lands in the bottom gutter
   without moving the pills; the thumb is transparent at rest and
   `--surface-selection-neutral` while the bar is hovered (upstream `Auto`);
   a vertical wheel over an overflowing strip scrolls it horizontally
   through a non-passive listener; the active Tab is revealed
   (`scrollIntoView({ block: "nearest", inline: "nearest" })`) whenever it
   changes.
5. **Unchanged:** 24px pills in a 32px strip, 4px between pills, `0 8px 0
   6px` label padding, 13px regular labels, the fills of ADR-0095, drag and
   drop, the Tab overflow menu, keyboard order (the close button stays a
   sibling control after the label button).

### 8.2 Files

One agent: `src/styles/panes.css` (`.pane-tab-bar`, `.pane-local-tabs`,
`.workbench-tab*`), `src/components/workbench/PaneNavigation.tsx` (the
`has-indicator` class, the wheel listener, the reveal effect),
and the Tab
pins in `tests/vscode-shell-visual-contract.test.ts` plus
`tests/inspector-workbench-shell.test.tsx` if markup changes; a pure helper
for the wheel mapping with its own test.

## 9. Phase 5 — Explorer welcome pane and the card seam (owner follow-up, 2026-09-05; ADR-0097)

- **Status:** Done 2026-09-05 with phase 4 above (same gates and smoke).
  Measured: 28px "No Folder Opened" header, welcome column `0 20px 13px`,
  both buttons 239px wide in `#297aa0` / `#0069cc`, every sash 4px, the
  Connection button opening the Connections pick. The sash width also lives
  in the layout projection as `REGION_GAP` (`src/workbenchLayout/index.ts`),
  which moved 6 → 4 with the tracks; and the projection's
  `HORIZONTAL_CHROME` still described the pre-ADR-0095 rail (54px), so the
  main agent set it to 56px (4px inset + 44px rail card + 8px inset) plus the
  4px `RAIL_STANDALONE_GAP` whenever the Primary column is hidden — the
  projected Editor width now equals the laid-out one (736px at 1440×920),
  and the smallest Window is 580px wide.

The owner's 1.136.1 screenshot (light, no folder open) shows two things
Prisena still draws differently: the Explorer's empty state, and the
divider between the side bar and the Editor.

| Surface | Prisena today | Code-OSS 1.136.1 Modern UI |
| --- | --- | --- |
| Explorer empty state | A centred folder glyph, a bold title, centred grey text and a small accent-tinted "Open Folder" chip | A real pane: 28px header "No Folder Opened" with a chevron (`EmptyView.NAME`, `paneview.css`, Modern UI 12px/600 capitalised), then a `welcome-view-content` column (`views.css`): `padding: 0 20px 1em`, every child `margin-block-start: 1em`, left-aligned 13px paragraphs at full width, and full-width `monaco-text-button`s (`button.css`: `padding: 4px 8px; border-radius: 4px; line-height: 16px; font-size: 12px; border: 1px solid button.border`) in `button.background` (`#297AA0` / `#0069CC`) with white text, capped at 300px |
| Side bar ⇄ Editor divider | Two card borders 6px apart with a three-dot grip | Two card borders 4px apart (`FLOATING_PANEL_MARGIN`, the sash's `--vscode-sash-size: 4px`) with the same grip; the Editor is framed by `editor.border` = `surface.border` (`editorBorder.css`) |

### 9.1 Decisions

1. **The empty Explorer is a pane.** With no Root bound, the roots area
   renders one pane header — chevron + "No Folder Opened" at the root
   header's 28px grammar (`.workspace-explorer-root > header` /
   `__toggle`, 12px/600), collapsible like a Root — and, expanded, a
   welcome column: `padding: 0 20px 1em; display: flex; flex-direction:
   column; align-items: center;` children `margin-block-start: 1em` and
   `width: 100%`; paragraphs 13px, `var(--text-primary)`, left-aligned;
   buttons full width up to 300px.
2. **Copy** through `src/i18n/en.ts`: "You have not yet opened a folder."
   → **Open Folder** → the existing discovery sentence (`explorer.emptyMessage`)
   → "You can also open a mounted S3 path from a Connection." → **Open from
   Connection**. The title `explorer.emptyTitle` becomes "No Folder Opened".
   The second button calls the same Connection Quick Pick the Explorer
   heading and the Welcome page use, through the existing
   `OpenConnectionQuickPickContext` (moved to its own module if importing
   it from `InspectorWorkbench.tsx` would be circular).
3. **Primary button tokens retuned to the 2026 themes:**
   `--button-primary-background` `#297aa0` / `#0069cc`,
   `--button-primary-hover` `#2b7da3` / `#0063c1`,
   `--button-primary-border` `#297aa0` / `#0069cc`,
   `--button-primary-foreground` `#ffffff` (unchanged);
   `--button-secondary-background` `transparent` / `#eaeaea`,
   `--button-secondary-hover` `rgba(255, 255, 255, .06)` (`#FFFFFF10`) /
   `#f2f3f4`, `--button-secondary-foreground` `#bfbfbf` / `#202020`,
   `--button-secondary-border` `#333536` / `#eaeaea`. The welcome buttons
   are the `monaco-text-button`: `width: 100%; max-width: 300px; padding:
   4px 8px; border-radius: var(--radius-control); line-height: 16px;
   font-size: 12px; border: 1px solid var(--button-primary-border);
   color: var(--button-primary-foreground); background:
   var(--button-primary-background)`, hover `--button-primary-hover`,
   `:focus-visible` the global ring with `outline-offset: 2px`.
4. **The seam is 4px.** Every sash track the Dock Host emits (`--dock-
   primary-track`, `--dock-secondary-track`, `--dock-panel-track`,
   `--dock-stack-panel-track`) becomes 4px, upstream's inter-card margin
   and sash size; the three-dot grip and the hover highlight are unchanged.
   Card borders stay on both sides of the gap, as upstream's
   `editorBorder.css` and `floatingPanels.css` draw them.
5. **Unchanged:** the Tool View header "Explorer" (the part title), the
   heading's own open-folder button (`#workspace-open-folder-button`), the
   populated Explorer of ADR-0095, drag and drop, and every Tool Dock rule.

### 9.2 Files

One agent: `src/components/explorer/WorkspaceExplorer.tsx`,
`src/styles/explorer.css` (the `.workspace-explorer__empty*` rules become
the welcome pane rules), `src/i18n/en.ts` (`explorer.*` keys),
`src/styles/tokens.css` (the `--button-*` retune), the sash tracks in
`src/components/workbench/WorkbenchDockHost.tsx`, the context module if it
moves (and the two importers it leaves), and the Explorer / Dock tests
(`tests/vscode-shell-visual-contract.test.ts`, `tests/inspector-workbench-
shell.test.tsx`, `tests/workbench-dock-host.test.tsx`).

## 10. Phase 6 — Quick Look column width and hover (owner follow-up, 2026-09-05)

- **Status:** Done 2026-09-05; gates `bun run build`, 1342 frontend tests
  across 122 files, `git diff --check`; Browser Mock at 1440×920 dark and
  light. Measured on the seeded picture: every head at its name (32–94px,
  none clipped, labels centred), the 881px picture scrolling inside the
  672px card, the three overlays painting `rgba(255,255,255,.08)` /
  `rgba(0,0,0,.08)`. Two corrections after the agent's report: the 168px cap
  moved from the head to an inner `.quick-look-head__label` span, because
  `min-width: max-content` on the head out-ranks its own `max-width` (a
  48-character name had widened its column to 283px and a wide track had
  stopped centring its label); and the ribbon chip and the column-total
  lines take the same hover and selection fills, so one node no longer
  hovers in two colours across the two surfaces.

The owner selected a truncated column head in the Quick Look picture
("vendc" for `vendor_id`) and asked for two things: the picture's columns
wide enough to show every column name, and a hover treatment aligned with
the Explorer's row hover (ADR-0095's `list.hoverBackground` fill).

### 10.1 Decisions

1. **Columns are as wide as their names, between the 32px cell floor and
   the 168px row-head cap.** The grid template's column tracks become
   `minmax(auto, 1fr)`; the head supplies the label width through
   `min-width: max-content; max-width: 168px` (past the cap the head keeps
   its ellipsis), and the cell supplies the floor through `min-width: 32px`
   (its dots and flag are absolutely positioned and never widen a track).
   `1fr` still spreads a narrow picture across the card, and a picture whose
   labels add up to more than the card scrolls sideways inside it, as the
   `all` state already does. No measurement code, no static-render
   fallback; the template string is the same in every environment.
2. **The live pointer overlays are hover fills, not accent rings.** The
   three `.quick-look-ring` overlays keep their transform-moved,
   compositor-layer design (Phase 7's rule that nothing in the grid changes
   under a moving pointer stands) but paint `var(--list-hover-bg)`: over a
   cell as a veil at the cell's 3px radius, over a row head or column head
   as the Explorer's row hover at `var(--radius-control)`. No `box-shadow`
   ring.
3. **Rested hover and selection follow the same tokens.** The Outline-driven
   `.is-hover` classes paint the hover fill — the cell through
   `box-shadow: inset 0 0 0 100vmax var(--list-hover-bg)` so its inline
   heat colour stays underneath, the heads through `background:
   var(--list-hover-bg)` with `var(--radius-control)` — and the row head's
   accent tint and 2px accent bar go. A pinned row head is a selection and
   takes `var(--list-inactive-selection-bg)` with `var(--list-selection-fg)`;
   a pinned cell keeps its 2px inset `--focus-ring` (selection, which
   ADR-0031 reserves accent for). The Outline row that mirrors the picture's
   hover (`.inspection-session-outline__row.is-quick-look-hover`) uses the
   same hover fill.
4. **Unchanged:** the heat ramp, margins, folding, drills, the ribbon, the
   column-total lines, keyboard focus, and every ADR-0087 contract.

### 10.2 Owner follow-up, same day

After the first cut the owner asked for two more things at the cell: the
columns should share one width, and the tally dots inside a cell should go
if they carry nothing. Both landed with the main agent:

- **One measured width.** `quickLookColumnWidth` (`quickLookModel.ts`)
  measures every head label off-screen in the head's own 11px font
  (`quickLookLabelMeasurer`) and gives every column the widest one plus the
  head's 6px inset, clamped to the 32px floor and the 168px cap; the grid
  template is `repeat(N, minmax(<width>px, 1fr))`. The head drops
  `min-width: max-content`; the label keeps its 168px cap and ellipsis.
  Where nothing can measure (the static renderer) the floor stands.
- **No dots.** The dots tallied a cell's leaves (its pages) up to six, then
  `+`; in a summed picture every cell sat at the cap, so they said nothing
  and added noise. The cell keeps its fill, its flag mark, its aria label
  and the hover tip that states its size. `QUICK_LOOK_MAX_DOTS` and
  `quickLook.moreLeaves` are gone; the colour caveat now says a cell
  "states its size on hover".

### 10.3 Files

One agent: `src/styles/quick-look.css`, `src/components/quicklook/
QuickLookCard.tsx` (the grid template and its comment), and the pins in
`tests/quick-look-parquet.test.tsx` (`minmax(32px, 1fr)` →
`minmax(auto, 1fr)`) plus new pins in `tests/vscode-shell-visual-contract.test.ts`.

### 10.4 Owner redesign, same day — compact columns that expand one at a time

- **Status:** Done 2026-09-05; gates `bun run build`, 1349 frontend tests
  across 122 files, `git diff --check`; Browser Mock: all twelve heads 32px
  with `short` ellipsized and the full path in `title`; expanding
  `payment.type` widened only its track (32 → 67px) and printed two
  segments with the open arrow beside them, `route_segments.list.element`
  three segments at 107px with the header row growing 28 → 41px; a second
  click restored 32px; the open button drilled to the Schema field page;
  the hover ring covered the expanded head. Two implementation notes: the
  320px cap is soft because `min-width: max-content` out-ranks `max-width`
  (a 64-character unbroken segment measured 399px; real segments are far
  shorter), and folded range heads stayed single buttons so their reveal-all
  click keeps keyboard access.

The owner then chose a different shape for the column heads: narrow by
default with the name ellipsized, the whole name on hover, a click that
expands or collapses that one column, and nested names printed segment by
segment when expanded. This supersedes §10.1.1 and §10.2's shared measured
width.

1. **Compact by default.** Column tracks are `minmax(32px, 1fr)` again:
   the 32px cell floor, `1fr` spreading whatever the card has. The head
   shows `short` (the trailing path segment the native projection already
   supplies) on one ellipsized line, and its `title` is the full `label`,
   so hovering reads the whole name; the hover tip already names it too.
2. **Click expands one column.** An unfolded head's click toggles that
   column: its track becomes `minmax(auto, 1fr)` and its head
   `min-width: max-content` up to a 320px cap (`overflow-wrap: anywhere`
   past it), so only that column widens. `aria-expanded` states it; the
   labels are `quickLook.expandColumn` ("Expand {label}") and
   `quickLook.collapseColumn` ("Collapse {label}"). The expanded set is
   component state that resets with the account. Folded (range) heads keep
   their reveal-all click and copy.
3. **Nested names print segment by segment.** Expanded, the head prints the
   full `label` split on `.` — one segment per line, every segment shown —
   and the header row grows to the tallest head; collapsed, `short` on one
   line.
4. **The column's page is still one click away.** The head's drill moves
   from its click to an "open" arrow button (`navigate` codicon) that
   appears inside the expanded head when the column has an identity, with
   the existing `quickLook.drill` label; the column-total line below the
   grid drills as before. Because a button cannot hold a button, the head
   becomes a `div.quick-look-head[data-node]` holding the toggle button and,
   when expanded, the open button; the card's click delegation reads a
   `data-action` (`toggle-column` / `open`) before falling back to the node
   rules, so cells and row heads are unchanged.
5. **Removed:** `quickLookColumnWidth`, `quickLookLabelMeasurer`,
   `QUICK_LOOK_HEAD_FONT`, `QUICK_LOOK_COLUMN_CAP` and their tests
   (`QUICK_LOOK_COLUMN_FLOOR` stays for the template); the head's rings and
   hover fills from §10.1 stay.
