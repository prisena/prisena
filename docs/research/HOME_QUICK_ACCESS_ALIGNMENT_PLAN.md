# Home page and Quick Access alignment plan

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- **Status:** Done 2026-09-05. Phases 1 and 2 ran in parallel by one focused
  agent each; phase 3 (integration, smoke, records) ran after both reported.
  Gates: `bun run build` clean, 1331 frontend tests across 121 files (from
  1319/119), `git diff --check` clean; Browser Mock smoke at 1440×920 and
  1080×700 in light and dark with a clean console. Native Window acceptance
  is the remaining owner step (§6.4). Owner ask (2026-09-05): raise the home page's design to the Code-OSS
  1.132 *Modern UI* ("VS Code 2026") and, above all, the search surface at the
  top — the Command Center trigger and the Quick Access widget it opens.
- **Reference:** the pinned Code-OSS `1.132.0` checkout that
  [`docs/UPSTREAM_VSCODE.md`](../UPSTREAM_VSCODE.md) already governs. Every
  number below was read from that tree; the file and rule are named so an
  agent never has to guess and never has to re-open the checkout.
- **Relates to:** ADR-0029 (macOS-native chrome), ADR-0031 (the VS Code 2026
  Workbench direction and its *bounded* Command Center), ADR-0032 (bounded
  Code-OSS visual reuse behind Prisena adapters). Introduces ADR-0094.
- **Does not change:** what the Command Center searches. ADR-0031's bound
  stands: open Tabs, the active Tab's valid Routes, and the fixed action
  union; no history, no arbitrary path, no extensible registry. This plan is
  presentation and interaction grammar only.

## 1. What is wrong today

Read against the 1.132 Modern UI (screenshots taken 2026-09-05 from the
Browser Mock at 1440×920, light and dark):

| Surface | Prisena today | Code-OSS 1.132 Modern UI |
| --- | --- | --- |
| Command Center trigger | Solid `--border-action` frame, `min(42vw, 600px)`, a `⌘P` chip inside, 16px icon grid | Transparent at rest, `commandCenter.border` hairline, `38vw` max `600px`, hover reveals `commandCenter.activeBackground`/`activeBorder`, 14px search icon at `.8` opacity, no chip (the keybinding lives in the tooltip) |
| Quick Access placement | Radix popover hanging 6px under the trigger, 620px wide | A 600px (`min(62vw, 600px)`) widget at `top: 6px` **over** the title bar; the trigger hides while it is open |
| Widget surface | `--border-action`, `--shadow-popover` (18px/48px drop) | `widget.border`, the `shadow-xl` elevation, 8px radius, 250 ms open / 150 ms close scale-fade |
| Input | 42px box with a leading search icon and an accent ring | 26px `monaco-inputbox`: `input.background`, `input.border`, 6px radius, `4px 6px` padding, inset `focusBorder` outline, no icon |
| Rows | 38px, `strong` + `small` in two grid columns, group **headings** | 22px, label + inline description at `.9em`/`.7` opacity, group name **right-aligned on the group's first row** above a `pickerGroup.border` hairline |
| Focused row | Neutral fill with a translucent ring | `quickInputList.focusBackground` fill (`#297AA0` / `#0069CC`) with white text and icon; hover is `list.hoverBackground` |
| Matches | Not shown | Bold, `list.highlightForeground`; white on the focused row |
| Footer | "↑↓ navigate · Enter select · Esc close" + count | None; the count is a visually hidden live region |
| Welcome page | Icon tile, eyebrow kicker, 24px title, two split-button cards | Getting Started: 26px/600 product name, 18px/600 subtitle, "Start" list of 24px link rows with codicons, a second column, centred footer |

## 2. Decisions fixed by this plan

Agents implement these; they do not re-decide them.

1. **Classic Command Center, not compact mode.** 1.132 defaults to a
   "compact" trigger (no icon, left-aligned label) only because the agent
   status pill shares the row. Prisena has no such pill, so it takes the
   classic centred icon + label (`commandCenterControl.ts`, non-compact
   branch).
2. **The label rule is unchanged** (ADR-0031): active Tab source name, else
   Workspace Root, else the open prompt. The `⌘P` chip goes; the shortcut
   moves into the `title` tooltip in upstream's "Search {name} (⌘P) — {route}"
   shape and stays in `aria-keyshortcuts`.
3. **The widget overlays the title bar.** `layout.ts` sets `quickPickTop = 6`
   whenever the Command Center is visible, and `commandCenterControl.ts`
   hides the trigger while the widget is open at the top. Prisena does the
   same through a fixed 0×0 Radix anchor at `top: 6px; left: 50%` — the
   Popover seam gains an `anchor` prop; no new dependency.
4. **Accent-filled focus row.** The 2026 themes fill the focused pick with
   `quickInputList.focusBackground` and white text. That is a selection
   semantic, which ADR-0031 reserves accent for; it lands as two dedicated
   tokens (`--quick-input-focus-bg/-fg`) so it never leaks into evidence,
   status or coverage colour.
5. **Groups become separators.** Prisena's four groups (Connections, Open
   Tabs, Go to, Actions) keep their order and bounds; each group's name is
   drawn right-aligned on its first row with a hairline above, exactly as
   `quickInputList.ts` does for a separator without buttons. The first row
   of the whole list draws no hairline.
6. **One row grammar, two hosts.** The Pane-local Structural Quick
   Navigation adopts the same input, rows, focus and highlight rules, at
   upstream's anchored-picker geometry (`updateLayout`: width 380, list
   ≤ 200px), and stays anchored to its own trigger.
7. **No footer, no visible count.** Upstream announces the visible count
   through an off-screen live region; Prisena keeps its `aria-live` count,
   visually hidden.
8. **Welcome becomes a Getting Started page.** Product name, subtitle,
   description; a "Start" column of link rows (Open File…, Open Folder…,
   Open from Connection…) plus one "Quick Access ⌘P" shortcut row in
   upstream's `.monaco-keybinding-key` chips; a "Supported targets" column
   listing the eight formats as link rows that open their own picker; a
   centred footnote. No Recent list (ADR-0031 rejects history) and no
   walkthroughs. The two split-button cards, the icon tile and the eyebrow
   kicker go.
9. **Tokens carry the values.** Every new colour is a named token in
   `src/styles/tokens.css`, dark then light, mapped from `2026-dark.json`
   and `2026-light.json` or from the registered default when the theme
   leaves it unset. No literal colour outside `tokens.css`.

## 3. Tokens (dark → light)

Add to `:root` and `[data-theme="light"]` in `src/styles/tokens.css`, each
with a one-line comment naming its upstream colour id:

| Token | Dark | Light | Upstream |
| --- | --- | --- | --- |
| `--command-center-fg` | `#bfbfbf` | `#202020` | `commandCenter.foreground` |
| `--command-center-active-fg` | `#bfbfbf` | `#202020` | `commandCenter.activeForeground` |
| `--command-center-active-bg` | `rgba(255, 255, 255, .06)` | `rgba(218, 218, 218, .31)` | `commandCenter.activeBackground` (`#FFFFFF0F` / `#DADADA4F`) |
| `--command-center-border` | `#2e3031` | `rgba(216, 216, 216, .67)` | `commandCenter.border` (`#D8D8D8AA`) |
| `--command-center-active-border` | `#333536` | `#d8d8d8` | `commandCenter.activeBorder` |
| `--border-widget` | `#2a2b2c` | `#e2e2e5` | `widget.border` |
| `--shadow-widget` | `0 0 20px rgba(0, 0, 0, .15)` | `0 0 20px rgba(0, 0, 0, .15)` | `--vscode-shadow-xl` (`style.css`), the static elevation `quickInput.css` gives the widget in both themes; `widget.shadow` is never applied to it (corrected 2026-09-05 after the phase-1 report) |
| `--input-background` | `#191a1b` | `#ffffff` | `input.background` |
| `--input-border` | `#333536` | `rgba(216, 216, 216, .4)` | `input.border` (`#D8D8D866`) |
| `--input-placeholder` | `#555555` | `#999999` | `input.placeholderForeground` |
| `--picker-group-fg` | `#bfbfbf` | `#202020` | `pickerGroup.foreground` |
| `--picker-group-border` | `#2a2b2c` | `#eeeef1` | `pickerGroup.border` |
| `--quick-input-focus-bg` | `#297aa0` | `#0069cc` | `quickInputList.focusBackground` |
| `--quick-input-focus-fg` | `#ffffff` | `#ffffff` | `quickInputList.focusForeground` / `focusIconForeground` / `focusHighlightForeground` |
| `--list-highlight-fg` | `#48a0c7` | `#0069cc` | `list.highlightForeground` |
| `--text-link` | `#48a0c7` | `#0069cc` | `textLink.foreground` |
| `--text-link-active` | `#53a5ca` | `#0069cc` | `textLink.activeForeground` |
| `--keybinding-bg` | `rgba(128, 128, 128, .17)` | `rgba(221, 221, 221, .4)` | `keybindingLabel.background` default |
| `--keybinding-fg` | `#cccccc` | `#555555` | `keybindingLabel.foreground` default |
| `--keybinding-border` | `rgba(51, 51, 51, .6)` | `rgba(204, 204, 204, .4)` | `keybindingLabel.border` default |
| `--keybinding-bottom-border` | `rgba(68, 68, 68, .6)` | `rgba(187, 187, 187, .4)` | `keybindingLabel.bottomBorder` default |

`--focus-ring` (already `var(--accent)`) stands in for `focusBorder` on the
input, as it does everywhere else in the Shell. Existing title-bar tokens
(`--surface-titlebar`, `--border-titlebar`, `--titlebar-foreground`) are not
retuned; the visual-contract test pins them and the delta is invisible.

## 4. Phase 1 — Command Center trigger, Quick Access widget, structural picker

One agent. Files it owns: `src/components/workbench/CommandCenter.tsx`,
`src/components/workbench/StructuralQuickNavigation.tsx`,
`src/components/workbench/AppChrome.tsx`, `src/components/overlays/Popover.tsx`,
a new `src/components/workbench/quickInputMatch.ts`, a new
`src/styles/quick-input.css` (imported in `src/styles.css` directly after
`chrome.css`), the `.app-chrome*` and `.command-center*` rules in
`src/styles/chrome.css`, the `.structural-quick-navigation*` rules in
`src/styles/panes.css` (removed), the `commandCenter.*` and
`workspace.structureNavigation*` keys in `src/i18n/en.ts`, the new tokens in
`src/styles/tokens.css`, `tests/command-center-model.test.ts`, a new
`tests/quick-input-match.test.ts`, and the Command Center / Quick Access
tests inside `tests/vscode-shell-visual-contract.test.ts` and
`tests/inspector-workbench-shell.test.tsx`.

### 4.1 Trigger (`chrome.css`, `AppChrome.tsx`, `CommandCenter.tsx`)

From `titlebarpart.css` (`.command-center-center`,
`.command-center-quick-pick`, `.search-icon`, `.search-label`, `:hover`,
`.inactive`) and `styleOverrides/media/commandCenter.css` (transparent rest):

- `.app-chrome__center { width: min(38vw, 600px); }` — upstream's `38vw`
  and `600px` (the manifest already claims them; the sheet drifted to 42vw).
- `.command-center`: `height: 22px; margin: 0 6px; display: flex;
  align-items: center; justify-content: center; padding: 0 6px;
  overflow: hidden; color: var(--command-center-fg); background: transparent;
  border: 1px solid var(--command-center-border);
  border-radius: var(--radius-inner); font-size: 12px; font-weight: 400;
  line-height: 22px; -webkit-app-region: no-drag;`
- `:hover` and `[data-state="open"]`: `color: var(--command-center-active-fg);
  background: var(--command-center-active-bg);
  border-color: var(--command-center-active-border);`
- `> .workbench-icon { font-size: 14px; opacity: .8; margin: auto 3px; }`
  and the label `> span { min-width: 0; overflow: hidden;
  text-overflow: ellipsis; white-space: nowrap; }`. The `kbd` element and its
  rule are removed.
- `.command-center.is-hidden { visibility: hidden; }` while the widget is
  open (upstream `.command-center.hide`).
- `title` = `t("commandCenter.triggerTitle", { title })` — "Search {title}
  (⌘P)" — or `commandCenter.triggerTitleWithRoute` "Search {title} (⌘P) —
  {route}" when a Tab is active. `aria-label` and `aria-keyshortcuts` stay.
- Inactive window: `AppChrome` toggles `is-inactive` from `window`
  `focus`/`blur` (initial `document.hasFocus()`, guarded for the static
  test renderer); `.app-chrome.is-inactive > * { opacity: .6; }` mirrors
  `.part.titlebar.inactive > *`.

### 4.2 Widget placement (`Popover.tsx`, `CommandCenter.tsx`)

- `Popover` gains `anchor?: ReactElement` (rendered through
  `PopoverPrimitive.Anchor asChild`), `side?: "top" | "bottom"` (default
  `"bottom"`) and `avoidCollisions?: boolean` (default `true`). Existing
  callers are untouched.
- The Command Center renders `anchor={<span className="quick-input-anchor"
  aria-hidden="true" />}` with `.quick-input-anchor { position: fixed;
  top: 6px; left: 50%; width: 0; height: 0; pointer-events: none; }`,
  `side="bottom" align="center" sideOffset={0} avoidCollisions={false}`,
  `modal`, `initialFocusRef` on the input. Result: the widget's top edge sits
  6px under the window top, centred, over the title bar — upstream's
  `quickPickTop = 6` and `left = width/2 − 600/2`.
- While open, the trigger gets `is-hidden`.

### 4.3 Widget surface and motion (`quick-input.css`)

From `quickInput.css`, `roundedCorners.css` (`xLarge` → 8px),
`padding.css`, `quickInputController.ts` (`updateStyles`, `updateLayout`):

- `.quick-input { z-index: 1400; width: min(62vw, 600px); display: grid;
  grid-template-rows: auto auto minmax(0, 1fr); overflow: hidden;
  color: var(--text-primary); background: var(--surface-action);
  border: 1px solid var(--border-widget); border-radius: var(--radius-outer);
  box-shadow: var(--shadow-widget); -webkit-app-region: no-drag;
  transform-origin: top center; }`
- `.quick-input[data-state="open"] { animation: quick-input-open 250ms
  cubic-bezier(.22, 1, .36, 1) both; }` from `opacity: 0; transform:
  scale(.97)`; `.quick-input[data-state="closed"] { animation:
  quick-input-close 150ms cubic-bezier(.22, 1, .36, 1) both;
  pointer-events: none; }` to `opacity: 0; transform: scale(.99)`; both
  `animation: none` under `@media (prefers-reduced-motion: reduce)`.
- Title bar, only when the picker has a title (the Connections pick):
  `.quick-input__titlebar { display: flex; align-items: center;
  padding: 2px 0 0; background: var(--surface-action); }`
  `.quick-input__title { flex: 1; padding: 3px 0; text-align: center;
  overflow: hidden; text-overflow: ellipsis; }`.
- Header: `.quick-input__header { display: flex; padding: 6px 6px 4px; }`
  `.quick-input__filter { position: relative; flex: 1; display: flex; }`
- Input: `.quick-input__input { flex: 1; min-width: 0; height: 26px;
  padding: 4px 6px; color: var(--text-primary);
  background: var(--input-background); border: 1px solid var(--input-border);
  border-radius: var(--radius-inner); font-size: 13px; line-height: 16px;
  text-overflow: ellipsis; }` `::placeholder { color:
  var(--input-placeholder); }` `:focus-visible { outline: 1px solid
  var(--focus-ring); outline-offset: -1px; }` (upstream `synthetic-focus`).
  No leading icon.
- `.quick-input__visible-count` is `visually-hidden` and `aria-live="polite"`.

### 4.4 Rows (`quick-input.css`, `CommandCenter.tsx`)

From `quickInput.css` (`.quick-input-list*`), `padding.css` (`0 4px`
entries), `roundedCorners.css` (rows 4px), `iconlabel.css`
(`.label-description`), `quickInputList.ts` (separator on the first row):

- `.quick-input__list { max-height: calc(20 * 22px); overflow: auto;
  padding: 0 6px 7px; line-height: 22px; }`
- `.quick-input__row { width: 100%; min-height: 22px; display: flex;
  align-items: center; padding: 0 4px; color: inherit;
  background: transparent; border: 0; border-radius: var(--radius-control);
  text-align: left; font-size: 13px; }`
- `.quick-input__row.has-separator { border-top: 1px solid
  var(--picker-group-border); }` — set on the first row of every group
  except the first row of the list. (A row with a top border must keep its
  4px radius; upstream drops the border colour to transparent on the
  focused row: `.is-focused.has-separator { border-top-color: transparent; }`)
- `.quick-input__icon { width: 16px; height: 22px; margin-right: 6px;
  display: grid; place-items: center; }` `> .workbench-icon { font-size:
  16px; }`
- `.quick-input__label { flex: 1; min-width: 0; margin-left: 5px; display:
  flex; align-items: baseline; overflow: hidden; }`
  `.quick-input__name { white-space: pre; overflow: hidden;
  text-overflow: ellipsis; }`
  `.quick-input__description { margin-left: .5em; font-size: .9em;
  opacity: .7; white-space: nowrap; overflow: hidden;
  text-overflow: ellipsis; }`
- `.quick-input__separator { margin-left: 4px; color: var(--picker-group-fg);
  font-size: 11px; white-space: nowrap; }` rendered as the last child of the
  group's first row.
- `.quick-input__row:hover { background: var(--surface-hover-neutral); }`
- `.quick-input__row.is-focused { color: var(--quick-input-focus-fg);
  background: var(--quick-input-focus-bg); }` plus `.is-focused
  .quick-input__description { opacity: 1; }`, `.is-focused
  .quick-input__separator { color: inherit; }`; no ring.
- `.quick-input__highlight { color: var(--list-highlight-fg);
  font-weight: 700; }` and `.is-focused .quick-input__highlight { color:
  inherit; }`.
- Empty state: one non-selectable row `role="option" aria-disabled="true"`
  with the existing "No matching…" copy, `color: var(--text-muted)`.
- ARIA: the listbox stays a flat `role="listbox"`; a group's first option
  carries `aria-label="{label}, {group}"` the way upstream composes
  `saneAriaLabel, separator.label`. `aria-activedescendant`, `role=
  "combobox"`, `aria-controls` and the keyboard model are unchanged.

### 4.5 Matching (`quickInputMatch.ts`)

`matchRange(text, query): [start, end] | null` — first case-insensitive,
locale-lower-cased occurrence of the trimmed query in `text`, `null` when the
query is empty or absent. `CommandCenter` keeps its existing filter (label,
description, keywords substring) and bounds (100 Tabs, 32 Routes) and now
draws the label's and description's match through one small
`HighlightedText` element. Tests: empty query, no match, case folding,
multi-byte text, and that the range indexes the original string.

### 4.6 Structural Quick Navigation (`StructuralQuickNavigation.tsx`)

Same input, row, focus, highlight and empty-state grammar through the same
`quick-input*` classes with a `quick-input--anchored` modifier:
`width: 380px`, list `max-height: 200px`, anchored to its trigger
(`side="bottom"`, `align="center"`, `sideOffset={5}`), footer removed, the
visible count off-screen. The `.structural-quick-navigation*` rules leave
`panes.css`.

### 4.7 Tests

- `vscode-shell-visual-contract.test.ts`: rewrite "keeps outer chrome on the
  navigation plane and frames Quick Access" to pin
  `border: 1px solid var(--command-center-border)`; rewrite "uses the
  Code-OSS 1.132 regular single-label Command Center typography" to pin the
  transparent rest, `width: min(38vw, 600px)`, `height: 22px`, the 14px/.8
  icon, 12px/400, and the absence of `kbd`; add "frames Quick Access as the
  1.132 quick input" pinning `top: 6px`, `min(62vw, 600px)`,
  `var(--radius-outer)`, `var(--shadow-widget)`, `padding: 6px 6px 4px`,
  22px rows, `var(--radius-control)`, `var(--quick-input-focus-bg)`, the
  separator rule, the `quick-input.css` import position, and that
  `.command-center-popover` and `.structural-quick-navigation` no longer
  exist. Keep the literal-radius and type-floor guards green.
- `inspector-workbench-shell.test.tsx`: the existing trigger assertions hold
  (`class="command-center"`, `aria-keyshortcuts="Meta+P"`,
  `aria-expanded="false"`, `aria-haspopup="dialog"`, the empty prompt); add
  `not.toContain("<kbd")` for the trigger and a `title="Search … (⌘P)"`
  check.
- `command-center-model.test.ts` unchanged; `quick-input-match.test.ts` new.

## 5. Phase 2 — Welcome page

One agent. Files it owns: `src/components/workbench/WorkspaceWelcome.tsx`,
the `.workspace-empty-column` / `.workspace-welcome*` rules in
`src/styles/layout-modes.css` (including its media-query blocks), the
`workspace.welcome*`, `workspace.openFile`, `workspace.openFolder`,
`workspace.localFolder*`, `workspace.openWorkspaceHint`, `app.openSourceMenu`,
`app.openWorkspaceMenu`, `app.openLocalFile*`, `app.otherFormats`,
`app.futureAdapters`, `app.planned` and new `app.*File` / `app.*Extensions`
keys in `src/i18n/en.ts`, `MenuChevronGlyph` in
`src/components/primitives/Glyphs.tsx` if it becomes unused, the Welcome
tests inside `tests/vscode-shell-visual-contract.test.ts` and
`tests/inspector-workbench-shell.test.tsx`, and a new
`tests/workspace-welcome.test.tsx`. It does not touch `chrome.css` (the dead
`.open-source-*` rules are removed in phase 3) or any phase-1 file.

From `gettingStarted.ts` (`header`, `buildStartList`, `renderStartEntry`),
`gettingStarted.css` (`.gettingStartedCategoriesContainer`, `.header`,
`.category-title`, `ul`/`li`, `.path`, `.icon-widget`, `.footer`),
`fontRamp.css` (Heading 1 26/600, Heading 2 18/600, Body 1 13),
`editorGroupWatermark.ts` + `editorgroupview.css` (`.shortcuts dl`), and
`keybindingLabel.css` (`.monaco-keybinding-key`):

- Container: `.workspace-welcome { container-type: inline-size; }`
  `.workspace-welcome__container { width: 90%; max-width: 1200px;
  margin: 0 auto; display: grid; grid-template-columns: 1fr 6fr 1fr 6fr 1fr;
  grid-template-rows: 25% minmax(min-content, auto) min-content;
  grid-template-areas: ". header header header ." ". left . right ."
  ". footer footer footer ."; }`; the Welcome is a `size` container whose
  padding sits on the grid inside, so the queries read the Pane the way
  upstream's `layout(size)` reads the Editor part: under
  `@container (max-width: 400px)` (upstream `width-constrained`) the header
  hides and the columns stack (`"left" "right" "footer"`, one column); under
  `@container (max-height: 600px)` (upstream `height-constrained`) the header
  hides and the columns sit at the top. (Corrected 2026-09-05 from a 700px
  guess to upstream's own thresholds.)
- Header (`grid-area: header; align-self: end`): `h1` = `app.title` at
  `font-size: 26px; font-weight: 600; margin: 0; padding: 5px 0 0;
  white-space: nowrap; color: var(--text-heading)`; `p.workspace-welcome__subtitle`
  = `workspace.welcomeTitle` at `18px/600`, `margin-top: .6em`,
  `color: var(--text-muted)`; `p.workspace-welcome__description` =
  `workspace.welcomeMessage`, 13px, `var(--text-muted)`, `max-width: 590px`.
  The icon tile and the eyebrow kicker go.
- Column title: `h2.workspace-welcome__category-title { margin: 4px 0;
  font-size: 13px; font-weight: 600; text-align: left; overflow: hidden;
  text-overflow: ellipsis; white-space: nowrap; }`
- Lists: `ul { list-style: none; margin: 0; padding: 0; line-height: 24px; }`
  `li { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }`
- Link row: `button.workspace-welcome__link { display: inline-flex;
  align-items: center; max-width: 100%; margin: 2px; padding: 0;
  color: var(--text-link); background: transparent; border: 0;
  font-size: 13px; line-height: 24px; text-align: left; overflow: hidden;
  text-overflow: ellipsis; }` (upstream `.button-link` +
  `.start-container .button-link`); `:hover { color: var(--text-link-active); }`
  colours the text and its icon alike and adds no underline;
  `> .workbench-icon { font-size: 20px; padding-right: 8px; }` (upstream
  `.icon-widget`); a `title` carrying the row's help sentence. Busy: every row `disabled`, the
  list `aria-busy`, the Open File row swaps its icon for the `Spinner`.
- Left column "Start" (`workspace.welcomeStart`): Open File… (`parquet`
  icon → `onOpenFile`), Open Folder… (`folderOpen` → `onOpenWorkspaceRoot`),
  Open from Connection… (`connections` → `onOpenConnection` deferred with
  `window.setTimeout(…, 0)` as today). Beneath it one shortcut row:
  `dl.workspace-welcome__shortcuts` with `dt` "Quick Access" and `dd` two
  `kbd` chips `⌘` `P` styled as upstream keybinding keys — `display:
  inline-flex; min-width: 12px; padding: 3px 5px; margin: 0 2px;
  color: var(--keybinding-fg); background: var(--keybinding-bg);
  border: 1px solid var(--keybinding-border); border-bottom-color:
  var(--keybinding-bottom-border); border-radius: 3px; font-size: 11px;`
  (3px is upstream's literal and sits outside the guarded 4–12px band); the
  `dl` is `display: flex; justify-content: space-between; margin: 4px 0;
  color: var(--text-muted);`.
- Right column "Supported targets" (`workspace.welcomeTargets`): eight rows
  in the Open-menu order — Parquet file (`parquet`), Apache ORC file
  (`orc`), Apache Avro OCF (`avro`), CSV standard v1 (`csv`), Paimon table
  (`paimon`), Iceberg table (`iceberg`), Delta Lake table (`delta`), Hudi
  table (`hudi`) — each `button.workspace-welcome__link` followed by
  `span.workspace-welcome__path` with the extension or directory hint
  (`padding-left: 1em; color: var(--text-muted); overflow: hidden;
  text-overflow: ellipsis;`), each calling its own `onOpen*` prop. The
  hard-coded "Apache ORC file" / "Apache Avro OCF" / "CSV standard v1" /
  ".orc" / ".avro" / ".csv" strings become `app.orcFile`, `app.avroFile`,
  `app.csvFile`, `app.orcExtensions`, `app.avroExtensions`,
  `app.csvExtensions`.
- Footer (`grid-area: footer; justify-self: center; text-align: center`):
  `workspace.welcomeFootnote`, 11px, `var(--text-muted)`.
- The `OpenSourceMenu` and `OpenWorkspaceMenu` split buttons, their
  `DropdownMenu` usage and `MenuChevronGlyph` import leave this file;
  `WorkspaceWelcome`'s props are unchanged so `InspectorWorkbench` needs no
  edit.
- Tests: rewrite the Welcome block of "uses two flat, full-row Welcome
  commands…" into "lays the Welcome out as the 1.132 Getting Started page"
  (container grid and 1200px cap, 26/600 and 18/600 ramp, 24px list rhythm,
  `var(--text-link)` rows, keybinding chips, no `.workspace-welcome-command`,
  no `open-source-popover` in the component); update the shell test's
  Welcome assertions (no `aria-haspopup="menu"`, no "Open File… options",
  `workspace-welcome__link` count, "Supported targets", the ⌘P row); add
  `tests/workspace-welcome.test.tsx` rendering the component with
  `renderToStaticMarkup` for the busy and idle states.

## 6. Phase 3 — integration, smoke, records (main agent)

1. Remove the dead `.open-source-*` and `.workspace-welcome-command*` rules,
   check `git diff --check`, run `bun run build` and `bun run test:frontend`.
2. Browser Mock smoke on the running Vite server at 1440×920 and 1080×700,
   light and dark: trigger at rest / hover / open; widget open over the
   title bar with the trigger hidden; typing filters and highlights; ↑↓
   wrap, Home/End, Enter navigates, Esc closes and restores focus; the
   Connections pick shows its title row; the Pane picker at 380px; the
   Welcome page in both themes and at the constrained width.
3. Records: ADR-0094 status line, `docs/UPSTREAM_VSCODE.md` rows (added in
   phase 0 with SHA-256), README appearance paragraph, ARCHITECTURE title
   paragraph, `CHANGELOG.md` Unreleased entry, this plan's status line.
4. Native acceptance (Tauri app, `./run-dev.sh`) stays a separate
   owner step: the drag region under the overlaid widget and the inactive
   window dimming are only provable there.

### 6.1 What phase 3 changed beyond the two reports

- `--shadow-widget` corrected to upstream's static `shadow-xl`
  (`0 0 20px rgba(0, 0, 0, .15)`) in both themes: `quickInput.css` gives the
  widget that elevation and `updateStyles` never applies `widget.shadow` to
  it, so the light widget is not a bare hairline on white after all.
- The title bar became two equal siblings around the trigger
  (`.app-chrome__leading` wraps the traffic-light spacer and the identity;
  `grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr)`), so the
  trigger is centred on the Window and the widget opens concentric with it;
  the 1180px media rule that had restored the old four-column grid now only
  tightens the gap.
- Rows are exactly 22px including a group's hairline (`height: 22px;
  overflow: hidden`), as upstream's fixed-height virtual rows are.
- The Welcome is a `size` container with its padding on the grid inside, and
  its thresholds are upstream's own (`width-constrained` ≤ 400px,
  `height-constrained` ≤ 600px) rather than the 700px the plan guessed; a
  link row and its hint sit on one flex line.
- The dead `.open-source-*` rules left `chrome.css`.

## 7. Gates every phase runs before reporting

```bash
bun run build
bun run test:frontend
git diff --check
```
